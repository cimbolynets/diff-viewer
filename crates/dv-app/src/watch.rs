//! Tells when a worktree changes on disk, or what git knows about it. The systems differ in how
//! that is found out: this is the only file that has to do with it, through `notify`, which has a
//! backend for each of them.

use notify::event::{EventKind, ModifyKind};
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use dv_core::repo;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};

/// Changes are told together with those that follow within this.
const LATENCY: Duration = Duration::from_millis(300);
/// How often to look where not all changes are told.
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 2_000 });
/// But no more often than this many times what a look takes, or what it takes to begin watching, which
/// is tried again each time.
pub(crate) const LOOK_AFTER: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Other places are watched from now on: what changed in them before isn't known.
    Began,
    Changed,
    /// Something may have changed: not all is watched, as the system allows no more, or others write to
    /// the disk as well.
    Unwatched,
}

/// What is watched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// The worktree.
    pub root: PathBuf,
    /// The git directory, which all worktrees share.
    pub common_dir: PathBuf,
    /// git's name of the worktree, unless it is the main one.
    pub linked: Option<String>,
    /// What in it isn't its: ignored, or another repository.
    pub left_out: Arc<HashSet<PathBuf>>,
    /// Whether git was asked for that.
    pub asked: bool,
}

/// What git writes for one worktree, and for all of them, when what there is to see changes.
/// Neither has its objects, logs and locks, or what other programs keep there.
const OF_ONE: [&str; 7] = ["HEAD", "index", "refs", "reftable", "config.worktree", "rebase-merge", "rebase-apply"];
const OF_ALL: [&str; 6] = ["refs", "packed-refs", "reftable", "config", "info", "shallow"];

impl Places {
    /// Those of the worktree at `root`, before git was asked about it.
    pub fn at(root: &Path) -> Option<Places> {
        let (common_dir, linked) = repo::shared_git_dir(root)?;
        Some(Places { root: root.to_owned(), common_dir, linked, left_out: Arc::default(), asked: false })
    }

    /// The directories to watch, with all in them.
    fn roots(&self) -> Vec<&Path> {
        let mut roots = vec![self.root.as_path()];
        roots.extend((!self.common_dir.starts_with(&self.root)).then_some(self.common_dir.as_path()));
        roots
    }

    /// Whether `path` is in the git directory, or in one of a submodule that is in the worktree.
    fn of_git(&self, path: &Path) -> bool {
        let inside = path.strip_prefix(&self.root).ok();
        // A bare repository can have its worktrees in it.
        let of_root = inside.is_some() && self.root.starts_with(&self.common_dir);
        !of_root && path.starts_with(&self.common_dir) || inside.and_then(Path::parent).is_some_and(|p| p.iter().any(|p| p == ".git"))
    }

    /// Whether something else may be there to see after a change of `path`.
    fn counts(&self, path: &Path) -> bool {
        if self.of_git(path) {
            let lock = path.extension() == Some(OsStr::new("lock"));
            return !lock && path.strip_prefix(&self.common_dir).map_or_else(|_| of_submodule(path.strip_prefix(&self.root).unwrap_or(path)), |inside| self.counts_to_git(inside));
        }
        path.starts_with(&self.root) && !is_in(path, &self.left_out)
    }

    /// Whether the folder `path` has something in it that [`counts`](Self::counts), or folders that
    /// have: what a system that watches each folder by itself has to be told of.
    fn holds(&self, path: &Path) -> bool {
        if path == self.common_dir {
            return true;
        }
        if !self.of_git(path) && !path.ends_with(".git") {
            // What git leaves out can be most of a worktree.
            return self.asked && path.starts_with(&self.root) && !is_in(path, &self.left_out);
        }
        let Ok(inside) = path.strip_prefix(&self.common_dir) else {
            return path.starts_with(&self.root) && !never_has_news(path);
        };
        let mut parts = inside.iter();
        match (parts.next().and_then(OsStr::to_str), &self.linked) {
            (Some("modules"), _) => !never_has_news(path),
            (Some("worktrees"), Some(name)) => parts.next().is_none_or(|p| p == name.as_str()) && !never_has_news(path),
            _ => self.counts_to_git(inside),
        }
    }

    /// The folders at and below `from` that [`hold`](Self::holds) something, but for `out`. Each is
    /// given to `watch` before it is looked into, so that none is missed that comes meanwhile; the
    /// nearest first.
    fn folders(&self, from: &Path, out: &HashSet<PathBuf>, mut watch: impl FnMut(&Path)) -> HashSet<PathBuf> {
        let (mut found, mut next) = (HashSet::new(), VecDeque::from([from.to_owned()]));
        while let Some(folder) = next.pop_front() {
            if !self.holds(&folder) || is_in(&folder, out) {
                continue;
            }
            watch(&folder);
            let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            // Not links to them.
            next.extend(entries.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
            found.insert(folder);
        }
        found
    }

    fn counts_to_git(&self, inside: &Path) -> bool {
        let is = |names: &[&str], p: Option<&OsStr>| p.is_some_and(|p| names.iter().any(|n| p == *n));
        let mut parts = inside.iter();
        let first = parts.next();
        match &self.linked {
            _ if is(&["modules"], first) => of_submodule(inside),
            Some(name) if is(&["worktrees"], first) => {
                let (its, own) = (is(&[name], parts.next()), parts.next());
                its && (is(&OF_ONE, own) || is(&["modules"], own) && of_submodule(inside))
            }
            linked => is(&OF_ALL, first) || linked.is_none() && is(&OF_ONE, first),
        }
    }
}

/// Of a submodule only the commit it is at shows.
fn of_submodule(path: &Path) -> bool {
    path.file_name() == Some(OsStr::new("HEAD")) && !path.parent().is_some_and(|p| p.ends_with("logs")) || path.iter().any(|p| p == "refs")
}

/// Whether the folder `path`, in a git directory, is one that git writes a lot into and nothing that
/// shows. Those are beside a `HEAD`: a worktree or a submodule can be called the same.
fn never_has_news(path: &Path) -> bool {
    const THOSE: [&str; 4] = ["objects", "logs", "hooks", "lfs"];
    THOSE.iter().any(|name| path.ends_with(name)) && path.with_file_name("HEAD").exists()
}

fn is_in(path: &Path, any: &HashSet<PathBuf>) -> bool {
    path.ancestors().any(|p| any.contains(p))
}

/// More files than this aren't asked about one by one.
const MANY: usize = 1_000;

#[derive(Default)]
struct Watched {
    places: Places,
    /// What submodules leave out, as far as something changed in there.
    also_out: HashSet<PathBuf>,
    /// Files that changed and may be ignored: git didn't know of them when the worktree was read.
    asked: HashSet<PathBuf>,
    /// Something did that isn't.
    sure: bool,
    /// Not all folders are watched that are to be: the system allowed no more, or didn't tell of all
    /// that came.
    partly: bool,
}

impl Watched {
    /// Takes note of an event. Whether it may count.
    fn told(&mut self, event: notify::Result<notify::Event>) -> bool {
        let paths = match event {
            // Some were too many to tell.
            Ok(e) if e.need_rescan() => None,
            Ok(e) => Some(e.paths),
            Err(e) => {
                log::warn!("watching files: {e}");
                None
            }
        };
        let Some(paths) = paths else {
            (self.sure, self.partly) = (true, true);
            return true;
        };
        let mut counts = false;
        for p in paths {
            if !self.places.counts(&p) || is_in(&p, &self.also_out) {
                continue;
            }
            counts = true;
            if self.places.of_git(&p) || self.asked.len() >= MANY {
                self.sure = true;
            } else {
                self.asked.insert(p);
            }
        }
        counts
    }
}

type Shared = Arc<Mutex<Watched>>;

fn lock(w: &Shared) -> MutexGuard<'_, Watched> {
    w.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `paths` by the repository they are in: the worktree at `root`, or a submodule in it. Each has rules of
/// its own for what is ignored.
fn by_repository<'a>(root: &'a Path, paths: impl IntoIterator<Item = &'a PathBuf>) -> HashMap<&'a Path, Vec<PathBuf>> {
    let mut of: HashMap<&Path, Vec<PathBuf>> = HashMap::new();
    for p in paths {
        let mut above = p.ancestors().skip(1).take_while(|a| a.starts_with(root));
        of.entry(above.find(|a| a.join(".git").exists()).unwrap_or(root)).or_default().push(p.clone());
    }
    of
}

/// Asks git whether what changed is ignored.
fn any_counts(watched: &Shared) -> bool {
    let (root, asked, sure) = {
        let mut w = lock(watched);
        (w.places.root.clone(), std::mem::take(&mut w.asked), std::mem::take(&mut w.sure))
    };
    if sure {
        return true;
    }
    by_repository(&root, &asked).into_iter().any(|(repo, mut paths)| {
        if repo != root
            && let Ok((_, out)) = repo::status_and_left_out(repo)
        {
            paths.retain(|p| !is_in(p, &out));
            lock(watched).also_out.extend(out);
        }
        !paths.is_empty() && repo::ignored(repo, &paths).map_or(true, |ignored| ignored.len() < paths.len())
    })
}

/// What the thread that watches is asked.
enum Ask {
    /// To watch these instead, and whether they are being read as they are now.
    Follow(Places, bool),
    /// To watch a folder that has come, where each is watched by itself.
    Folder(PathBuf),
}

/// The system, as far as it isn't `notify` that knows it. Tests have others.
pub(crate) struct System {
    /// Whether it watches a folder with all that is in it, or each by itself.
    pub all_below: bool,
    /// Whether it allows no watcher.
    pub refuses: Arc<AtomicBool>,
    /// Whether it tells of all that changes at a path.
    pub tells_all: fn(&Path) -> bool,
}

impl Default for System {
    fn default() -> System {
        System { all_below: dv_platform::files().watches_all_below(), refuses: Arc::default(), tells_all: |path| dv_platform::files().tells_of_all_changes(path) }
    }
}

/// Watches until it is dropped, on its own thread: beginning can take a while.
pub struct Watch {
    /// The thread ends with it, so what the thread has must not keep it.
    to: Arc<mpsc::Sender<Ask>>,
    watched: Shared,
}

impl Watch {
    pub fn new(news: impl Fn(News) + Send + Sync + 'static) -> Watch {
        Watch::with(System::default(), news)
    }

    pub(crate) fn with(system: System, news: impl Fn(News) + Send + Sync + 'static) -> Watch {
        let (to, asked) = mpsc::channel();
        let (to, watched) = (Arc::new(to), Shared::default());
        let thread = Thread { watched: watched.clone(), news: Arc::new(news), folders: (!system.all_below).then(|| Arc::downgrade(&to)), watching: None, system, unwatched: None, shared: false, took: Duration::ZERO };
        if let Err(e) = std::thread::Builder::new().name("watch".into()).spawn(move || thread.run(&asked)) {
            log::warn!("can't watch files: {e}");
        }
        Watch { to, watched }
    }

    /// Watches `places` instead. `read`: what is there is being read as it is now, so that they
    /// are no news.
    pub fn follow(&self, places: Places, read: bool) {
        self.to.send(Ask::Follow(places, read)).ok();
    }

    /// Tells, once called (which takes a while), whether something changed that counts since this was
    /// last asked: a file may be ignored that git didn't know of.
    pub fn counts(&self) -> impl FnOnce() -> bool + Send + 'static {
        let watched = self.watched.clone();
        move || any_counts(&watched)
    }

    /// All is being read, whatever changed.
    pub fn forget(&self) {
        let mut w = lock(&self.watched);
        (w.sure, w.asked) = (false, HashSet::new());
    }
}

struct Thread<F> {
    watched: Shared,
    news: Arc<F>,
    /// Where folders that come are told, if each is watched by itself.
    folders: Option<Weak<mpsc::Sender<Ask>>>,
    watching: Option<Watching>,
    system: System,
    /// Why not all is watched that is to be.
    unwatched: Option<String>,
    /// Whether not all is told of what is.
    shared: bool,
    /// How long it took to begin the last time.
    took: Duration,
}

/// The system's part, and the folders it watches.
struct Watching {
    watcher: RecommendedWatcher,
    folders: HashSet<PathBuf>,
}

impl Watching {
    /// Watches `folder`, also if it was: there can be another in its place by now. Whether it wasn't.
    fn add(&mut self, folder: &Path, mode: RecursiveMode) -> notify::Result<bool> {
        self.watcher.watch(folder, mode)?;
        Ok(self.folders.insert(folder.to_owned()))
    }

    /// Watches only those that are `wanted` from now on. Whether there were others.
    fn keep(&mut self, wanted: impl Fn(&Path) -> bool) -> bool {
        let others: Vec<PathBuf> = self.folders.extract_if(|p| !wanted(p)).collect();
        for folder in &others {
            // It may be deleted.
            self.watcher.unwatch(folder).ok();
        }
        !others.is_empty()
    }

    /// Watches the folders of `places` at and below `from`, but for `out`, each by itself: `again` also
    /// those that are watched. These folders; `full` once the system allows no more.
    fn add_below(&mut self, places: &Places, from: &Path, out: &HashSet<PathBuf>, again: bool, full: &mut bool) -> HashSet<PathBuf> {
        places.folders(from, out, |folder| {
            if *full || !again && self.folders.contains(folder) {
                return;
            }
            match self.add(folder, RecursiveMode::NonRecursive) {
                Ok(_) => {}
                Err(e) if matches!(e.kind, notify::ErrorKind::MaxFilesWatch) => *full = true,
                // Deleted meanwhile, or the user may not read it: then git can't either.
                Err(e) => log::debug!("can't watch {folder:?}: {e}"),
            }
        })
    }
}

impl<F: Fn(News) + Send + Sync + 'static> Thread<F> {
    fn run(mut self, asked: &mpsc::Receiver<Ask>) {
        let mut next = None;
        loop {
            let ask = match next.take() {
                Some(ask) => Ok(ask),
                None if self.unwatched.is_some() || self.shared => asked.recv_timeout(LOOK.max(self.took * LOOK_AFTER)),
                None => asked.recv().map_err(Into::into),
            };
            let ask = match ask {
                Ok(ask) => ask,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    (self.news)(News::Unwatched);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            match ask {
                Ask::Follow(places, read) => self.follow(&places, read),
                Ask::Folder(path) => {
                    // A checkout can bring thousands: those that have come by now are looked at together.
                    let mut new = HashSet::from([path]);
                    while next.is_none() {
                        match asked.try_recv() {
                            Ok(Ask::Folder(path)) => drop(new.insert(path)),
                            Ok(other) => next = Some(other),
                            Err(_) => break,
                        }
                    }
                    self.add(&new);
                }
            }
        }
    }

    fn follow(&mut self, to: &Places, read: bool) {
        let whole = {
            // What submodules leave out is looked for again: their rules can be others.
            let mut w = lock(&self.watched);
            let whole = w.places == *to && !w.partly;
            (w.places, w.also_out) = (to.clone(), HashSet::new());
            whole
        };
        let began = Instant::now();
        let watched = self.watch(to, whole);
        self.took = began.elapsed();
        let why = match watched {
            Ok(others) => {
                if others && !read {
                    (self.news)(News::Began);
                }
                lock(&self.watched).partly.then(|| "not all folders can be watched: the system allows no more".to_owned())
            }
            Err(e) => {
                self.watching = None;
                Some(format!("can't watch {:?}: {e}", to.root))
            }
        };
        // Once, not each time it is tried.
        if let Some(why) = why.as_ref().filter(|_| self.unwatched != why) {
            log::error!("{why}; looking every few seconds instead");
        }
        self.unwatched = why;
        self.shared = !to.roots().into_iter().all(self.system.tells_all);
    }

    /// Watches `places` and nothing else. `whole`: that is what is watched, with the folders that have
    /// come since. Whether anything else was watched.
    fn watch(&mut self, places: &Places, whole: bool) -> notify::Result<bool> {
        if self.system.refuses.load(Relaxed) {
            return Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));
        }
        let whole = whole && self.watching.is_some();
        let w = match &mut self.watching {
            Some(w) => w,
            none => none.insert(Watching { watcher: watcher(self.watched.clone(), self.news.clone(), self.folders.clone())?, folders: HashSet::new() }),
        };
        let roots = places.roots();
        if self.folders.is_none() {
            let mut other = w.keep(|p| roots.contains(&p));
            for root in roots {
                other |= w.add(root, RecursiveMode::Recursive)?;
            }
            return Ok(other);
        }
        // The others go first: the system allows only so many.
        let mut other = w.keep(|p| roots.iter().any(|root| p.starts_with(root)));
        for root in roots.iter().filter(|root| places.holds(root)) {
            other |= w.add(root, RecursiveMode::NonRecursive)?;
        }
        if whole {
            return Ok(other);
        }
        let before = w.folders.len();
        let (mut all, mut full) = (HashSet::new(), false);
        // What git writes, which is in few folders, is told also where there is no room for the rest.
        for from in places.asked.then_some(places.common_dir.as_path()).into_iter().chain(roots) {
            all.extend(w.add_below(places, from, &HashSet::new(), false, &mut full));
        }
        other |= w.folders.len() > before;
        other |= w.keep(|p| all.contains(p));
        lock(&self.watched).partly = full;
        Ok(other)
    }

    /// Watches the folders `new`, which have come, and those in them. What came into them before that is
    /// told now.
    fn add(&mut self, new: &HashSet<PathBuf>) {
        let (places, mut out) = {
            let w = lock(&self.watched);
            (w.places.clone(), w.also_out.clone())
        };
        let Some(w) = &mut self.watching else { return };
        for (repo, paths) in by_repository(&places.root, new.iter().filter(|p| !places.of_git(p))) {
            match repo::ignored(repo, &paths) {
                Ok(ignored) => out.extend(ignored),
                Err(e) => log::debug!("not known what is ignored in {repo:?}: {e}"),
            }
        }
        let mut full = false;
        let mut missed = Vec::new();
        // Those in another one that is new come with it.
        for path in new.iter().filter(|p| !p.ancestors().skip(1).any(|a| new.contains(a))) {
            // One that was moved away and back is watched anew.
            let below = w.add_below(&places, path, &out, true, &mut full);
            missed.extend(below.iter().flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten()).map(|e| e.path()));
        }
        let mut w = lock(&self.watched);
        w.partly |= full;
        w.also_out.extend(out);
        let counts = !missed.is_empty() && w.told(Ok(notify::Event { paths: missed, ..Default::default() }));
        drop(w);
        if counts {
            (self.news)(News::Changed);
        }
    }
}

fn watcher<F: Fn(News) + Send + Sync + 'static>(watched: Shared, news: Arc<F>, folders: Option<Weak<mpsc::Sender<Ask>>>) -> notify::Result<RecommendedWatcher> {
    let changed = move |event: notify::Result<notify::Event>| {
        if let (Some(to), Ok(e)) = (folders.as_ref().and_then(Weak::upgrade), &event)
            && matches!(e.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)))
        {
            let places = lock(&watched).places.clone();
            for path in e.paths.iter().filter(|p| places.holds(p) && p.symlink_metadata().is_ok_and(|m| m.is_dir())) {
                to.send(Ask::Folder(path.clone())).ok();
            }
        }
        let counts = lock(&watched).told(event);
        if counts {
            news(News::Changed);
        }
    };
    // Not of reads, which are the app's own too.
    let config = Config::default().with_event_kinds(EventKindMask::CORE).with_follow_symlinks(false).with_fsevent_latency(LATENCY);
    RecommendedWatcher::new(changed, config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(places: &Places, paths: &[&str]) -> Vec<bool> {
        paths.iter().map(|p| places.counts(Path::new(p))).collect()
    }

    #[test]
    fn only_what_can_be_seen_counts() {
        let left_out = ["/r/target", "/r/a.log", "/r/.claude/worktrees/x"].map(PathBuf::from);
        let main = Places { root: "/r".into(), common_dir: "/r/.git".into(), linked: None, left_out: Arc::new(left_out.into()), asked: true };
        assert_eq!(main.roots(), [Path::new("/r")]);
        let yes = ["/r/src/a.ts", "/r/a.log.ts", "/r/Cargo.lock", "/r/.gitignore", "/r/sub/.git", "/r/sub/.git/HEAD", "/r/sub/.git/refs/heads/x"];
        assert_eq!(counted(&main, &yes), [true; 7]);
        let of = |root: &str| Places { root: root.into(), common_dir: Path::new(root).join(".git"), ..Default::default() };
        assert!(of("/logs/r").counts(Path::new("/logs/r/logs/sub/.git/HEAD")) && !of("/refs/r").counts(Path::new("/refs/r/sub/.git/index")));
        let no = ["/r/target/debug/a", "/r/target", "/r/a.log", "/r/.claude/worktrees/x/a.ts", "/elsewhere/a.ts", "/r/sub/.git/index", "/r/sub/.git/refs/heads/x.lock"];
        assert_eq!(counted(&main, &no), [false; 7]);
        let git = |name: &str| main.counts(&Path::new("/r/.git").join(name));
        for name in ["HEAD", "index", "refs/heads/feat/x", "packed-refs", "config", "info/exclude", "rebase-merge/done", "modules/a/b/HEAD"] {
            assert!(git(name), "{name}");
        }
        for name in ["", "index.lock", "refs/heads/x.lock", "objects/ab/cd", "logs/HEAD", "COMMIT_EDITMSG", "FETCH_HEAD", "fsmonitor--daemon/x", "worktrees/x/HEAD", "modules/a/logs/HEAD", "modules/a/index"] {
            assert!(!git(name), "{name}");
        }
    }

    /// A bare repository can have its worktrees in it.
    #[test]
    fn worktrees_in_a_bare_repository() {
        let main = Places { root: "/b/main".into(), common_dir: "/b".into(), linked: Some("main".into()), ..Default::default() };
        assert_eq!(counted(&main, &["/b/main/src/a.ts", "/b/refs/heads/x", "/b/worktrees/main/HEAD"]), [true; 3]);
        assert_eq!(counted(&main, &["/b/other/src/a.ts", "/b/objects/ab/cd", "/b/HEAD"]), [false; 3]);
    }

    /// Of the git directory they share, a worktree has a part of its own.
    #[test]
    fn a_linked_worktree_has_its_own_part() {
        let x = Places { root: "/r/.claude/worktrees/x".into(), common_dir: "/r/.git".into(), linked: Some("x".into()), ..Default::default() };
        assert_eq!(x.roots(), [Path::new("/r/.claude/worktrees/x"), Path::new("/r/.git")]);
        let yes = ["/r/.claude/worktrees/x/a.ts", "/r/.git/worktrees/x/HEAD", "/r/.git/worktrees/x/index", "/r/.git/worktrees/x/modules/sub/HEAD", "/r/.git/refs/heads/main"];
        assert_eq!(counted(&x, &yes), [true; 5]);
        let no = ["/r/a.ts", "/r/.git/HEAD", "/r/.git/index", "/r/.git/worktrees/y/HEAD", "/r/.git/worktrees/x/logs/HEAD", "/r/.git/worktrees/x/modules/sub/index"];
        assert_eq!(counted(&x, &no), [false; 6]);
    }

    /// Where each folder is watched by itself, those that never have any news aren't.
    #[test]
    fn folders_that_hold_nothing_to_see_are_not_watched() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let in_git = ["refs/heads/feat", "info", "objects/ab", "logs/refs", "hooks", "worktrees/x/logs", "worktrees/y", "worktrees/hooks/logs", "modules/a/refs/heads", "modules/a/objects/ab", "modules/logs/hooks"];
        for folder in ["src/deep", "target/debug/deps", "sub/.git/refs", "sub/.git/objects/ab"].into_iter().map(str::to_owned).chain(in_git.map(|g| format!(".git/{g}"))) {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for of in [".git", ".git/worktrees/x", ".git/worktrees/hooks", ".git/modules/a", ".git/modules/logs", "sub/.git"] {
            std::fs::write(root.join(of).join("HEAD"), "").unwrap();
        }
        let watched = |places: &Places| {
            let mut all: Vec<String> = places.roots().iter().flat_map(|r| places.folders(r, &HashSet::new(), |_| {})).map(|p| p.strip_prefix(root).unwrap().display().to_string()).collect();
            all.sort();
            all.join(" ")
        };
        let git = root.join(".git");
        let main = Places { root: root.into(), common_dir: git.clone(), linked: None, left_out: Arc::new([root.join("target")].into()), asked: true };
        assert_eq!(watched(&main), " .git .git/info .git/modules .git/modules/a .git/modules/a/refs .git/modules/a/refs/heads .git/modules/logs .git/refs .git/refs/heads .git/refs/heads/feat src src/deep sub sub/.git sub/.git/refs");
        // Not before it is known what is left out.
        assert!(!watched(&Places { asked: false, ..main.clone() }).contains("target"));
        // Also one that is called as a folder of git's.
        for name in ["x", "hooks"] {
            let linked = Places { root: root.join("src"), linked: Some(name.into()), ..main.clone() };
            assert_eq!(watched(&linked), format!(".git .git/info .git/modules .git/modules/a .git/modules/a/refs .git/modules/a/refs/heads .git/modules/logs .git/refs .git/refs/heads .git/refs/heads/feat .git/worktrees .git/worktrees/{name} src src/deep"));
        }
    }
}

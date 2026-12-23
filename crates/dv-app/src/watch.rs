//! Tells when a worktree changes on disk, or what git knows about it. The systems differ in how
//! that is found out: this is the only file that has to do with it, through `notify`, which has a
//! backend for each of them.

use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use dv_core::repo;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

/// Changes are told together with those that follow within this.
const LATENCY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Other places are watched from now on: what changed in them before isn't known.
    Began,
    Changed,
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
}

/// What git writes for one worktree, and for all of them, when what there is to see changes.
/// Neither has its objects, logs and locks, or what other programs keep there.
const OF_ONE: [&str; 7] = ["HEAD", "index", "refs", "reftable", "config.worktree", "rebase-merge", "rebase-apply"];
const OF_ALL: [&str; 6] = ["refs", "packed-refs", "reftable", "config", "info", "shallow"];

impl Places {
    /// Those of the worktree at `root`, before git was asked about it.
    pub fn at(root: &Path) -> Option<Places> {
        let (common_dir, linked) = repo::shared_git_dir(root)?;
        Some(Places { root: root.to_owned(), common_dir, linked, left_out: Arc::default() })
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
            return !lock && path.strip_prefix(&self.common_dir).map_or_else(|_| of_submodule(path), |inside| self.counts_to_git(inside));
        }
        path.starts_with(&self.root) && !is_in(path, &self.left_out)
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
    path.file_name() == Some(OsStr::new("HEAD")) && !path.iter().any(|p| p == "logs") || path.iter().any(|p| p == "refs")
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
            self.sure = true;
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

/// Asks git whether what changed is ignored.
fn any_counts(watched: &Shared) -> bool {
    let (root, asked, sure) = {
        let mut w = lock(watched);
        (w.places.root.clone(), std::mem::take(&mut w.asked), std::mem::take(&mut w.sure))
    };
    if sure {
        return true;
    }
    // Each submodule has rules of its own.
    let mut of: HashMap<&Path, Vec<PathBuf>> = HashMap::new();
    for p in &asked {
        let above = p.ancestors().skip(1).take_while(|a| a.starts_with(&root));
        of.entry(above.into_iter().find(|a| a.join(".git").exists()).unwrap_or(&root)).or_default().push(p.clone());
    }
    of.into_iter().any(|(repo, mut paths)| {
        if repo != root
            && let Ok((_, out)) = repo::status_and_left_out(repo)
        {
            paths.retain(|p| !is_in(p, &out));
            lock(watched).also_out.extend(out);
        }
        !paths.is_empty() && !repo::all_ignored(repo, &paths).unwrap_or(false)
    })
}

/// Watches until it is dropped, on its own thread: beginning can take a while.
pub struct Watch {
    to: mpsc::Sender<(Places, bool)>,
    watched: Shared,
}

impl Watch {
    pub fn new(news: impl Fn(News) + Send + Sync + 'static) -> Watch {
        let (to, places) = mpsc::channel();
        let watched = Shared::default();
        let w = watched.clone();
        let run = move || run(&places, &w, &Arc::new(news));
        if let Err(e) = std::thread::Builder::new().name("watch".into()).spawn(run) {
            log::warn!("can't watch files: {e}");
        }
        Watch { to, watched }
    }

    /// Watches `places` instead. `read`: what is there is being read as it is now, so that they
    /// are no news.
    pub fn follow(&self, places: Places, read: bool) {
        self.to.send((places, read)).ok();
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

fn run<F: Fn(News) + Send + Sync + 'static>(asked: &mpsc::Receiver<(Places, bool)>, watched: &Shared, news: &Arc<F>) {
    let mut watching: Option<(RecommendedWatcher, Vec<PathBuf>)> = None;
    while let Ok((to, read)) = asked.recv() {
        let roots: Vec<PathBuf> = to.roots().into_iter().map(Path::to_owned).collect();
        {
            // What submodules leave out is looked for again: their rules can be others.
            let mut w = lock(watched);
            (w.places, w.also_out) = (to, HashSet::new());
        }
        let result = (|| {
            let (watcher, watched) = match &mut watching {
                Some(w) => w,
                none => none.insert((watcher(watched.clone(), news.clone())?, Vec::new())),
            };
            for gone in watched.extract_if(.., |p| !roots.contains(p)) {
                // It may be deleted.
                watcher.unwatch(&gone).ok();
            }
            // Also those watched already: a directory can be another one by now.
            for root in &roots {
                watcher.watch(root, RecursiveMode::Recursive)?;
            }
            Ok::<_, notify::Error>(std::mem::replace(watched, roots.clone()) != roots)
        })();
        match result {
            Ok(true) if !read => news(News::Began),
            Ok(_) => {}
            // Tried again the next time. Until then coming back to the app reads what changed.
            Err(e) => {
                log::warn!("can't watch {roots:?}: {e}");
                watching = None;
            }
        }
    }
}

fn watcher<F: Fn(News) + Send + Sync + 'static>(watched: Shared, news: Arc<F>) -> notify::Result<RecommendedWatcher> {
    let changed = move |event| {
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
        let main = Places { root: "/r".into(), common_dir: "/r/.git".into(), linked: None, left_out: Arc::new(left_out.into()) };
        assert_eq!(main.roots(), [Path::new("/r")]);
        let yes = ["/r/src/a.ts", "/r/a.log.ts", "/r/Cargo.lock", "/r/.gitignore", "/r/sub/.git", "/r/sub/.git/HEAD", "/r/sub/.git/refs/heads/x"];
        assert_eq!(counted(&main, &yes), [true; 7]);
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
}

//! Tells when a worktree changes on disk, or what git knows about it. The systems differ in how
//! that is found out: this is the only file that has to do with it, through `notify`, which has a
//! backend for each of them.

use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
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
const OF_ONE: [&str; 8] = ["HEAD", "index", "refs", "reftable", "config.worktree", "FETCH_HEAD", "rebase-merge", "rebase-apply"];
const OF_ALL: [&str; 6] = ["refs", "packed-refs", "reftable", "config", "info", "shallow"];

impl Places {
    /// The directories to watch, with all in them.
    fn roots(&self) -> Vec<&Path> {
        let mut roots = vec![self.root.as_path()];
        roots.extend((!self.common_dir.starts_with(&self.root)).then_some(self.common_dir.as_path()));
        roots
    }

    /// Whether something else may be there to see after a change of `path`.
    fn counts(&self, path: &Path) -> bool {
        let lock = path.extension() == Some(OsStr::new("lock"));
        // A bare repository can have its worktrees in it.
        let of_root = path.starts_with(&self.root) && self.root.starts_with(&self.common_dir);
        if let Some(inside) = path.strip_prefix(&self.common_dir).ok().filter(|_| !of_root) {
            return !lock && self.counts_to_git(inside);
        }
        let Ok(inside) = path.strip_prefix(&self.root) else { return false };
        if path.ancestors().any(|p| self.left_out.contains(p)) {
            return false;
        }
        // The git directory of a submodule can be in it.
        let of_git = inside.parent().is_some_and(|p| p.iter().any(|p| p == ".git"));
        !of_git || !lock && of_submodule(inside)
    }

    fn counts_to_git(&self, inside: &Path) -> bool {
        let is = |names: &[&str], p: Option<&OsStr>| p.is_some_and(|p| names.iter().any(|n| p == *n));
        let mut parts = inside.iter();
        let first = parts.next();
        match &self.linked {
            _ if is(&["modules"], first) => of_submodule(inside),
            Some(name) if is(&["worktrees"], first) => is(&[name], parts.next()) && is(&OF_ONE, parts.next()),
            linked => is(&OF_ALL, first) || linked.is_none() && is(&OF_ONE, first),
        }
    }
}

/// Of a submodule only the commit it is at shows.
fn of_submodule(path: &Path) -> bool {
    path.file_name() == Some(OsStr::new("HEAD")) && !path.iter().any(|p| p == "logs") || path.iter().any(|p| p == "refs")
}

/// Watches until it is dropped, on its own thread: beginning can take a while.
pub struct Watch(mpsc::Sender<(Places, bool)>);

impl Watch {
    pub fn new(news: impl Fn(News) + Send + Sync + 'static) -> Watch {
        let (to, places) = mpsc::channel();
        let run = move || run(&places, &Arc::new(news));
        if let Err(e) = std::thread::Builder::new().name("watch".into()).spawn(run) {
            log::warn!("can't watch files: {e}");
        }
        Watch(to)
    }

    /// Watches `places` instead. `read`: what is there is being read as it is now, so that they
    /// are no news.
    pub fn follow(&self, places: Places, read: bool) {
        self.0.send((places, read)).ok();
    }
}

fn run<F: Fn(News) + Send + Sync + 'static>(asked: &mpsc::Receiver<(Places, bool)>, news: &Arc<F>) {
    let places = Arc::new(Mutex::new(Places::default()));
    let mut watching: Option<(RecommendedWatcher, Vec<PathBuf>)> = None;
    while let Ok((to, read)) = asked.recv() {
        let roots: Vec<PathBuf> = to.roots().into_iter().map(Path::to_owned).collect();
        *places.lock().unwrap_or_else(PoisonError::into_inner) = to;
        let result = (|| {
            let (watcher, watched) = match &mut watching {
                Some(w) => w,
                none => none.insert((watcher(places.clone(), news.clone())?, Vec::new())),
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

fn watcher<F: Fn(News) + Send + Sync + 'static>(places: Arc<Mutex<Places>>, news: Arc<F>) -> notify::Result<RecommendedWatcher> {
    let changed = move |event: notify::Result<notify::Event>| {
        let counts = match event {
            // Some were too many to tell.
            Ok(e) if e.need_rescan() => true,
            Ok(e) => {
                let places = places.lock().unwrap_or_else(PoisonError::into_inner);
                e.paths.iter().any(|p| places.counts(p))
            }
            Err(e) => {
                log::warn!("watching files: {e}");
                true
            }
        };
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
        for name in ["HEAD", "index", "refs/heads/feat/x", "packed-refs", "config", "info/exclude", "FETCH_HEAD", "rebase-merge/done", "modules/a/b/HEAD"] {
            assert!(git(name), "{name}");
        }
        for name in ["", "index.lock", "refs/heads/x.lock", "objects/ab/cd", "logs/HEAD", "COMMIT_EDITMSG", "fsmonitor--daemon/x", "worktrees/x/HEAD", "modules/a/logs/HEAD", "modules/a/index"] {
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
        let yes = ["/r/.claude/worktrees/x/a.ts", "/r/.git/worktrees/x/HEAD", "/r/.git/worktrees/x/index", "/r/.git/refs/heads/main"];
        assert_eq!(counted(&x, &yes), [true; 4]);
        let no = ["/r/a.ts", "/r/.git/HEAD", "/r/.git/index", "/r/.git/worktrees/y/HEAD", "/r/.git/worktrees/x/logs/HEAD"];
        assert_eq!(counted(&x, &no), [false; 5]);
    }
}

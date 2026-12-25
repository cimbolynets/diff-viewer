//! The revisions a file's tab goes through: the ends of the comparison it was opened from and the
//! commits between them. Tabs of one comparison share them.

use crate::commits_view::CommitsState;
use crate::file_tab::{FileRef, Version};
use crate::review::Review;
use dv_core::commits::{self, Commit, CommitFile};
use dv_core::model::FileStatus;
use dv_core::{DiffSpec, Repo, Target, repo};
use gpui::{App, AppContext, Context, Entity, Global, SharedString, WeakEntity};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// How many commits are listed of a branch that has none of its own, or is compared with nothing.
const LATEST: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Of the commits, by index.
    Commit(usize),
    Base,
    Target,
    /// A branch that is compared with nothing.
    Branch,
    /// What is on disk, when the comparison ends before that.
    Disk,
}

/// Where a version is among the revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    On(usize),
    /// Right before this one, without being the one before it.
    Before(usize),
    Elsewhere,
}

/// The revisions, oldest first.
#[derive(Debug)]
pub struct Timeline {
    commits: Arc<Vec<Commit>>,
    pub order: Vec<Kind>,
    /// What the comparison is from: the merge base, called what it is the merge base with.
    base: Option<Version>,
    /// What it is to; or the branch.
    target: Version,
    /// The commit that is.
    tip: String,
}

/// A file through the revisions.
#[derive(Debug)]
pub struct Trail {
    /// What it is called in each of them.
    pub paths: Vec<Rc<str>>,
    /// Those that are commits that changed it.
    pub changed: Vec<bool>,
    /// Which version of it each has, by number; none where there is no such file.
    versions: Vec<Option<usize>>,
}

impl Timeline {
    /// `commits`, oldest first, lead to `tip`, which is `target` (or what that was changed from);
    /// `disk`: there are files on disk too.
    fn new(commits: Arc<Vec<Commit>>, base: Option<Version>, target: Version, tip: String, disk: bool) -> Timeline {
        let mut order: Vec<Kind> = (0..commits.len()).map(Kind::Commit).collect();
        // One that ends where it starts compares nothing.
        let compared = base.as_ref().filter(|b| target.rev.is_none() || b.rev.as_ref() != Some(&tip));
        if let Some(base) = compared {
            // With none after it, they are those that led up to it.
            let led = commits.iter().any(|c| Some(&*c.sha) == base.rev.as_deref());
            order.insert(if led { order.len() } else { 0 }, Kind::Base);
        }
        order.push(if compared.is_some() { Kind::Target } else { Kind::Branch });
        if disk && target.rev.is_some() {
            order.push(Kind::Disk);
        }
        Timeline { commits, order, base, target, tip }
    }

    pub fn commit(&self, i: usize) -> Option<&Commit> {
        if let Kind::Commit(k) = self.order[i] { self.commits.get(k) } else { None }
    }

    pub fn version(&self, i: usize) -> Version {
        match self.order[i] {
            Kind::Commit(k) => Version::of(self.commits[k].sha.to_string(), &self.commits[k].sha, false),
            Kind::Base => self.base.clone().unwrap_or_else(|| self.target.clone()),
            Kind::Target | Kind::Branch => self.target.clone(),
            Kind::Disk => Version::working_tree(false),
        }
    }

    /// The commit it is; none for what is on disk.
    fn sha(&self, i: usize) -> Option<&str> {
        match self.order[i] {
            Kind::Commit(k) => Some(&self.commits[k].sha),
            Kind::Base => self.base.as_ref()?.rev.as_deref(),
            Kind::Target | Kind::Branch => self.target.rev.is_some().then_some(&self.tip),
            Kind::Disk => None,
        }
    }

    /// Where the comparison ends.
    pub fn end(&self) -> usize {
        self.order.iter().rposition(|k| matches!(k, Kind::Target | Kind::Branch)).unwrap_or_default()
    }

    /// Whether the branch or tag `name`, which is at `commit`, is one of the ends.
    pub fn is_end(&self, name: &str, commit: &str) -> bool {
        (0..self.order.len()).any(|i| !matches!(self.order[i], Kind::Commit(_)) && self.sha(i) == Some(commit) && self.version(i).label == name)
    }

    /// Where `version` is, which `commit` is the commit of (if it is known).
    fn at(&self, version: &Version, commit: Option<&str>) -> At {
        let rev = version.known_as();
        let is = |k: &Kind| match k {
            Kind::Commit(_) => false,
            Kind::Base => version.base && self.base.as_ref().is_some_and(|b| b.rev.as_deref() == rev),
            Kind::Target | Kind::Branch => self.target.rev.as_deref() == rev,
            Kind::Disk => rev.is_none(),
        };
        if let Some(i) = self.order.iter().position(is) {
            return At::On(i);
        }
        let of_commit = |sha: &str| (0..self.order.len()).find(|&i| self.commit(i).is_some_and(|c| *c.sha == *sha));
        let before = rev.and_then(|r| r.strip_suffix('^')).and_then(of_commit);
        let parent = before.and_then(|i| self.commit(i)?.parents.first());
        let base = |sha: &str| self.order.iter().position(|&k| k == Kind::Base).filter(|&i| self.sha(i) == Some(sha));
        let on = [parent.map(String::as_str), rev, commit].into_iter().flatten().find_map(|sha| of_commit(sha).or_else(|| base(sha)));
        on.map(At::On).or(before.map(At::Before)).unwrap_or(At::Elsewhere)
    }

    /// The file that is at `path` where the tab is, through all of them.
    fn trail(&self, at: At, path: &str) -> Trail {
        let files = |i: usize| self.commit(i).map_or(&[][..], |c| &c.files);
        let touched = |i: usize, path: &str| files(i).iter().find(|f| f.path == path);
        let from = |f: &CommitFile| f.old_path.clone().filter(|_| f.status == FileStatus::Renamed);
        let n = self.order.len();
        let path: Rc<str> = path.into();
        let mut paths = vec![path.clone(); n];
        let next = match at {
            At::On(i) => i + 1,
            At::Before(i) => i,
            At::Elsewhere => self.end() + 1,
        };
        let mut now = path.clone();
        for i in (0..next).rev() {
            paths[i] = now.clone();
            if let Some(old) = touched(i, &now).and_then(from) {
                now = old.into();
            }
        }
        let mut now = path;
        for (i, at) in paths.iter_mut().enumerate().skip(next) {
            if let Some(f) = files(i).iter().find(|f| from(f).as_deref() == Some(&*now)) {
                now = f.path.as_str().into();
            }
            *at = now.clone();
        }
        let touches: Vec<Option<FileStatus>> = (0..n).map(|i| touched(i, &paths[i]).map(|f| f.status)).collect();
        let mut there = !matches!(touches.iter().flatten().next(), Some(FileStatus::Added | FileStatus::Copied));
        let mut version = 0;
        let versions = touches.iter().enumerate().map(|(i, touch)| {
            there = touch.map_or(there, |s| s != FileStatus::Deleted);
            // On disk it can be yet another one.
            version += usize::from(touch.is_some() || self.sha(i).is_none());
            there.then_some(version)
        });
        Trail { versions: versions.collect(), changed: touches.iter().map(Option::is_some).collect(), paths }
    }

    /// As of a file, which version of them all each has: that of its commit.
    fn versions(&self) -> Vec<Option<usize>> {
        let mut first = HashMap::new();
        (0..self.order.len()).map(|i| Some(self.sha(i).map_or(i, |sha| *first.entry(sha).or_insert(i)))).collect()
    }

    /// The ones before and after it with another version. Of those that have the same one, an end,
    /// else the commit that made it.
    fn steps(&self, at: At, versions: &[Option<usize>]) -> [Option<usize>; 2] {
        let (here, before, after) = match at {
            At::On(i) => (versions[i], i, i + 1),
            At::Before(i) => (None, i, i),
            At::Elsewhere => return [None, None],
        };
        // What is on disk is no part of the comparison.
        let n = self.order.len() - usize::from(self.order.last() == Some(&Kind::Disk));
        let other = |i: &usize| versions[*i].is_some() && versions[*i] != here;
        let stop = |i: usize| {
            let same = || (0..n).filter(move |&j| versions[j] == versions[i]);
            same().find(|&j| !matches!(self.order[j], Kind::Commit(_))).or_else(|| same().next())
        };
        [(0..before.min(n)).rev().find(other), (after..n).find(other)].map(|i| i.and_then(stop))
    }
}

/// What the revisions are of.
#[derive(Clone, Debug, PartialEq)]
pub struct Of {
    root: PathBuf,
    /// The comparison; none: the branch, on its own.
    spec: Option<DiffSpec>,
    branch: String,
    /// It is checked out.
    disk: bool,
}

pub struct Revisions {
    repo: Repo,
    of: Of,
    read: Option<Rc<Timeline>>,
    pub failed: Option<SharedString>,
    /// It isn't read yet, or may have changed since.
    stale: bool,
    reading: bool,
}

/// Those that tabs show.
#[derive(Default)]
struct Shown(Vec<WeakEntity<Revisions>>);

impl Global for Shown {}

/// The revisions of `of`: those another tab goes through, if one does; else as `read` lists them, or
/// to be read.
fn shared(of: Of, read: Option<Timeline>, cx: &mut App) -> Entity<Revisions> {
    let shown = &mut cx.default_global::<Shown>().0;
    shown.retain(|r| r.upgrade().is_some());
    let shown = shown.clone();
    if let Some(r) = shown.iter().filter_map(WeakEntity::upgrade).find(|r| r.read(cx).of == of) {
        return r;
    }
    let (repo, stale) = (Repo::new(&of.root), read.is_none());
    let new = cx.new(|_| Revisions { repo, of, read: read.map(Rc::new), failed: None, stale, reading: false });
    cx.global_mut::<Shown>().0.push(new.downgrade());
    new
}

/// Reads them, unless they are still those between the commits `known`.
fn read(repo: &Repo, of: &Of, known: Option<(Option<Version>, String)>) -> Result<Option<Timeline>, String> {
    let commit = |rev: &str| repo::resolve(repo, rev).map_err(|e| e.to_string())?.ok_or_else(|| format!("No revision {rev}"));
    let listed = |commits: Result<Vec<Commit>, dv_core::GitError>| {
        let mut commits = commits.map_err(|e| e.to_string())?;
        commits.reverse();
        Ok::<_, String>(commits)
    };
    let Some(spec) = &of.spec else {
        let tip = commit(&of.branch)?;
        if known.is_some_and(|k| k.1 == tip) {
            return Ok(None);
        }
        let commits = listed(commits::latest(repo, &tip, LATEST))?;
        return Ok(Some(Timeline::new(Arc::new(commits), None, Version::of(of.branch.clone(), &of.branch, false), tip, of.disk)));
    };
    let target = match &spec.target {
        Target::Rev(t) => t,
        Target::WorkingTree => "HEAD",
    };
    let (start, tip) = (commit(&spec.base)?, commit(target)?);
    let from = if spec.merge_base { repo::merge_base(repo, &start, &tip).map_err(|e| e.to_string())? } else { None };
    let base = Version::of(from.unwrap_or_else(|| start.clone()), &spec.base, true);
    if known.is_some_and(|k| k.0.as_ref() == Some(&base) && k.1 == tip) {
        return Ok(None);
    }
    let mut commits = listed(commits::list(repo, &start, &tip))?;
    if commits.is_empty() {
        commits = listed(commits::latest(repo, base.rev.as_deref().unwrap_or(&start), LATEST))?;
    }
    Ok(Some(Timeline::new(Arc::new(commits), Some(base), target_of(spec), tip, of.disk)))
}

fn target_of(spec: &DiffSpec) -> Version {
    match &spec.target {
        Target::Rev(t) => Version::of(t.clone(), t, false),
        Target::WorkingTree => Version::working_tree(false),
    }
}

impl Revisions {
    /// Which end of the comparison `version` is, also before its commits are read.
    pub fn end_of(&self, version: &Version) -> Option<Kind> {
        let spec = self.of.spec.as_ref().filter(|s| target_of(s).rev.as_ref() != Some(&s.base))?;
        if target_of(spec).rev == version.rev {
            return Some(Kind::Target);
        }
        (version.base && version.label == Version::of(String::new(), &spec.base, true).label).then_some(Kind::Base)
    }

    /// Reads what there is now from the next time it is drawn.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        cx.notify();
    }

    pub fn want(&mut self, cx: &mut Context<Self>) {
        if !self.stale || self.reading {
            return;
        }
        (self.stale, self.reading) = (false, true);
        let (repo, of) = (self.repo.clone(), self.of.clone());
        let known = self.read.as_ref().map(|r| (r.base.clone(), r.tip.clone()));
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move { read(&repo, &of, known) }).await;
            crate::pause("revisions").await;
            this.update(cx, |this, cx| {
                this.reading = false;
                match read {
                    Ok(Some(read)) => (this.read, this.failed) = (Some(Rc::new(read)), None),
                    Ok(None) => this.failed = None,
                    Err(e) => this.failed = Some(e.trim().to_owned().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Where a tab is among the revisions, and its file in each of them.
pub struct Placed {
    /// The file it was worked out for, and the commit that was read from.
    of: (FileRef, Option<String>),
    pub line: Rc<Timeline>,
    pub at: At,
    pub trail: Option<Trail>,
    /// The ones to step to, back and forward.
    pub steps: [Option<usize>; 2],
}

impl Placed {
    /// The file (or the tree) in revision `i`.
    pub fn file(&self, i: usize) -> FileRef {
        FileRef { path: self.trail.as_ref().map(|t| t.paths[i].to_string()).unwrap_or_default(), version: self.line.version(i) }
    }

    /// The one it is on.
    pub fn on(&self) -> Option<usize> {
        if let At::On(i) = self.at { Some(i) } else { None }
    }
}

/// What a file's tab goes through.
pub struct Followed {
    pub list: Entity<Revisions>,
    placed: RefCell<Option<Rc<Placed>>>,
    _observed: gpui::Subscription,
}

impl Review {
    /// The revisions of the comparison this tab is of, once that is known.
    fn revisions_of(&self, cx: &mut App) -> Option<Entity<Revisions>> {
        if let Some(f) = &self.revisions {
            return Some(f.list.clone());
        }
        let subject = self.subject.as_ref()?;
        let of = Of { root: self.root(), spec: self.spec(), branch: subject.revs.branch.clone(), disk: subject.checked_out };
        // As the diff lists them.
        let listed = match (&self.commits, &of.spec) {
            (CommitsState::Ready(c), Some(spec)) if c.files_read && !c.list.is_empty() && self.loaded_spec.as_ref() == Some(spec) => self.whole().and_then(|w| w.source.as_ref()?.old.clone()).map(|from| {
                Timeline::new(c.list.clone(), Some(Version::of(from, &spec.base, true)), target_of(spec), c.target_sha.clone(), of.disk)
            }),
            _ => None,
        };
        Some(shared(of, listed, cx))
    }

    /// This file's tab was opened from `from`: it goes through the same revisions.
    pub fn follow_revisions_of(&mut self, from: &Entity<Review>, cx: &mut Context<Self>) {
        let list = from.update(cx, |r, cx| r.revisions_of(cx));
        if let Some(list) = list {
            self.go_through(list, cx);
        }
    }

    /// The repository was read: the revisions are those of the tab's own comparison.
    pub fn follow_revisions(&mut self, cx: &mut Context<Self>) {
        let followed = self.revisions.take();
        let own = self.revisions_of(cx);
        match (followed, own) {
            (Some(f), own) if own.as_ref().is_none_or(|o| *o == f.list) => {
                f.list.update(cx, |r, cx| r.refresh(cx));
                self.revisions = Some(f);
            }
            (_, Some(own)) => self.go_through(own, cx),
            _ => {}
        }
    }

    pub fn go_through(&mut self, list: Entity<Revisions>, cx: &mut Context<Self>) {
        let _observed = cx.observe(&list, |_, _, cx| cx.notify());
        self.revisions = Some(Followed { list, placed: RefCell::default(), _observed });
    }

    /// Where the tab is among its revisions, once they are read.
    pub fn placed(&self, cx: &App) -> Option<Rc<Placed>> {
        let (file, followed) = (self.file.as_ref()?, self.revisions.as_ref()?);
        let line = followed.list.read(cx).read.clone()?;
        let commit = self.read_rev(&file.version);
        let mut last = followed.placed.borrow_mut();
        let placed = last.take().filter(|p| Rc::ptr_eq(&p.line, &line) && p.of.0 == *file && p.of.1 == commit).unwrap_or_else(|| {
            let at = line.at(&file.version, commit.as_deref());
            let trail = file.is_chosen().then(|| line.trail(at, &file.path));
            let steps = match &trail {
                Some(t) => line.steps(at, &t.versions),
                None => line.steps(at, &line.versions()),
            };
            Rc::new(Placed { of: (file.clone(), commit), line, at, trail, steps })
        });
        *last = Some(placed.clone());
        Some(placed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::commits::CommitFile;

    /// A commit of `files`: (path, what it was called before).
    fn commit(sha: &str, files: &[(&str, Option<&str>)]) -> Commit {
        let file = |&(path, old): &(&str, Option<&str>)| CommitFile {
            path: path.into(),
            old_path: old.map(str::to_owned),
            status: if old.is_some() { FileStatus::Renamed } else { FileStatus::Modified },
            additions: 1,
            deletions: 0,
            binary: false,
        };
        let before = |sha: &str| match sha.strip_prefix('c').and_then(|n| n.parse::<u32>().ok()) {
            Some(1) | None => "m0".to_owned(),
            Some(n) => format!("c{}", n - 1),
        };
        Commit { sha: sha.into(), parents: vec![before(sha)], author: String::new(), time: 0, subject: sha.into(), files: files.iter().map(file).collect() }
    }

    fn rev(name: &str) -> Version {
        Version::of(name.into(), name, false)
    }

    /// main, then c1 (a), c2 (b), c3 (old → a2), c4 (a): feature.
    fn line(disk: bool) -> Timeline {
        let commits = vec![commit("c1", &[("a", None)]), commit("c2", &[("b", None)]), commit("c3", &[("a2", Some("a"))]), commit("c4", &[("a2", None)])];
        Timeline::new(Arc::new(commits), Some(Version::of("m0".into(), "main", true)), rev("feature"), "c4".into(), disk)
    }

    #[test]
    fn a_version_is_found_by_its_name_and_by_its_commit() {
        let line = line(true);
        use Kind::*;
        assert_eq!(line.order, [Base, Commit(0), Commit(1), Commit(2), Commit(3), Target, Disk]);
        assert_eq!(line.at(&Version::of("m0".into(), "main", true), None), At::On(0));
        assert_eq!(line.at(&rev("m0"), None), At::On(0));
        assert_eq!(line.at(&rev("c2"), None), At::On(2));
        assert_eq!(line.at(&rev("feature"), Some("c4")), At::On(5));
        assert_eq!(line.at(&rev("some-tag"), Some("c3")), At::On(3));
        assert_eq!(line.at(&Version::working_tree(false), None), At::On(6));
        assert_eq!(line.at(&rev("elsewhere"), Some("f0")), At::Elsewhere);
        for i in 0..line.order.len() {
            assert_eq!(line.at(&line.version(i), None), At::On(i));
        }
        // The commit before one is known by that one's parent.
        assert_eq!((line.at(&rev("c3^"), None), line.at(&rev("c1^"), None)), (At::On(2), At::On(0)));
        let side = Timeline::new(Arc::new(vec![super::Commit { parents: vec!["f1".into()], ..commit("c1", &[]) }]), None, rev("b"), "c1".into(), false);
        assert_eq!(side.at(&rev("c1^"), Some("f1")), At::Before(0));
    }

    #[test]
    fn a_file_is_followed_through_its_renames() {
        let line = line(false);
        let names = |t: &Trail| t.paths.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let of_a = ["a", "a", "a", "a2", "a2", "a2"];
        for at in [At::On(5), At::On(3), At::Elsewhere] {
            let t = line.trail(at, "a2");
            assert_eq!((names(&t), &t.changed[..]), (of_a.map(str::to_owned).to_vec(), &[false, true, false, true, true, false][..]), "{at:?}");
        }
        for at in [At::On(0), At::On(2), At::Before(3)] {
            assert_eq!(names(&line.trail(at, "a")), of_a, "{at:?}");
        }
        assert_eq!(line.trail(At::On(0), "b").changed, [false, false, true, false, false, false]);
    }

    /// All the steps from `at`.
    fn walk(line: &Timeline, at: At, forward: bool, path: Option<&str>) -> Vec<usize> {
        let versions = path.map_or_else(|| line.versions(), |p| line.trail(at, p).versions);
        let mut steps = Vec::new();
        let mut at = at;
        while let Some(i) = line.steps(at, &versions)[usize::from(forward)] {
            steps.push(i);
            at = At::On(i);
        }
        steps
    }

    #[test]
    fn each_step_is_to_another_version_of_the_file() {
        let line = line(true);
        // c4 is what feature is.
        assert_eq!(walk(&line, At::On(5), false, Some("a2")), [3, 1, 0]);
        assert_eq!(walk(&line, At::On(0), true, Some("a")), [1, 3, 5]);
        assert_eq!(walk(&line, At::On(6), false, Some("a2")), [5, 3, 1, 0], "from what is on disk");
        assert_eq!((walk(&line, At::Before(3), false, Some("a")), walk(&line, At::Before(3), true, Some("a"))), (vec![1, 0], vec![3, 5]));
        // From a commit that didn't change it, and from the last that did: there it is as in the target.
        assert_eq!((walk(&line, At::On(2), false, Some("a")), walk(&line, At::On(2), true, Some("a"))), (vec![0], vec![3, 5]));
        assert_eq!((walk(&line, At::On(5), false, Some("b")), walk(&line, At::On(0), true, Some("b"))), (vec![0], vec![5]));
        assert_eq!(walk(&line, At::On(2), true, Some("b")), [0; 0]);
        assert_eq!((walk(&line, At::On(5), false, Some("same")), walk(&line, At::On(0), true, Some("same"))), (vec![], vec![]));
        // Every commit without a file.
        assert_eq!(walk(&line, At::On(5), false, None), [3, 2, 1, 0]);
        assert_eq!((walk(&line, At::On(4), true, None), walk(&line, At::On(4), false, None)), (vec![], vec![3, 2, 1, 0]), "c4 is the target");
        assert_eq!((walk(&line, At::Elsewhere, false, None), walk(&line, At::Elsewhere, true, None)), (vec![], vec![]));
    }

    #[test]
    fn steps_stay_where_the_file_is() {
        let with = |mut c: Commit, status: FileStatus| {
            c.files[0].status = status;
            c
        };
        let a = &[("a", None)][..];
        let commits = vec![with(commit("c1", a), FileStatus::Added), commit("c2", a), with(commit("c3", a), FileStatus::Deleted), commit("c4", &[("b", None)])];
        let line = Timeline::new(Arc::new(commits), Some(Version::of("m0".into(), "main", true)), rev("feature"), "c4".into(), false);
        assert_eq!((walk(&line, At::On(2), false, Some("a")), walk(&line, At::On(2), true, Some("a"))), (vec![1], vec![]));
        // From where it isn't.
        assert_eq!((walk(&line, At::On(0), true, Some("a")), walk(&line, At::On(5), false, Some("a"))), (vec![1, 2], vec![2, 1]));
    }

    #[test]
    fn a_branch_without_commits_of_its_own_has_those_before_it() {
        let commits = || Arc::new(vec![commit("c1", &[("a", None)]), commit("c2", &[("b", None)])]);
        use Kind::*;
        let wip = Timeline::new(commits(), Some(Version::of("c2".into(), "HEAD", true)), Version::working_tree(false), "c2".into(), true);
        assert_eq!(wip.order, [Commit(0), Commit(1), Base, Target]);
        // On disk it can be another one than in HEAD.
        assert_eq!((walk(&wip, At::On(3), false, Some("a")), walk(&wip, At::On(3), false, Some("b"))), (vec![2], vec![2, 0]));
        assert_eq!(walk(&wip, At::On(3), false, None), [2, 0]);
        let alone = Timeline::new(commits(), None, rev("main"), "c2".into(), true);
        assert_eq!(alone.order, [Commit(0), Commit(1), Branch, Disk]);
        assert_eq!((alone.at(&rev("main"), None), walk(&alone, At::On(2), false, None)), (At::On(2), vec![0]));
    }

    #[test]
    fn a_comparison_of_a_branch_with_itself_is_that_branch() {
        let commits = Arc::new(vec![commit("c1", &[]), commit("c2", &[])]);
        let line = Timeline::new(commits, Some(Version::of("c2".into(), "origin/main", true)), rev("main"), "c2".into(), false);
        assert_eq!(line.order, [Kind::Commit(0), Kind::Commit(1), Kind::Branch]);
        assert_eq!(walk(&line, At::On(2), false, None), [0]);
    }

    #[test]
    fn commits_before_uncommitted_changes_are_stops() {
        let line = Timeline::new(line(false).commits, Some(Version::of("m0".into(), "main", true)), Version::working_tree(false), "c4".into(), true);
        assert_eq!(walk(&line, At::On(5), false, Some("a2")), [4, 3, 1, 0]);
    }
}

//! What a base that is behind its remote adds to a comparison, on real repositories.

mod common;

use common::{Sandbox, commit_all, git, write};
use dv_core::behind::{Behind, find};
use dv_core::compare::Subject;
use dv_core::git::{DiffSpec, Repo, Target};
use dv_core::{RepoInfo, repo};
use std::path::PathBuf;

struct Fixture {
    _sandbox: Sandbox,
    path: PathBuf,
}

fn text(changed: &[(usize, &str)]) -> Vec<u8> {
    let line = |i: usize| changed.iter().find(|c| c.0 == i).map_or(format!("line {i}\n"), |c| format!("{}\n", c.1));
    (1..=40).map(line).collect::<String>().into_bytes()
}

impl Fixture {
    /// `main` as it was cloned, `origin/main` two commits further (they change `both` and `theirs`,
    /// and rename `old name`), and `feature`, begun on the former, which changes `own` and `both`.
    fn new() -> Fixture {
        let sandbox = Sandbox::new();
        let remote = sandbox.init("remote");
        for f in ["own", "both", "theirs", "old name"] {
            write(&remote, f, &text(&[]));
        }
        commit_all(&remote, "base", 1_000);
        let path = sandbox.join("shop");
        git(&sandbox.path, &["clone", "-q", "remote", "shop"]);
        git(&path, &["checkout", "-q", "-b", "feature"]);
        write(&path, "own", &text(&[(3, "feature")]));
        write(&path, "both", &text(&[(3, "feature")]));
        commit_all(&path, "feature", 2_000);
        write(&remote, "both", &text(&[(30, "main")]));
        commit_all(&remote, "one", 3_000);
        write(&remote, "theirs", &text(&[(30, "main")]));
        git(&remote, &["mv", "old name", "new name"]);
        commit_all(&remote, "two", 4_000);
        git(&path, &["fetch", "-q"]);
        Fixture { _sandbox: sandbox, path }
    }

    fn merge(&self, what: &str) {
        git(&self.path, &["merge", "-q", "--no-edit", what]);
    }

    /// As the app asks, with the refs as they are read.
    fn find(&self, spec: DiffSpec) -> Option<Behind> {
        let git = Repo::new(&self.path);
        let info = RepoInfo::load(&self.path).unwrap();
        let upstream = Subject::detect(&info).unwrap().upstream_of(&info, &spec.base)?;
        let commit = |rev: &str| repo::resolve(&git, rev).unwrap().unwrap();
        let (base, tip) = (commit(&spec.base), commit(if let Target::Rev(t) = &spec.target { t } else { "HEAD" }));
        find(&git, &DiffSpec { base, ..spec }, &tip, &upstream).unwrap()
    }
}

fn behind(commits: usize, files: usize) -> Option<Behind> {
    Some(Behind { upstream: "origin/main".into(), commits, files })
}

#[test]
fn a_base_behind_its_remote_matters_once_the_branch_has_what_it_lacks() {
    let f = Fixture::new();
    // The branch is on the base as it is here: nothing of the remote's shows.
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), None);
    f.merge("origin/main");
    // `both` is the branch's too; the renamed file is one.
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), behind(2, 2));
    assert_eq!(f.find(DiffSpec::direct("main", "feature")), behind(2, 2));
    // Against the remote's there is nothing to tell, nor once the base has caught up.
    assert_eq!(f.find(DiffSpec::merge_base("origin/main", "feature")), None);
    git(&f.path, &["branch", "-f", "main", "origin/main"]);
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), None);
}

#[test]
fn only_what_the_branch_has_of_it_counts() {
    let f = Fixture::new();
    f.merge("origin/main~1");
    // The first of the two, whose file the branch changes too.
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), behind(1, 0));
}

#[test]
fn a_rebased_branch_has_it_as_well() {
    let f = Fixture::new();
    git(&f.path, &["rebase", "-q", "origin/main"]);
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), behind(2, 2));
}

#[test]
fn a_file_of_theirs_edited_since_is_not_only_theirs() {
    let f = Fixture::new();
    f.merge("origin/main");
    write(&f.path, "theirs", &text(&[(3, "uncommitted"), (30, "main")]));
    write(&f.path, "untracked", b"new\n");
    assert_eq!(f.find(DiffSpec::working_tree("main", true)), behind(2, 1));
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), behind(2, 2));
}

#[test]
fn another_local_branch_is_behind_its_own_upstream() {
    let f = Fixture::new();
    git(&f.path, &["branch", "-q", "--track", "old", "origin/main"]);
    git(&f.path, &["branch", "-q", "-f", "old", "main"]);
    f.merge("origin/main");
    assert_eq!(f.find(DiffSpec::merge_base("old", "feature")), behind(2, 2));
    // What the target itself has more isn't told as somebody else's.
    assert_eq!(f.find(DiffSpec::merge_base("old", "origin/main")), None);
    // One without an upstream, and a commit, have none to be behind.
    git(&f.path, &["branch", "-q", "--no-track", "loose", "main"]);
    assert_eq!(f.find(DiffSpec::merge_base("loose", "feature")), None);
    assert_eq!(f.find(DiffSpec::merge_base("main~0", "feature")), None);
}

#[test]
fn it_is_read_without_writing() {
    let f = Fixture::new();
    f.merge("origin/main");
    common::make_stat_dirty(&f.path.join("theirs"));
    let before = common::index_snapshot(&f.path);
    assert_eq!(f.find(DiffSpec::working_tree("main", true)), behind(2, 2));
    assert_eq!(common::index_snapshot(&f.path), before);
}

/// One merged since, with more work on it: what is in the upstream by now is told.
#[test]
fn a_branch_that_was_merged_goes_on() {
    let f = Fixture::new();
    let remote = f.path.with_file_name("remote");
    git(&remote, &["fetch", "-q", "../shop", "feature:feature"]);
    git(&remote, &["merge", "-q", "--no-edit", "feature"]);
    git(&f.path, &["fetch", "-q"]);
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), None);
    write(&f.path, "own", &text(&[(3, "feature"), (20, "more")]));
    commit_all(&f.path, "more", 5_000);
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), behind(1, 1));
}

/// Both have commits the other lacks: only the upstream's are told, not what isn't pushed.
#[test]
fn a_base_with_commits_of_its_own() {
    let f = Fixture::new();
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "local", b"local\n");
    commit_all(&f.path, "not pushed", 2_500);
    git(&f.path, &["checkout", "-q", "feature"]);
    f.merge("main");
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), None);
    f.merge("origin/main");
    assert_eq!(f.find(DiffSpec::merge_base("main", "feature")), behind(2, 2));
}

//! What changed since the user's comments, on real repositories.

mod common;

use common::{Sandbox, commit_all, git, write};
use dv_core::comments::{Message, Reviewed, Side, Thread};
use dv_core::doc::DiffDocument;
use dv_core::git::{DiffSpec, Repo, Target};
use dv_core::since::{Query, Since, find};
use std::path::PathBuf;

struct Fixture {
    _sandbox: Sandbox,
    path: PathBuf,
    repo: Repo,
}

fn text(changed: &[(usize, &str)]) -> Vec<u8> {
    let line = |i: usize| changed.iter().find(|c| c.0 == i).map_or(format!("line {i}\n"), |c| format!("{}\n", c.1));
    (1..=40).map(line).collect::<String>().into_bytes()
}

impl Fixture {
    /// `main` with three files, and `feature` that changes `a` and `both`.
    fn new() -> Fixture {
        let sandbox = Sandbox::new();
        let path = sandbox.init("shop");
        for f in ["a", "both", "main only"] {
            write(&path, f, &text(&[]));
        }
        commit_all(&path, "base", 1_000);
        git(&path, &["checkout", "-q", "-b", "feature"]);
        write(&path, "a", &text(&[(3, "feature")]));
        write(&path, "both", &text(&[(3, "feature")]));
        commit_all(&path, "feature", 2_000);
        let repo = Repo::new(&path);
        Fixture { _sandbox: sandbox, path, repo }
    }

    fn head(&self) -> String {
        git(&self.path, &["rev-parse", "HEAD"])
    }

    /// The agent changes line `line` of `file`, and commits.
    fn fix(&self, file: &str, line: usize) -> String {
        let was = String::from_utf8(std::fs::read(self.path.join(file)).unwrap()).unwrap();
        let now: String = was.lines().enumerate().map(|(i, l)| if i + 1 == line { "fixed\n".to_owned() } else { format!("{l}\n") }).collect();
        write(&self.path, file, now.as_bytes());
        commit_all(&self.path, "fix", 3_000)
    }

    /// `main` gets a commit, and feature is rebased onto it.
    fn rebase(&self) {
        git(&self.path, &["checkout", "-q", "main"]);
        write(&self.path, "main only", &text(&[(9, "main")]));
        write(&self.path, "both", &text(&[(30, "main")]));
        commit_all(&self.path, "on main", 2_500);
        git(&self.path, &["checkout", "-q", "feature"]);
        git(&self.path, &["rebase", "-q", "main"]);
    }

    fn since(&self, threads: &[Thread], target: Target) -> Option<Since> {
        self.query(threads, target, false)
    }

    fn query(&self, threads: &[Thread], target: Target, remote: bool) -> Option<Since> {
        self.find(threads, Query { target, remote, ..on_main() })
    }

    fn find(&self, threads: &[Thread], q: Query) -> Option<Since> {
        find(&self.repo, threads, &q).unwrap()
    }

    fn files(&self, since: &Since, target: Target) -> Vec<String> {
        let (doc, _) = DiffDocument::load(&self.repo, &since.spec(&target, 3)).unwrap();
        assert_eq!(doc.diff.files.len(), since.files);
        doc.diff.files.iter().map(|f| f.path().to_owned()).collect()
    }
}

/// What `main...feature` asks for.
fn on_main() -> Query {
    Query { branch: "feature".into(), target: feature(), remote: false, bases: vec!["main".into()], base: Some("main".into()), pushed: None }
}

/// The user's message `id`, begun at `time` with feature at `commit`.
fn said(id: u32, time: i64, commit: &str) -> Message {
    said_on("feature", id, time, commit)
}

fn said_on(branch: &str, id: u32, time: i64, commit: &str) -> Message {
    let reviewed = Reviewed { branch: branch.into(), commit: commit.into(), time };
    Message { id, agent: None, text: "x".into(), time, edited: None, reviewed: Some(reviewed) }
}

fn thread(id: u32, commit: &str, messages: Vec<Message>) -> Thread {
    Thread {
        id,
        branch: "feature".into(),
        commit: commit.into(),
        uncommitted: false,
        path: "a".into(),
        side: Side::New,
        start: 3,
        end: 3,
        saved: String::new(),
        resolved: None,
        last_message: messages.len() as u32,
        messages,
    }
}

fn feature() -> Target {
    Target::Rev("feature".into())
}

fn from(s: &Option<Since>) -> Option<(&str, usize, u64, u64)> {
    s.as_ref().map(|s| (s.from.as_str(), s.files, s.additions, s.deletions))
}

#[test]
fn a_round_is_what_was_committed_after_the_comments() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    assert_eq!(f.since(&comments, feature()), None, "nothing yet");
    let two = f.fix("a", 20);
    let since = f.since(&comments, feature());
    assert_eq!((from(&since), since.as_ref().unwrap().time), (Some((&*one, 1, 1, 1)), 10));
    assert_eq!(f.files(&since.unwrap(), feature()), ["a"]);
    // What is written while reading it leaves it; with more changes, it starts from there.
    let more = [comments[0].clone(), thread(2, &two, vec![said(1, 20, &two)])];
    assert_eq!(from(&f.since(&more, feature())), Some((&*one, 1, 1, 1)));
    f.fix("both", 21);
    assert_eq!(from(&f.since(&more, feature())), Some((&*two, 1, 1, 1)));
    // Another branch's comments, and an agent's, don't count.
    assert_eq!(f.since(&[thread(1, &one, vec![said_on("other", 1, 10, &one)])], feature()), None);
    let answered = [thread(1, &one, vec![said(1, 10, &one), Message { agent: Some("Claude".into()), ..said(2, 30, &two) }])];
    assert_eq!(from(&f.since(&answered, feature())), Some((&*one, 2, 2, 2)));
}

/// A reply is written on what was reviewed then; so is a comment on one commit of it.
#[test]
fn a_reply_begins_a_round_too() {
    let f = Fixture::new();
    let one = f.head();
    let two = f.fix("a", 20);
    f.fix("both", 21);
    let replied = [thread(1, &one, vec![said(1, 10, &one), said(2, 20, &two)])];
    assert_eq!(from(&f.since(&replied, feature())), Some((&*two, 1, 1, 1)));
    let tip = f.head();
    assert_eq!(f.since(&[thread(1, &one, vec![said(1, 10, &tip)])], feature()), None);
}

#[test]
fn an_amended_commit_shows_what_was_amended() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    git(&f.path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--amend", "-m", "only reworded"]);
    assert!(f.head() != one && f.since(&comments, feature()).is_none(), "the same code");
    write(&f.path, "a", &text(&[(3, "feature"), (4, "amended")]));
    git(&f.path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-a", "--amend", "-m", "x"]);
    assert_eq!(from(&f.since(&comments, feature())), Some((&*one, 1, 1, 1)));
}

/// Rebased, or with the base merged in, what the base changed isn't the agent's: neither files of
/// its own, nor its lines in a file of both.
#[test]
fn what_the_base_changed_is_left_out() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    f.rebase();
    assert_eq!(f.since(&comments, feature()), None, "only moved");
    let moved = f.head();
    f.fix("both", 20);
    let since = f.since(&comments, feature());
    assert_eq!(from(&since), Some((&*one, 1, 1, 1)));
    assert_eq!(f.files(&since.unwrap(), feature()), ["both"]);
    // With the working tree, what isn't tracked yet is the agent's.
    write(&f.path, "new", b"new\n");
    let since = f.since(&comments, Target::WorkingTree).unwrap();
    assert_eq!(f.files(&since, Target::WorkingTree), ["both", "new"]);
    std::fs::remove_file(f.path.join("new")).unwrap();
    // Commented on again, and moved back.
    let again = [thread(1, &moved, vec![said(1, 10, &moved)])];
    git(&f.path, &["reset", "-q", "--hard", &one]);
    assert_eq!(f.since(&again, feature()), None);
    // Merged instead of rebased.
    git(&f.path, &["merge", "-q", "--no-edit", "main"]);
    assert_eq!(f.since(&comments, feature()), None, "only merged");
    f.fix("a", 20);
    assert_eq!(from(&f.since(&comments, feature())), Some((&*one, 1, 1, 1)));
}

/// Where the base changed what the branch did, it is compared with what was commented on: how the
/// agent settled it is a change, and what it left as it was isn't.
#[test]
fn how_a_conflict_was_settled_is_in_the_round() {
    let f = Fixture::new();
    git(&f.path, &["rm", "-q", "main only"]);
    write(&f.path, "file or dir", b"a file\n");
    write(&f.path, "dir or file/one", b"one\n");
    let one = commit_all(&f.path, "more", 2_100);
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "main only", &text(&[(9, "main")]));
    write(&f.path, "a", &text(&[(3, "main"), (30, "main")]));
    write(&f.path, "file or dir/two", b"two\n");
    write(&f.path, "dir or file", b"another file\n");
    commit_all(&f.path, "on main", 2_500);
    let settle = |a: &[(usize, &str)]| {
        git(&f.path, &["checkout", "-q", "-B", "feature", "main"]);
        git(&f.path, &["rm", "-q", "-r", "main only", "file or dir", "dir or file"]);
        write(&f.path, "file or dir", b"a file\n");
        write(&f.path, "dir or file/one", b"one\n");
        write(&f.path, "both", &text(&[(3, "feature")]));
        write(&f.path, "a", &text(a));
        commit_all(&f.path, "rebased", 3_000);
    };
    settle(&[(3, "feature"), (30, "main")]);
    assert_eq!(f.since(&comments, feature()), None, "settled as it was commented on");
    settle(&[(3, "feature and main"), (30, "main")]);
    let since = f.since(&comments, feature()).unwrap();
    assert_eq!(f.files(&since, feature()), ["a"]);
    let old = f.repo.read_file(Some(&since.old), "a").unwrap().unwrap();
    assert_eq!(old, text(&[(3, "feature"), (30, "main")]), "no marks of a conflict");
}

/// The files in `dir`, and what is in them.
fn all_in(dir: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut all = std::collections::BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        all.extend(if path.is_dir() { all_in(&path) } else { [(path.clone(), std::fs::read(path).unwrap())].into() });
    }
    all
}

/// Nothing is made in the repository, and nothing of it is run.
#[test]
fn moving_what_was_reviewed_leaves_the_repository_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new();
    let odd = f._sandbox.join("a \"b\": \\c");
    std::fs::rename(f._sandbox.join("shop"), &odd).unwrap();
    (f.repo, f.path) = (Repo::new(&odd), odd);
    git(&f.path, &["rm", "-q", "main only"]);
    let one = commit_all(&f.path, "gone here, changed there", 2_100);
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "main only", &text(&[(9, "main")]));
    write(&f.path, "both", &text(&[(30, "main")]));
    write(&f.path, ".gitattributes", b"* merge=own filter=own\n");
    commit_all(&f.path, "on main", 2_500);
    git(&f.path, &["checkout", "-q", "-B", "feature", "main"]);
    git(&f.path, &["rm", "-q", "main only"]);
    write(&f.path, "a", &text(&[(3, "feature")]));
    write(&f.path, "both", &text(&[(3, "feature"), (30, "main"), (20, "fixed")]));
    commit_all(&f.path, "rebased", 3_000);
    let ran = f._sandbox.join("ran");
    let run = format!("touch '{}'; cat", ran.display());
    for name in ["merge.own.driver", "merge.a=b.driver", "filter.own.clean", "filter.own.smudge"] {
        git(&f.path, &["config", name, &run]);
    }
    for (name, value) in [("core.splitIndex", "true"), ("merge.default", "own"), ("merge.renormalize", "true"), ("attr.tree", "main")] {
        git(&f.path, &["config", name, value]);
    }
    std::fs::create_dir_all(f.path.join(".git/info")).unwrap();
    std::fs::write(f.path.join(".git/info/attributes"), "* merge=own\nboth merge=a=b\n").unwrap();
    let hook = f.path.join(".git/hooks/post-index-change");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let linked = f._sandbox.join("linked");
    git(&f.path, &["worktree", "add", "-q", "--detach", linked.to_str().unwrap()]);
    std::fs::remove_file(&ran).ok();
    let was = all_in(&f.path);
    for repo in [&f.path, &linked] {
        let since = find(&Repo::new(repo), &comments, &on_main()).unwrap();
        assert_eq!(from(&since), Some((&*one, 1, 1, 1)));
        // It is read as any other commit is, though git on its own doesn't know it.
        let old = since.unwrap().old;
        assert_eq!(f.repo.read_file(Some(&old), "both").unwrap().unwrap(), text(&[(3, "feature"), (30, "main")]));
        common::git_status(&f.path, &["cat-file", "-e", &old], &[1, 128]);
    }
    assert!(all_in(&f.path) == was, "nothing is changed or made");
    assert!(!ran.exists(), "no hook, driver or filter ran");
    let index = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().starts_with("index");
    assert!(!std::fs::read_dir(common::objects()).unwrap().flatten().any(|e| index(&e)));
}

/// The paths in conflict are what they are also where the app's folder is in the working tree.
#[test]
fn a_working_tree_around_the_apps_folder_changes_nothing() {
    let f = Fixture::new();
    git(&f.path, &["rm", "-q", "main only"]);
    let one = commit_all(&f.path, "gone here, changed there", 2_100);
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "main only", &text(&[(9, "main")]));
    commit_all(&f.path, "on main", 2_500);
    git(&f.path, &["checkout", "-q", "-B", "feature", "main"]);
    git(&f.path, &["rm", "-q", "main only"]);
    write(&f.path, "a", &text(&[(3, "feature"), (20, "fixed")]));
    write(&f.path, "both", &text(&[(3, "feature")]));
    commit_all(&f.path, "rebased", 3_000);
    git(&f.path, &["config", "core.worktree", common::objects().parent().unwrap().to_str().unwrap()]);
    assert_eq!(from(&f.since(&[thread(1, &one, vec![said(1, 10, &one)])], feature())), Some((&*one, 1, 1, 1)));
}

/// What of the branch the base has by now, or had, was reviewed with the rest.
#[test]
fn what_the_base_has_of_the_branch_isnt_new() {
    // Main's own commit is newer than the branch's, or older.
    for (how, at) in [("merge", 2_500), ("rebase", 2_500), ("merge", 1_500), ("rebase", 1_500)] {
        let f = Fixture::new();
        let first = f.head();
        // The remote's main has the first commit already; the local one only what came to it before.
        git(&f.path, &["checkout", "-q", "main"]);
        write(&f.path, "main only", &text(&[(9, "main")]));
        commit_all(&f.path, "on main", at);
        git(&f.path, &["checkout", "-q", "--detach"]);
        git(&f.path, &["merge", "-q", "--no-ff", "-m", "merged", &first]);
        git(&f.path, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(&f.path, &["checkout", "-q", "feature"]);
        write(&f.path, "both", &text(&[(3, "feature"), (12, "second")]));
        let second = commit_all(&f.path, "second", 2_700);
        let comments = [thread(1, &second, vec![said(1, 10, &second)])];
        let query = || Query { bases: ["main", "origin/main"].map(str::to_owned).to_vec(), base: Some("main".into()), ..on_main() };
        git(&f.path, if how == "merge" { &["merge", "-q", "--no-edit", "main"] } else { &["rebase", "-q", "main"] });
        assert_eq!(f.find(&comments, query()), None, "{how} {at}");
        f.fix("a", 20);
        assert_eq!(from(&f.find(&comments, query())), Some((&*second, 1, 1, 1)), "{how} {at}");
    }
}

/// What came from the base it was on goes with it, onto an older one too, or another.
#[test]
fn what_was_on_another_base_is_left_out() {
    for onto in ["older", "develop"] {
        let f = Fixture::new();
        git(&f.path, &["checkout", "-q", "main"]);
        git(&f.path, &["branch", "older"]);
        git(&f.path, &["checkout", "-q", "-b", "develop"]);
        write(&f.path, "both", &text(&[(30, "develop")]));
        commit_all(&f.path, "on develop", 2_400);
        git(&f.path, &["checkout", "-q", "feature"]);
        f.rebase();
        let one = f.head();
        let comments = [thread(1, &one, vec![said(1, 10, &one)])];
        git(&f.path, &["rebase", "-q", "--onto", onto, "main"]);
        let query = || Query { bases: ["main", "develop"].map(str::to_owned).to_vec(), base: Some(onto.into()), ..on_main() };
        assert_eq!(f.find(&comments, query()), None, "{onto}");
        f.fix("a", 20);
        assert_eq!(from(&f.find(&comments, query())), Some((&*one, 1, 1, 1)), "{onto}");
    }
}

/// What was made is made again where git doesn't have all of it any more.
#[test]
fn what_was_made_is_made_again_once_git_has_cleaned_up() {
    let f = Fixture::new();
    write(&f.path, "own", b"of this test\n");
    let one = commit_all(&f.path, "own", 2_100);
    git(&f.path, &["branch", "reviewed"]);
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    f.rebase();
    write(&f.path, "a", &text(&[(3, "feature"), (20, "fixed")]));
    git(&f.path, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    let was = f.since(&comments, feature()).unwrap();
    git(&f.path, &["reflog", "expire", "--expire=now", "--all"]);
    git(&f.path, &["gc", "-q", "--prune=now"]);
    let since = f.since(&comments, feature()).unwrap();
    assert_eq!((&since, &*f.files(&since, feature())), (&was, &["a".to_owned()][..]));
}

/// A blobless clone of `from`, whose files are fetched as they are needed.
fn blobless(f: &Fixture, name: &str) -> PathBuf {
    for name in ["uploadpack.allowFilter", "uploadpack.allowAnySHA1InWant"] {
        git(&f.path, &["config", name, "true"]);
    }
    let clone = f._sandbox.join(name);
    git(&f._sandbox.path, &["clone", "-q", "--filter=blob:none", "--sparse", &format!("file://{}", f.path.display()), clone.to_str().unwrap()]);
    clone
}

/// Only what a conflict is about is fetched for it, not every file there is.
#[test]
fn a_conflict_fetches_no_other_files() {
    let f = Fixture::new();
    git(&f.path, &["rm", "-q", "main only"]);
    let one = commit_all(&f.path, "gone here, changed there", 2_100);
    git(&f.path, &["branch", "reviewed"]);
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "main only", &text(&[(9, "main")]));
    write(&f.path, "deep/other", b"of no interest here\n");
    commit_all(&f.path, "on main", 2_500);
    let other = git(&f.path, &["rev-parse", "HEAD:deep/other"]);
    git(&f.path, &["checkout", "-q", "-B", "feature", "main"]);
    git(&f.path, &["rm", "-q", "main only"]);
    write(&f.path, "a", &text(&[(3, "feature"), (20, "fixed")]));
    write(&f.path, "both", &text(&[(3, "feature")]));
    commit_all(&f.path, "rebased", 3_000);
    let clone = blobless(&f, "clone");
    let query = Query { target: Target::Rev("origin/feature".into()), bases: vec!["origin/main".into()], base: Some("origin/main".into()), ..on_main() };
    let since = find(&Repo::new(&clone), &[thread(1, &one, vec![said(1, 10, &one)])], &query).unwrap();
    assert_eq!(from(&since), Some((&*one, 1, 1, 1)));
    let has = std::process::Command::new("git").arg("-C").arg(&clone).args(["cat-file", "-e", &other]).env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "none").env("GIT_OBJECT_DIRECTORY", common::objects()).output().unwrap();
    assert!(!has.status.success());
}

/// Git cleans the repository up after it fetched what a diff lacks: not by what the app's folder has.
#[test]
fn a_clean_up_leaves_the_repository_whole() {
    let f = Fixture::new();
    git(&f.path, &["checkout", "-q", "main"]);
    let commits: Vec<String> = (0..6).map(|i| {
        write(&f.path, "main only", &text(&[(9, &format!("main {i}"))]));
        commit_all(&f.path, "on main", 2_100 + i)
    }).collect();
    let clone = blobless(&f, "clone");
    write(&f.path, "both", &text(&[(30, "main")]));
    commit_all(&f.path, "on main", 2_500);
    let repo = Repo::new(&clone);
    git(&clone, &["checkout", "-q", "-b", "feature"]);
    write(&clone, "both", &text(&[(3, "feature")]));
    let one = commit_all(&clone, "feature", 2_600);
    git(&clone, &["fetch", "-q", "--no-auto-maintenance"]);
    write(&clone, "both", &text(&[(3, "feature"), (20, "too much")]));
    git(&clone, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    git(&clone, &["rebase", "-q", "origin/main"]);
    let query = Query { bases: vec!["origin/main".into()], base: Some("origin/main".into()), ..on_main() };
    let since = find(&repo, &[thread(1, &one, vec![said(1, 10, &one)])], &query).unwrap();
    assert_eq!(from(&since), Some((&*one, 1, 1, 1)));
    // The user takes it back: the repository has now what was made here before.
    write(&clone, "both", &text(&[(3, "feature"), (30, "main")]));
    commit_all(&clone, "undone", 3_000);
    git(&clone, &["gc", "-q"]);
    for (name, value) in [("maintenance.strategy", "gc"), ("gc.autoPackLimit", "1"), ("gc.autoDetach", "false"), ("maintenance.autoDetach", "false")] {
        git(&clone, &["config", name, value]);
    }
    for two in commits.windows(2) {
        repo.diff(&DiffSpec { base: two[0].clone(), target: Target::Rev(two[1].clone()), wip_of: None, merge_base: false, context: 3 }).unwrap();
    }
    git(&clone, &["fsck", "--connectivity-only"]);
    assert_eq!(git(&clone, &["show", "feature:both"]).as_bytes(), text(&[(3, "feature"), (30, "main")]).trim_ascii_end());
}

/// What the app had git make is no reason for a fetch to leave it out: the repository needs it.
#[test]
fn a_fetch_gets_what_only_the_app_has() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    f.rebase();
    let old = {
        f.fix("a", 20);
        f.since(&comments, feature()).unwrap().old
    };
    // The remote gets the very tree and files that were made here.
    let other = f._sandbox.join("other");
    let made = Repo::new(&f.path).read_file(Some(&old), "both").unwrap().unwrap();
    git(&f._sandbox.path, &["clone", "-q", f.path.to_str().unwrap(), other.to_str().unwrap()]);
    git(&other, &["checkout", "-q", "-b", "theirs", "origin/main"]);
    write(&other, "both", &made);
    write(&other, "a", &text(&[(3, "feature")]));
    commit_all(&other, "the same", 4_000);
    // Here nothing has them but the app's folder.
    git(&f.path, &["checkout", "-q", "main"]);
    git(&f.path, &["branch", "-q", "-D", "feature"]);
    git(&f.path, &["reflog", "expire", "--expire=now", "--all"]);
    git(&f.path, &["gc", "-q", "--prune=now"]);
    git(&f.path, &["remote", "add", "other", other.to_str().unwrap()]);
    dv_core::repo::fetch(&f.repo, "other").unwrap();
    git(&f.path, &["fsck", "--connectivity-only"]);
    assert_eq!(git(&f.path, &["show", "other/theirs:both"]).as_bytes(), made.trim_ascii_end());
}

#[test]
fn work_not_committed_is_in_a_round_if_the_comparison_has_it() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    write(&f.path, "both", &text(&[(3, "feature"), (4, "not committed")]));
    // Nothing else: that is what the uncommitted changes are.
    assert_eq!(f.since(&comments, Target::WorkingTree), None);
    write(&f.path, "both", &text(&[(3, "feature")]));
    f.fix("a", 20);
    write(&f.path, "both", &text(&[(3, "feature"), (4, "not committed")]));
    assert_eq!(from(&f.since(&comments, feature())), Some((&*one, 1, 1, 1)));
    assert_eq!(from(&f.since(&comments, Target::WorkingTree)), Some((&*one, 2, 2, 2)));
}

/// Until the repository is read again: another branch's files aren't an agent's changes.
#[test]
fn another_branch_checked_out_isnt_a_round() {
    let f = Fixture::new();
    let comments = [thread(1, &f.head(), vec![said(1, 10, &f.head())])];
    git(&f.path, &["checkout", "-q", "-b", "other"]);
    f.fix("a", 20);
    assert_eq!(f.since(&comments, Target::WorkingTree), None);
}

#[test]
fn there_is_no_round_without_its_start() {
    let f = Fixture::new();
    let one = f.head();
    let gone = "0123456789012345678901234567890123456789";
    let mut comments = [thread(1, &one, vec![said(1, 10, &one)]), thread(2, gone, vec![said(1, 20, gone)])];
    f.fix("a", 20);
    assert_eq!(f.since(&comments, feature()), None, "not an older one instead");
    comments[1].messages = vec![said(1, 20, &one)];
    assert!(f.since(&comments, feature()).is_some());
    // Undone here, but only not pushed there.
    git(&f.path, &["branch", "pushed", &one]);
    let tip = f.head();
    let on_tip = [thread(1, &tip, vec![said(1, 10, &tip)])];
    let pushed = || Target::Rev("pushed".into());
    assert_eq!(f.query(&on_tip, pushed(), true), None);
    assert_eq!(from(&f.query(&on_tip, pushed(), false)), Some((&*tip, 1, 1, 1)));
    // Nor is what was amended or rebased since the push, though none of it is there.
    git(&f.path, &["branch", "-f", "pushed", &tip]);
    write(&f.path, "a", &text(&[(3, "feature"), (4, "amended")]));
    git(&f.path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-a", "--amend", "-m", "amended"]);
    let amended = [thread(1, &f.head(), vec![said(1, 10, &f.head())])];
    assert_eq!(f.query(&amended, pushed(), true), None);
    // Pushed too, over what was commented on there.
    git(&f.path, &["branch", "-f", "pushed", "HEAD"]);
    assert_eq!(from(&f.query(&on_tip, pushed(), true)), Some((&*tip, 1, 2, 2)));
    git(&f.path, &["checkout", "-q", "-B", "feature", &tip]);
    // Merged: the base has what was commented on.
    git(&f.path, &["checkout", "-q", "main"]);
    git(&f.path, &["merge", "-q", "--ff-only", &one]);
    git(&f.path, &["checkout", "-q", "feature"]);
    assert_eq!(f.since(&comments, feature()), None);
}

/// A comment is shown on each branch that has its commit: written while reviewing another one, a
/// message begins no round of this one.
#[test]
fn a_message_begins_a_round_of_the_branch_it_was_written_on() {
    let f = Fixture::new();
    let one = f.head();
    git(&f.path, &["checkout", "-q", "-b", "stacked"]);
    let above = f.fix("both", 20);
    let comments = [thread(1, &one, vec![said(1, 10, &one), said_on("stacked", 2, 20, &above)])];
    assert_eq!(f.since(&comments, feature()), None, "stacked's work isn't undone");
    f.fix("a", 20);
    let stacked = Query { branch: "stacked".into(), target: Target::Rev("stacked".into()), ..on_main() };
    assert_eq!(from(&f.find(&comments, stacked)), Some((&*above, 1, 1, 1)));
    // One that didn't end where a branch does begins none.
    let elsewhere = Message { reviewed: None, ..said(1, 10, &one) };
    git(&f.path, &["checkout", "-q", "feature"]);
    f.fix("a", 21);
    assert_eq!(f.since(&[thread(1, &one, vec![elsewhere])], feature()), None);
}

/// One begun earlier is on what there was then, whenever it was sent.
#[test]
fn the_last_state_reviewed_begins_the_round() {
    let f = Fixture::new();
    let one = f.head();
    let two = f.fix("a", 20);
    f.fix("both", 21);
    let late = Message { time: 40, ..said(1, 10, &one) };
    let comments = [thread(1, &two, vec![said(1, 30, &two)]), thread(2, &one, vec![late])];
    assert_eq!(from(&f.since(&comments, feature())), Some((&*two, 1, 1, 1)));
}

/// Commented on as pushed, what isn't pulled yet isn't undone here; what is taken back is.
#[test]
fn what_isnt_pulled_yet_isnt_undone() {
    let f = Fixture::new();
    let one = f.head();
    let two = f.fix("a", 20);
    git(&f.path, &["branch", "pushed"]);
    git(&f.path, &["reset", "-q", "--hard", &one]);
    let comments = [thread(1, &two, vec![said(1, 10, &two)])];
    let q = || Query { pushed: Some("pushed".into()), ..on_main() };
    assert_eq!(f.find(&comments, q()), None);
    // Nor before what was commented on here.
    let both = [comments[0].clone(), thread(2, &one, vec![said(1, 5, &one)])];
    assert_eq!(f.find(&both, q()), None);
    let three = f.fix("both", 21);
    assert_ne!(three, two);
    assert_eq!(from(&f.find(&comments, q())), Some((&*two, 2, 2, 2)), "it went on without it");
    git(&f.path, &["reset", "-q", "--hard", &one]);
    assert_eq!(from(&f.find(&comments, on_main())), Some((&*two, 1, 1, 1)));
}

/// The base itself, pulled with what others did: that isn't the agent's.
#[test]
fn what_others_pushed_to_the_base_is_left_out() {
    let f = Fixture::new();
    git(&f.path, &["checkout", "-q", "main"]);
    git(&f.path, &["branch", "pushed"]);
    write(&f.path, "a", &text(&[(3, "mine")]));
    let one = commit_all(&f.path, "mine", 2_100);
    git(&f.path, &["checkout", "-q", "pushed"]);
    write(&f.path, "main only", &text(&[(9, "theirs")]));
    git(&f.path, &["-c", "user.name=o", "-c", "user.email=o@o", "commit", "-q", "-am", "theirs"]);
    git(&f.path, &["checkout", "-q", "main"]);
    git(&f.path, &["rebase", "-q", "pushed"]);
    f.fix("both", 20);
    let comments = [thread(1, &one, vec![said_on("main", 1, 10, &one)])];
    let q = || Query { branch: "main".into(), target: Target::Rev("main".into()), bases: Vec::new(), base: None, pushed: Some("pushed".into()), remote: false };
    let since = f.find(&comments, q()).unwrap();
    assert_eq!(f.files(&since, q().target), ["both"]);
    // What was reviewed, amended and pushed, is the agent's as much as before.
    git(&f.path, &["reset", "-q", "--hard", "HEAD~1"]);
    write(&f.path, "both", &text(&[(30, "amended")]));
    git(&f.path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-a", "--amend", "--no-edit"]);
    git(&f.path, &["branch", "-f", "pushed"]);
    f.fix("a", 20);
    let since = f.find(&comments, q()).unwrap();
    assert_eq!(f.files(&since, q().target), ["a", "both", "main only"]);
}

/// Merged where it isn't compared with, there is still something to read here.
#[test]
fn a_round_ends_once_the_base_shown_has_it() {
    let f = Fixture::new();
    let one = f.head();
    git(&f.path, &["branch", "merged"]);
    f.fix("a", 20);
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
    let q = |base: &str| Query { bases: vec!["main".into(), "merged".into()], base: Some(base.into()), ..on_main() };
    assert_eq!(from(&f.find(&comments, q("main"))), Some((&*one, 1, 1, 1)));
    assert_eq!(f.find(&comments, q("merged")), None);
    // Compared with neither (uncommitted changes, or what isn't pushed).
    assert!(f.find(&comments, Query { base: None, ..q("") }).is_some());
}

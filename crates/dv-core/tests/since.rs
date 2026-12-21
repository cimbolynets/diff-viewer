//! What changed since the user's comments, on real repositories.

mod common;

use common::{Sandbox, commit_all, git, write};
use dv_core::comments::{Message, Side, Thread};
use dv_core::doc::DiffDocument;
use dv_core::git::{Repo, Target};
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
        find(&self.repo, threads, &Query { branch: "feature".into(), target, remote, bases: vec!["main".into()] }).unwrap()
    }

    fn files(&self, since: &Since, target: Target) -> Vec<String> {
        let (doc, _) = DiffDocument::load_but(&self.repo, &since.spec(&target, 3), &since.out).unwrap();
        assert_eq!(doc.diff.files.len(), since.files);
        doc.diff.files.iter().map(|f| f.path().to_owned()).collect()
    }
}

fn message(id: u32, agent: Option<&str>, time: i64, reviewed: Option<&str>) -> Message {
    Message { id, agent: agent.map(str::to_owned), text: "x".into(), time, edited: None, reviewed: reviewed.map(str::to_owned) }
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
    let comments = [thread(1, &one, vec![message(1, None, 10, None)])];
    assert_eq!(f.since(&comments, feature()), None, "nothing yet");
    let two = f.fix("a", 20);
    let since = f.since(&comments, feature());
    assert_eq!((from(&since), since.as_ref().unwrap().time), (Some((&*one, 1, 1, 1)), 10));
    assert_eq!(f.files(&since.unwrap(), feature()), ["a"]);
    // What is written while reading it leaves it; with more changes, it starts from there.
    let more = [comments[0].clone(), thread(2, &two, vec![message(1, None, 20, None)])];
    assert_eq!(from(&f.since(&more, feature())), Some((&*one, 1, 1, 1)));
    f.fix("both", 21);
    assert_eq!(from(&f.since(&more, feature())), Some((&*two, 1, 1, 1)));
    // Another branch's comments, and an agent's, don't count.
    let other = Thread { branch: "other".into(), ..comments[0].clone() };
    assert_eq!(f.since(&[other], feature()), None);
    let answered = [thread(1, &one, vec![message(1, None, 10, None), message(2, Some("Claude"), 30, Some(&two))])];
    assert_eq!(from(&f.since(&answered, feature())), Some((&*one, 2, 2, 2)));
}

/// A reply is written on what was reviewed then; so is a comment on one commit of it.
#[test]
fn a_reply_begins_a_round_too() {
    let f = Fixture::new();
    let one = f.head();
    let two = f.fix("a", 20);
    f.fix("both", 21);
    let replied = [thread(1, &one, vec![message(1, None, 10, None), message(2, None, 20, Some(&two))])];
    assert_eq!(from(&f.since(&replied, feature())), Some((&*two, 1, 1, 1)));
    let tip = f.head();
    assert_eq!(f.since(&[thread(1, &one, vec![message(1, None, 10, Some(&tip))])], feature()), None);
}

#[test]
fn an_amended_commit_shows_what_was_amended() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![message(1, None, 10, None)])];
    git(&f.path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--amend", "-m", "only reworded"]);
    assert!(f.head() != one && f.since(&comments, feature()).is_none(), "the same code");
    write(&f.path, "a", &text(&[(3, "feature"), (4, "amended")]));
    git(&f.path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-a", "--amend", "-m", "x"]);
    assert_eq!(from(&f.since(&comments, feature())), Some((&*one, 1, 1, 1)));
}

/// Rebased, files only the base changed aren't the agent's.
#[test]
fn files_only_the_base_changed_are_left_out() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![message(1, None, 10, None)])];
    f.rebase();
    f.fix("a", 20);
    let since = f.since(&comments, feature()).unwrap();
    // The base's own lines in a file of both are still there.
    assert_eq!(f.files(&since, feature()), ["a", "both"]);
    // With the working tree, what isn't tracked yet is the agent's.
    write(&f.path, "new", b"new\n");
    let since = f.since(&comments, Target::WorkingTree).unwrap();
    assert_eq!(f.files(&since, Target::WorkingTree), ["a", "both", "new"]);
}

#[test]
fn work_not_committed_is_in_a_round_if_the_comparison_has_it() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![message(1, None, 10, None)])];
    write(&f.path, "both", &text(&[(3, "feature"), (4, "not committed")]));
    // Nothing else: that is what the uncommitted changes are.
    assert_eq!(f.since(&comments, Target::WorkingTree), None);
    write(&f.path, "both", &text(&[(3, "feature")]));
    f.fix("a", 20);
    write(&f.path, "both", &text(&[(3, "feature"), (4, "not committed")]));
    assert_eq!(from(&f.since(&comments, feature())), Some((&*one, 1, 1, 1)));
    assert_eq!(from(&f.since(&comments, Target::WorkingTree)), Some((&*one, 2, 2, 2)));
}

#[test]
fn there_is_no_round_without_its_start() {
    let f = Fixture::new();
    let one = f.head();
    let gone = "0123456789012345678901234567890123456789";
    let mut comments = [thread(1, &one, vec![message(1, None, 10, None)]), thread(2, gone, vec![message(1, None, 20, None)])];
    f.fix("a", 20);
    assert_eq!(f.since(&comments, feature()), None, "not an older one instead");
    comments[1].commit = one.clone();
    assert!(f.since(&comments, feature()).is_some());
    // Undone here, but only not pushed there.
    git(&f.path, &["branch", "pushed", &one]);
    let tip = f.head();
    let on_tip = [thread(1, &tip, vec![message(1, None, 10, None)])];
    let pushed = || Target::Rev("pushed".into());
    assert_eq!(f.query(&on_tip, pushed(), true), None);
    assert_eq!(from(&f.query(&on_tip, pushed(), false)), Some((&*tip, 1, 1, 1)));
    // Merged: the base has what was commented on.
    git(&f.path, &["checkout", "-q", "main"]);
    git(&f.path, &["merge", "-q", "--ff-only", &one]);
    git(&f.path, &["checkout", "-q", "feature"]);
    assert_eq!(f.since(&comments, feature()), None);
}

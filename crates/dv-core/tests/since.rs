//! What changed since the user's comments, on real repositories.

mod common;

use common::{Sandbox, commit_all, git, write};
use dv_core::comments::{Message, Reviewed, Side, Thread};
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
        self.find(threads, Query { target, remote, ..on_main() })
    }

    fn find(&self, threads: &[Thread], q: Query) -> Option<Since> {
        find(&self.repo, threads, &q).unwrap()
    }

    fn files(&self, since: &Since, target: Target) -> Vec<String> {
        let (doc, _) = DiffDocument::load_but(&self.repo, &since.spec(&target, 3), &since.out).unwrap();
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

/// Rebased, files only the base changed aren't the agent's.
#[test]
fn files_only_the_base_changed_are_left_out() {
    let f = Fixture::new();
    let one = f.head();
    let comments = [thread(1, &one, vec![said(1, 10, &one)])];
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

//! Review comments on real repositories: storing them, and following them through what
//! happens to a branch.

mod common;

use common::{Sandbox, commit_all, git, write};
use dv_core::{DiffDocument, DiffSpec};
use dv_core::comments::{CommentError, NewThread, Side, Store, Thread};
use dv_core::follow::{Code, Located, Place, Versions, behind, locate};
use dv_core::git::Repo;
use std::path::{Path, PathBuf};

const FILE: &str = "import a\n\nfn total(price, count) {\n    return price * count\n}\n\nfn other() {\n}\n";
/// The line commented on.
const LINE: u32 = 4;

struct Fixture {
    sandbox: Sandbox,
    path: PathBuf,
    repo: Repo,
}

impl Fixture {
    /// `main`, and `feature` adding `src/total.rs`.
    fn new() -> Fixture {
        let sandbox = Sandbox::new();
        let path = sandbox.init("shop");
        write(&path, "README", b"shop\n");
        commit_all(&path, "base", 1_000);
        git(&path, &["checkout", "-q", "-b", "feature"]);
        write(&path, "src/total.rs", FILE.as_bytes());
        commit_all(&path, "total", 2_000);
        let repo = Repo::new(&path);
        Fixture { sandbox, path, repo }
    }

    fn state(&self) -> PathBuf {
        self.sandbox.join("state")
    }

    fn store(&self) -> Store {
        Store::open(&self.state(), &self.repo).unwrap()
    }

    /// A comment on [`LINE`] of `src/total.rs` as it is in the working tree.
    fn comment(&self) -> Thread {
        self.comment_on("src/total.rs", LINE, LINE)
    }

    fn comment_on(&self, path: &str, start: u32, end: u32) -> Thread {
        let content = std::fs::read(self.path.join(path)).unwrap();
        let commit = git(&self.path, &["rev-parse", "HEAD"]);
        let new = NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side: Side::New, start, end, text: "Why?", content: &content };
        self.store().add(&new).unwrap()
    }

    fn at(&self, t: &Thread, new: Option<&str>) -> Located {
        let versions = Versions { old: Some("main".into()), new: new.map(str::to_owned) };
        locate(&self.repo, &[Code::of(&self.store(), t).unwrap()], &versions).unwrap().remove(0)
    }

    fn edit(&self, from: &str, to: &str) {
        let text = std::fs::read_to_string(self.path.join("src/total.rs")).unwrap();
        assert!(text.contains(from));
        write(&self.path, "src/total.rs", text.replace(from, to).as_bytes());
    }
}

fn lines(start: u32, end: u32, changed: bool) -> Option<Place> {
    Some(Place::Lines { start, end, changed })
}

#[test]
fn comments_on_one_copy_of_a_file_share_its_text() {
    let f = Fixture::new();
    let (a, b) = (f.comment_on("src/total.rs", 4, 4), f.comment_on("src/total.rs", 7, 7));
    assert_eq!(a.saved, b.saved);
    let store = f.store();
    let (one, two) = (Code::of(&store, &a).unwrap(), Code::of(&store, &b).unwrap());
    assert_eq!(&*one.text, FILE);
    assert!(std::sync::Arc::ptr_eq(&one.text, &two.text), "one copy in memory");
}

/// One no comment holds is let go when the comments are read again.
#[test]
fn a_text_no_comment_holds_is_let_go_when_comments_are_read() {
    let f = Fixture::new();
    let a = f.comment_on("src/total.rs", 4, 4);
    let store = f.store();
    drop(Code::of(&store, &a).unwrap());
    store.threads().unwrap();
    assert_eq!(store.texts_held(), 0);
}

#[test]
fn a_comment_follows_its_line() {
    let f = Fixture::new();
    let t = f.comment();
    assert_eq!(f.at(&t, Some("feature")).place, lines(4, 4, false));

    f.edit("import a\n", "import a\nimport b\n");
    commit_all(&f.path, "above", 3_000);
    let moved = f.at(&t, Some("feature"));
    assert_eq!(moved.place, lines(5, 5, false));
    assert!(moved.unchanged());
    assert_eq!(moved.written.iter().map(|l| l.no).collect::<Vec<_>>(), [3, 4, 5]);
    assert_eq!(moved.now.iter().map(|l| l.no).collect::<Vec<_>>(), [4, 5, 6]);

    // Uncommitted: seen in the working tree, not in the branch.
    f.edit("price * count", "price * max(count, 1)");
    let edited = f.at(&t, None);
    assert_eq!(edited.place, lines(5, 5, true));
    assert_eq!(edited.written[1].text, "    return price * count");
    assert_eq!(edited.now[1].text, "    return price * max(count, 1)");
    assert_eq!(f.at(&t, Some("feature")).place, lines(5, 5, false));

    f.edit("    return price * max(count, 1)\n", "");
    let removed = f.at(&t, None);
    assert_eq!(removed.place, Some(Place::Removed { after: 4 }));
    assert!(removed.now.is_empty());
    assert_eq!(removed.written[1].text, "    return price * count");
}

#[test]
fn a_comment_follows_a_renamed_file_and_survives_its_removal() {
    let f = Fixture::new();
    let t = f.comment();
    git(&f.path, &["mv", "src/total.rs", "src/sum.rs"]);
    let renamed = f.at(&t, None);
    assert_eq!((renamed.path.as_str(), renamed.place), ("src/sum.rs", lines(4, 4, false)), "in the working tree");
    commit_all(&f.path, "rename", 3_000);
    let renamed = f.at(&t, Some("feature"));
    assert_eq!((renamed.path.as_str(), renamed.place), ("src/sum.rs", lines(4, 4, false)), "committed");

    git(&f.path, &["rm", "-q", "src/sum.rs"]);
    commit_all(&f.path, "remove", 4_000);
    let gone = f.at(&t, Some("feature"));
    assert_eq!((gone.path.as_str(), gone.place), ("src/total.rs", None));
    assert_eq!(gone.written[1].text, "    return price * count", "the lines are still there");
}

#[test]
fn a_comment_on_uncommitted_code_stays_with_it() {
    let f = Fixture::new();
    write(&f.path, "src/new.rs", b"one\ntwo\nthree\n");
    let t = f.comment_on("src/new.rs", 2, 2);
    assert_eq!(f.at(&t, None).place, lines(2, 2, false));
    write(&f.path, "src/new.rs", b"zero\none\ntwo\nthree\n");
    commit_all(&f.path, "new", 3_000);
    assert_eq!(f.at(&t, Some("feature")).place, lines(3, 3, false));
}

#[test]
fn a_comment_survives_a_rebase_and_a_commit_git_dropped() {
    let f = Fixture::new();
    let t = f.comment();
    f.edit("import a\n", "import a\nimport b\n");
    commit_all(&f.path, "more", 3_000);
    // The branch squashed onto a newer main; its old commits thrown away.
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "README", b"shop 2\n");
    commit_all(&f.path, "newer", 4_000);
    git(&f.path, &["merge", "-q", "--squash", "feature"]);
    commit_all(&f.path, "squashed", 5_000);
    git(&f.path, &["branch", "-q", "-M", "main", "feature"]);
    git(&f.path, &["reflog", "expire", "--expire=now", "--all"]);
    git(&f.path, &["gc", "-q", "--prune=now"]);
    assert!(Repo::new(&f.path).run(&["cat-file", "-e", &t.commit]).is_err(), "the commit is gone");
    assert_eq!(f.at(&t, Some("feature")).place, lines(5, 5, false));
    // Only a rename can't be followed without it.
    git(&f.path, &["mv", "src/total.rs", "src/sum.rs"]);
    assert_eq!(f.at(&t, None).place, None);
}

#[test]
fn comments_on_the_old_side_follow_the_old_side() {
    let f = Fixture::new();
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "README", b"new first line\nshop\n");
    commit_all(&f.path, "readme", 3_000);
    let new = NewThread { branch: "feature", commit: "x", uncommitted: false, path: "README", side: Side::Old, start: 1, end: 1, text: "Keep it", content: b"shop\n" };
    let t = f.store().add(&new).unwrap();
    let at = |old: Option<&str>| locate(&f.repo, &[Code::of(&f.store(), &t).unwrap()], &Versions { old: old.map(str::to_owned), new: None }).unwrap().remove(0);
    assert_eq!(at(Some("main")).place, lines(2, 2, false));
    assert_eq!(at(Some("feature")).place, lines(1, 1, false));
    assert_eq!(at(None).place, lines(1, 1, false), "as written");
}

#[test]
fn finished_work_is_behind_the_base() {
    let f = Fixture::new();
    let (base, first) = (git(&f.path, &["rev-parse", "main"]), git(&f.path, &["rev-parse", "feature"]));
    write(&f.path, "x", b"x\n");
    let second = commit_all(&f.path, "x", 3_000);
    let missing = "1".repeat(40);
    let commits = [base.clone(), first.clone(), second.clone(), missing];
    assert!(behind(&f.repo, &commits, "main").is_empty(), "comments made where the branch started aren't");
    assert_eq!(behind(&f.repo, &commits, &first), [base.clone()].into());
    assert_eq!(behind(&f.repo, &commits, "feature"), [base, first].into());
    assert!(behind(&f.repo, &[], "main").is_empty());
}

#[test]
fn a_thread_goes_through_replies_resolving_and_reopening() {
    let f = Fixture::new();
    assert!(f.store().threads().unwrap().is_empty());
    assert!(!f.state().exists(), "reading creates nothing");
    let t = f.comment();
    let s = f.store();
    assert_eq!((t.id, t.is_open(), t.messages[0].text.as_str()), (1, true, "Why?"));
    s.reply(1, Some("Claude"), "Because.").unwrap();
    let t = s.resolve(1, Some("Claude"), Some("Fixed.")).unwrap();
    assert_eq!(t.resolved.as_ref().unwrap().agent.as_deref(), Some("Claude"));
    assert_eq!(t.messages.iter().map(|m| (m.agent.as_deref(), m.text.as_str())).collect::<Vec<_>>(), [
        (None, "Why?"),
        (Some("Claude"), "Because."),
        (Some("Claude"), "Fixed.")
    ]);
    assert!(matches!(s.resolve(1, None, None), Err(CommentError::AlreadyResolved(1))));
    assert!(!s.reply(1, Some("Claude"), "Also this.").unwrap().is_open(), "an agent's reply doesn't reopen it");
    assert!(s.reply(1, None, "Not quite").unwrap().is_open(), "the user's does");
    s.resolve(1, None, None).unwrap();
    assert!(s.reopen(1).unwrap().is_open());

    // Only the user's own messages change.
    let t = s.edit(1, 1, "Why?", " Why not? ").unwrap();
    assert_eq!((t.messages[0].text.as_str(), t.messages[0].edited.is_some()), ("Why not?", true));
    assert!(matches!(s.edit(1, 2, "", "x"), Err(CommentError::Missing(1))));
    assert!(matches!(s.reply(1, None, "  \n"), Err(CommentError::Empty)));
    assert!(matches!(s.reply(9, None, "x"), Err(CommentError::Missing(9))));
    assert_eq!(s.threads().unwrap(), [t]);
}

#[test]
fn deleting_takes_the_saved_copy_with_the_last_comment_and_never_reuses_a_number() {
    let f = Fixture::new();
    let (a, b) = (f.comment(), f.comment_on("src/total.rs", 1, 1));
    assert_eq!((a.id, b.id, a.saved == b.saved), (1, 2, true));
    let s = f.store();
    let reply = s.reply(2, None, "More").unwrap().messages[1].id;
    assert_eq!(s.delete(2, reply).unwrap().unwrap().messages.len(), 1);
    assert_eq!(s.delete(1, 1).unwrap(), None);
    assert_eq!(s.saved(&b).unwrap(), FILE);
    assert_eq!(s.delete(2, 1).unwrap(), None);
    assert!(s.saved(&b).is_err());
    assert!(s.threads().unwrap().is_empty());
    assert_eq!(f.comment().id, 3);
}

#[test]
fn worktrees_share_comments_and_a_moved_repository_keeps_them() {
    let f = Fixture::new();
    f.comment();
    let linked = f.sandbox.join("linked");
    git(&f.path, &["worktree", "add", "-q", linked.to_str().unwrap(), "main"]);
    let open = |p: &Path| Store::open(&f.state(), &Repo::new(p)).unwrap();
    assert_eq!(open(&linked).threads().unwrap().len(), 1);
    assert_eq!(open(&linked).repository(), f.store().repository());
    assert_eq!(open(&f.path.join("src")).threads().unwrap().len(), 1, "from a folder inside");

    // A copy is another repository while the original is there.
    let copy = f.sandbox.join("copy");
    git(&f.sandbox.path, &["clone", "-q", f.path.to_str().unwrap(), copy.to_str().unwrap()]);
    assert!(open(&copy).threads().unwrap().is_empty());

    let moved = f.sandbox.join("moved");
    std::fs::rename(&f.path, &moved).unwrap();
    assert_eq!(open(&moved).threads().unwrap().len(), 1);
    assert_eq!(open(&moved).reply(1, None, "Still here").unwrap().messages.len(), 2);

    // Another repository where this one was doesn't get its comments.
    let other = f.sandbox.init("moved2");
    write(&other, "a", b"a\n");
    commit_all(&other, "other", 9_000);
    std::fs::remove_dir_all(&moved).unwrap();
    std::fs::rename(&other, &moved).unwrap();
    assert!(open(&moved).threads().unwrap().is_empty());
}

/// Not a test of its own: the other process of the next one.
#[test]
fn writes_replies_for_the_next_test() {
    let Ok(args) = std::env::var("DV_TEST_REPLIES") else { return };
    let (state, repo) = args.split_once('\n').unwrap();
    let store = Store::open(Path::new(state), &Repo::new(repo)).unwrap();
    let me = std::process::id().to_string();
    for i in 0..50 {
        store.reply(1, Some(&me), &i.to_string()).unwrap();
    }
}

#[test]
fn processes_writing_at_the_same_time_lose_nothing() {
    let f = Fixture::new();
    f.comment();
    let args = format!("{}\n{}", f.state().display(), f.path.display());
    let spawn = || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "writes_replies_for_the_next_test"])
            .env("DV_TEST_REPLIES", &args)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let children = [spawn(), spawn(), spawn()];
    for _ in 0..50 {
        f.comment();
    }
    for mut c in children {
        assert!(c.wait().unwrap().success());
    }
    let threads = f.store().threads().unwrap();
    assert_eq!(threads.len(), 51);
    assert_eq!(threads[0].messages.len(), 151);
    let ids: std::collections::HashSet<u32> = threads[0].messages.iter().map(|m| m.id).collect();
    assert_eq!(ids.len(), 151, "every message has its own id");
}

#[test]
fn a_clone_where_a_moved_repository_was_gets_a_folder_of_its_own() {
    let f = Fixture::new();
    let t = f.comment();
    f.store().reply(t.id, Some("agent"), "Because").unwrap();
    let moved = f.sandbox.join("moved");
    std::fs::rename(&f.path, &moved).unwrap();
    let store = Store::open(&f.state(), &Repo::new(&moved)).unwrap();
    assert_eq!(store.threads().unwrap()[0].messages.len(), 2);

    git(&f.sandbox.path, &["clone", "-q", moved.to_str().unwrap(), f.path.to_str().unwrap()]);
    assert!(f.store().threads().unwrap().is_empty());
    assert_eq!(f.comment_on("README", 1, 1).id, 1);
    let kept = Store::open(&f.state(), &Repo::new(&moved)).unwrap().threads().unwrap();
    assert_eq!((kept.len(), kept[0].path.as_str(), kept[0].messages.len()), (1, "src/total.rs", 2));
}

#[test]
fn a_damaged_folder_is_an_error_and_is_left_alone() {
    let f = Fixture::new();
    f.comment();
    let entries = std::fs::read_dir(f.state().join("comments")).unwrap().map(|e| e.unwrap().path());
    let dir = entries.into_iter().find(|p| p.is_dir()).unwrap();
    let saved = std::fs::read(dir.join("1.json")).unwrap();
    std::fs::write(dir.join("repo.json"), "{").unwrap();
    assert!(f.store().threads().unwrap_err().to_string().contains("repo.json"));
    let new = NewThread { branch: "feature", commit: "", uncommitted: false, path: "README", side: Side::New, start: 1, end: 1, text: "New", content: b"shop\n" };
    assert!(f.store().add(&new).is_err());
    assert_eq!(std::fs::read(dir.join("1.json")).unwrap(), saved);
}

#[test]
fn a_deleted_messages_number_is_not_given_out_again() {
    let f = Fixture::new();
    let id = f.comment().id;
    let s = f.store();
    let old = s.reply(id, None, "First").unwrap().messages[1].id;
    s.delete(id, old).unwrap();
    let new = s.reply(id, None, "Second").unwrap().messages[1].id;
    assert_ne!(old, new);
    assert!(matches!(s.edit(id, old, "First", "An edit of the first"), Err(CommentError::Missing(_))));
    assert_eq!(s.threads().unwrap()[0].messages[1].text, "Second");
}

#[test]
fn detached_worktrees_of_the_same_name_have_their_own_comments() {
    let f = Fixture::new();
    git(&f.path, &["checkout", "-q", "--detach"]);
    let mut names = vec![f.path.clone()];
    for parent in ["one", "two"] {
        let at = f.sandbox.join(parent).join("shop");
        git(&f.path, &["worktree", "add", "-q", "--detach", at.to_str().unwrap(), "main"]);
        names.push(at);
    }
    let names: std::collections::HashSet<String> = names
        .iter()
        .map(|p| {
            let info = dv_core::RepoInfo::load(p).unwrap();
            dv_core::comments::branch_of(&info, &dv_core::compare::Subject::detect(&info).unwrap())
        })
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
}

#[test]
fn a_comment_follows_lines_moved_elsewhere_in_the_file() {
    let f = Fixture::new();
    let t = f.comment_on("src/total.rs", 3, 5);
    f.edit("fn total(price, count) {\n    return price * count\n}\n\nfn other() {\n}\n", "fn other() {\n}\n\nfn total(price, count) {\n    return price * count\n}\n");
    assert_eq!(f.at(&t, None).place, lines(6, 8, false));
}

#[test]
fn a_file_left_out_of_a_sparse_checkout_is_still_there() {
    let f = Fixture::new();
    let t = f.comment();
    git(&f.path, &["update-index", "--skip-worktree", "src/total.rs"]);
    std::fs::remove_file(f.path.join("src/total.rs")).unwrap();
    assert_eq!(f.at(&t, None).place, lines(LINE, LINE, false));
}

#[test]
fn a_counter_put_back_never_replaces_a_comment() {
    let f = Fixture::new();
    f.comment();
    let entries = std::fs::read_dir(f.state().join("comments")).unwrap().map(|e| e.unwrap().path());
    let counter = entries.into_iter().find(|p| p.is_dir()).unwrap().join("repo.json");
    let saved = std::fs::read(&counter).unwrap();
    let second = f.comment_on("README", 1, 1);
    std::fs::write(&counter, saved).unwrap();
    assert_eq!(f.comment().id, 3);
    let threads = f.store().threads().unwrap();
    assert_eq!(threads.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(threads[1], second);
}

#[test]
fn a_clone_doesnt_take_the_comments_of_a_repository_that_moved() {
    let f = Fixture::new();
    f.comment();
    let copy = f.sandbox.join("copy");
    git(&f.sandbox.path, &["clone", "-q", f.path.to_str().unwrap(), copy.to_str().unwrap()]);
    let moved = f.sandbox.join("moved");
    std::fs::rename(&f.path, &moved).unwrap();
    let open = |p: &Path| Store::open(&f.state(), &Repo::new(p)).unwrap();
    // The clone asks first: its first commit is the same, and nothing is at the old place.
    assert!(open(&copy).threads().unwrap().is_empty());
    assert_eq!(open(&moved).threads().unwrap().len(), 1);
    // Once it is really gone, its clone is what is left of it.
    std::fs::remove_dir_all(&moved).unwrap();
    assert_eq!(open(&copy).threads().unwrap().len(), 1);
}

#[test]
fn a_repository_whose_first_commit_was_rewritten_keeps_its_comments() {
    let sandbox = Sandbox::new();
    let path = sandbox.init("new");
    write(&path, "a", b"a\n");
    let first = commit_all(&path, "first", 1_000);
    let open = || Store::open(&sandbox.join("state"), &Repo::new(&path)).unwrap();
    let new = NewThread { branch: "main", commit: &first, uncommitted: false, path: "a", side: Side::New, start: 1, end: 1, text: "Why?", content: b"a\n" };
    open().add(&new).unwrap();
    git(&path, &["-c", "user.name=t", "-c", "user.email=t@e", "commit", "-q", "--amend", "-m", "better"]);
    git(&path, &["reflog", "expire", "--expire=now", "--all"]);
    git(&path, &["gc", "-q", "--prune=now"]);
    assert_eq!(open().threads().unwrap().len(), 1);
}

#[test]
fn a_comment_goes_with_the_rename_not_with_what_replaced_the_file() {
    let f = Fixture::new();
    let t = f.comment();
    git(&f.path, &["mv", "src/total.rs", "src/sum.rs"]);
    write(&f.path, "src/total.rs", b"mod sum;\n\n\npub fn close() {}\n");
    let at = f.at(&t, None);
    assert_eq!((at.path.as_str(), at.place), ("src/sum.rs", lines(4, 4, false)));
    // Only the case: on a disk that ignores it, the old name still reads.
    std::fs::remove_file(f.path.join("src/total.rs")).unwrap();
    git(&f.path, &["mv", "src/sum.rs", "src/Total.rs"]);
    assert_eq!((f.at(&t, None).path.as_str(), f.at(&t, None).place), ("src/Total.rs", lines(4, 4, false)));
}

#[test]
fn a_comment_on_the_old_side_follows_a_rename_there() {
    let f = Fixture::new();
    let commit = git(&f.path, &["rev-parse", "HEAD"]);
    let new = NewThread { branch: "feature", commit: &commit, uncommitted: false, path: "README", side: Side::Old, start: 1, end: 1, text: "Keep it", content: b"shop\n" };
    let t = f.store().add(&new).unwrap();
    git(&f.path, &["checkout", "-q", "main"]);
    git(&f.path, &["mv", "README", "README.md"]);
    commit_all(&f.path, "renamed", 3_000);
    let versions = Versions { old: Some("main".into()), new: None };
    let at = locate(&f.repo, &[Code::of(&f.store(), &t).unwrap()], &versions).unwrap().remove(0);
    assert_eq!((at.path.as_str(), at.place), ("README.md", lines(1, 1, false)));
}

#[test]
fn comments_go_with_a_renamed_branch() {
    let f = Fixture::new();
    f.comment();
    git(&f.path, &["branch", "-m", "feature", "total"]);
    git(&f.path, &["branch", "-m", "total", "sums"]);
    let branches = || f.store().threads().unwrap().iter().map(|t| t.branch.clone()).collect::<Vec<_>>();
    assert_eq!(branches(), ["sums"]);
    // Another branch of that name since is another branch.
    git(&f.path, &["branch", "feature", "main"]);
    assert_eq!(branches(), ["sums"]);
    assert_eq!(f.store().reply(1, None, "Still about this").unwrap().id, 1);
    assert_eq!(branches(), ["sums"]);
}

#[test]
fn a_comment_on_uncommitted_code_is_only_its_branchs() {
    let f = Fixture::new();
    let commit = git(&f.path, &["rev-parse", "HEAD"]);
    let new = |uncommitted| NewThread { branch: "feature", commit: &commit, uncommitted, path: "src/total.rs", side: Side::New, start: LINE, end: LINE, text: "Why?", content: FILE.as_bytes() };
    let (committed, uncommitted) = (f.store().add(&new(false)).unwrap(), f.store().add(&new(true)).unwrap());
    let own = [commit.clone()].into();
    assert!(committed.is_about("feature", &own) && committed.is_about("other", &own));
    assert!(uncommitted.is_about("feature", &own) && !uncommitted.is_about("other", &own));
}

#[test]
fn an_edit_never_replaces_a_newer_text() {
    let f = Fixture::new();
    let t = f.comment();
    f.store().edit(t.id, 1, "Why?", "Why so?").unwrap();
    let stale = f.store().edit(t.id, 1, "Why?", "Why, really?");
    assert!(matches!(stale, Err(CommentError::Changed(now)) if now == "Why so?"));
    assert_eq!(f.store().threads().unwrap()[0].messages[0].text, "Why so?");
    assert_eq!(f.store().edit(t.id, 1, "Why?", "Why so?").unwrap().messages[0].text, "Why so?", "the same change is no conflict");
}

/// Files an agent has just written aren't in git: nothing there says where they came from.
#[test]
fn a_comment_on_a_file_not_in_git_yet_is_on_that_file() {
    let f = Fixture::new();
    write(&f.path, "src/new.rs", FILE.as_bytes());
    let t = f.comment_on("src/new.rs", LINE, LINE);
    assert_eq!((f.at(&t, None).path.as_str(), f.at(&t, None).place), ("src/new.rs", lines(4, 4, false)));
    // Also from a folder inside.
    let inside = Repo::new(f.path.join("src"));
    let versions = Versions { old: None, new: None };
    let at = locate(&inside, &[Code::of(&f.store(), &t).unwrap()], &versions).unwrap().remove(0);
    assert_eq!((at.path.as_str(), at.place), ("src/new.rs", lines(4, 4, false)));
}

/// Branches by the thousand: only those renamed since are looked at.
#[test]
fn many_branches_dont_slow_reading_comments() {
    let f = Fixture::new();
    f.comment();
    let logs = f.path.join(".git/logs/refs/heads/team");
    std::fs::create_dir_all(&logs).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    for i in 0..5_000 {
        let log = std::fs::File::create(logs.join(format!("b{i}"))).unwrap();
        log.set_modified(old).unwrap();
    }
    let start = std::time::Instant::now();
    assert_eq!(f.store().threads().unwrap().len(), 1);
    assert!(start.elapsed() < std::time::Duration::from_millis(500), "{:?}", start.elapsed());
    println!("{:?}", start.elapsed());
}

/// What the app keeps of the review lives in the repository's folder beside the comments, and
/// isn't one of them.
#[test]
fn the_review_kept_beside_the_comments_is_none_of_them() {
    use dv_core::marks::{SEEN_FILE, Seen, VIEWED_FILE, Viewed};
    let f = Fixture::new();
    let store = f.store();
    assert_eq!(store.read_own::<Viewed>(VIEWED_FILE).unwrap(), Viewed::default(), "no folder yet");
    let mut viewed = Viewed::default();
    viewed.set("main...feature", &[(None, Some("src/total.rs"), Some("abc"))], 100);
    store.write_own(VIEWED_FILE, &viewed).unwrap();
    let a = f.comment_on("src/total.rs", 4, 4);
    let mut seen = Seen::default();
    seen.see(a.id, 2);
    store.write_own(SEEN_FILE, &seen).unwrap();
    let again = f.store();
    assert_eq!(again.read_own::<Viewed>(VIEWED_FILE).unwrap(), viewed);
    assert_eq!(again.read_own::<Seen>(SEEN_FILE).unwrap(), seen);
    assert_eq!(again.threads().unwrap().iter().map(|t| t.id).collect::<Vec<_>>(), [a.id]);
}

/// Branches merged into each other have two commits they both come from: the uncommitted changes are
/// compared with the one that the branch is.
#[test]
fn uncommitted_changes_are_compared_after_merges_both_ways() {
    let f = Fixture::new();
    git(&f.path, &["checkout", "-q", "main"]);
    write(&f.path, "main", b"1\n");
    let on_main = commit_all(&f.path, "on main", 3_000);
    git(&f.path, &["merge", "-q", "--no-ff", "-m", "feature", "feature"]);
    git(&f.path, &["checkout", "-q", "feature"]);
    git(&f.path, &["merge", "-q", "--no-ff", "-m", "main", &on_main]);
    write(&f.path, "more", b"more\n");
    commit_all(&f.path, "more", 5_000);
    let files = |spec: DiffSpec| DiffDocument::load(&f.repo, &spec).unwrap().0.diff.files.iter().map(|f| f.path().to_owned()).collect::<Vec<_>>();
    let committed = files(DiffSpec::merge_base("main", "feature"));
    assert!(committed.contains(&"more".to_owned()));
    assert_eq!(files(DiffSpec::working_tree("main", true)), committed);
}

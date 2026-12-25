mod common;

use common::*;
use dv_core::commits::{self, Commit, CommitFile};
use dv_core::model::{Diff, FileStatus};
use dv_core::{DiffDocument, DiffSpec, Repo, parse};
use std::path::Path;

fn cf(path: &str, old_path: Option<&str>, status: FileStatus, additions: u32, deletions: u32, binary: bool) -> CommitFile {
    CommitFile { path: path.into(), old_path: old_path.map(Into::into), status, additions, deletions, binary }
}

fn sorted(mut files: Vec<CommitFile>) -> Vec<CommitFile> {
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

const TAB: &str = "t\tab.txt";
const NEWLINE: &str = "new\nline \"q\".txt";

/// main: root → c1 (modify, rename, delete, binary add, odd names) → c2. Returns the three shas.
fn linear(r: &Path) -> [String; 3] {
    write(r, "a.txt", b"1\n2\n3\n");
    write(r, "sp ace.txt", b"one\ntwo\nthree\nfour\n");
    write(r, TAB, b"t\n");
    write(r, "ünï.txt", b"u\n");
    let root = commit_all(r, "root", 1_000);
    write(r, "a.txt", b"1\nTWO\n3\nfour\n");
    std::fs::create_dir_all(r.join("dir")).unwrap();
    git(r, &["mv", "sp ace.txt", "dir/moved é.txt"]);
    std::fs::remove_file(r.join(TAB)).unwrap();
    write(r, "bin.dat", &[0, 1, 2, 3]);
    write(r, NEWLINE, b"n\n");
    let c1 = commit_all(r, "c1: many\n\nbody text", 2_000);
    write(r, "ünï.txt", b"u\nv\n");
    let c2 = commit_all(r, "c2", 3_000);
    [root, c1, c2]
}

#[test]
fn linear_history_with_odd_paths() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, c1, c2] = linear(&r);
    let repo = Repo::new(&r);
    let mut commits = commits::list(&repo, &root, &c2).unwrap();
    for c in &mut commits {
        c.files = sorted(std::mem::take(&mut c.files));
    }
    assert_eq!(
        commits,
        vec![
            Commit {
                sha: c2.as_str().into(),
                parents: vec![c1.clone()],
                author: "t".into(),
                time: 3_000,
                subject: "c2".into(),
                files: vec![cf("ünï.txt", None, FileStatus::Modified, 1, 0, false)],
            },
            Commit {
                sha: c1.as_str().into(),
                parents: vec![root.clone()],
                author: "t".into(),
                time: 2_000,
                subject: "c1: many".into(),
                files: vec![
                    cf("a.txt", None, FileStatus::Modified, 2, 1, false),
                    cf("bin.dat", None, FileStatus::Added, 0, 0, true),
                    cf("dir/moved é.txt", Some("sp ace.txt"), FileStatus::Renamed, 0, 0, false),
                    cf(NEWLINE, None, FileStatus::Added, 1, 0, false),
                    cf(TAB, None, FileStatus::Deleted, 0, 1, false),
                ],
            },
        ]
    );
}

#[test]
fn branch_names_and_shas_give_the_same_commits() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, _, c2] = linear(&r);
    git(&r, &["branch", "base", &root]);
    let repo = Repo::new(&r);
    let by_name = commits::list(&repo, "base", "main").unwrap();
    assert_eq!(by_name.len(), 2);
    assert_eq!(by_name, commits::list(&repo, &root, &c2).unwrap());
    assert_eq!(commits::list(&repo, "base", "HEAD").unwrap(), by_name);
}

/// Also of a merge, against its first parent, of a root commit and of an empty one.
#[test]
fn commits_and_their_files_can_be_read_apart() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    linear(&r);
    git(&r, &["checkout", "-q", "-b", "side", "main~1"]);
    write(&r, "side.txt", b"s\n");
    commit_all(&r, "side", 4_000);
    git(&r, &["commit", "-q", "--allow-empty", "-m", "nothing"]);
    git(&r, &["checkout", "-q", "main"]);
    git(&r, &["merge", "-q", "--no-ff", "-m", "merge", "side"]);
    git(&r, &["checkout", "-q", "--orphan", "alone"]);
    commit_all(&r, "root", 5_000);
    let repo = Repo::new(&r);
    for (base, target) in [("main~2", "main"), ("main", "alone"), ("main", "main")] {
        let all = commits::list(&repo, base, target).unwrap();
        let mut apart = commits::heads(&repo, base, target).unwrap();
        assert!(apart.iter().all(|c| c.files.is_empty()));
        commits::read_files(&repo, &mut apart).unwrap();
        assert_eq!(apart, all, "{base}..{target}");
    }
}

#[test]
fn empty_range() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    linear(&r);
    let repo = Repo::new(&r);
    assert!(commits::list(&repo, "main", "main").unwrap().is_empty());
    assert!(commits::patches(&repo, "main", "main", 3).unwrap().is_empty());
    // A target behind the base: nothing it has that the base lacks.
    assert!(commits::list(&repo, "main", "main~2").unwrap().is_empty());
}

#[test]
fn bad_revisions_are_errors() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    linear(&r);
    let repo = Repo::new(&r);
    assert!(commits::list(&repo, "main", "nope").is_err());
    assert!(commits::patches(&repo, "nope", "main", 3).is_err());
    assert!(DiffDocument::load_commit(&repo, "nope", 3).is_err());
    // Not an option, even with a leading dash.
    assert!(commits::list(&repo, "--all", "main").is_err());
}

/// main: root → m1 (a.txt) and side: s1 (side.txt), merged into main. Returns (root, m1, s1, merge).
fn merged(r: &Path) -> [String; 4] {
    write(r, "a.txt", b"1\n");
    let root = commit_all(r, "root", 1_000);
    git(r, &["checkout", "-q", "-b", "side"]);
    write(r, "side.txt", b"s\n");
    let s1 = commit_all(r, "s1", 2_000);
    git(r, &["checkout", "-q", "main"]);
    write(r, "a.txt", b"1\n2\n");
    let m1 = commit_all(r, "m1", 3_000);
    git(r, &["merge", "-q", "--no-ff", "--no-commit", "side"]);
    let merge = commit(r, "merge side", 4_000);
    [root, m1, s1, merge]
}

#[test]
fn merge_commits_compare_against_their_first_parent() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, m1, s1, merge] = merged(&r);
    let repo = Repo::new(&r);
    let commits = commits::list(&repo, &root, "main").unwrap();
    let shas: Vec<&str> = commits.iter().map(|c| &*c.sha).collect();
    assert_eq!(shas, [merge.as_str(), m1.as_str(), s1.as_str()]);
    assert_eq!(commits[0].parents, vec![m1.clone(), s1.clone()]);
    assert_eq!(commits[0].files, vec![cf("side.txt", None, FileStatus::Added, 1, 0, false)]);

    let patches = commits::patches(&repo, &root, "main", 3).unwrap();
    assert_eq!(patches.len(), 3);
    let paths = |d: &Diff| d.files.iter().map(|f| f.path().to_owned()).collect::<Vec<_>>();
    assert_eq!(paths(&patches[0].1), ["side.txt"]);
    assert_eq!(paths(&patches[1].1), ["a.txt"]);
    assert_eq!(paths(&patches[2].1), ["side.txt"]);
    let (doc, _) = DiffDocument::load_commit(&repo, &merge, 3).unwrap();
    assert_eq!(paths(&doc.diff), ["side.txt"]);
}

#[test]
fn root_commits_compare_against_the_empty_tree() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, ..] = linear(&r);
    let repo = Repo::new(&r);
    let (doc, _) = DiffDocument::load_commit(&repo, &root, 3).unwrap();
    let files: Vec<_> = doc.diff.files.iter().map(|f| (f.path().to_owned(), f.status, f.additions)).collect();
    assert_eq!(
        files,
        [
            ("a.txt".to_owned(), FileStatus::Added, 3),
            ("sp ace.txt".to_owned(), FileStatus::Added, 4),
            (TAB.to_owned(), FileStatus::Added, 1),
            ("ünï.txt".to_owned(), FileStatus::Added, 1),
        ]
    );

    // An unrelated history: its root commit is in the range.
    git(&r, &["checkout", "-q", "--orphan", "other"]);
    git(&r, &["rm", "-rqf", "."]);
    write(&r, "o.txt", b"o\n");
    let other = commit_all(&r, "other root", 5_000);
    let commits = commits::list(&repo, "main", "other").unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!((&*commits[0].sha, commits[0].parents.len()), (other.as_str(), 0));
    assert_eq!(commits[0].files, vec![cf("o.txt", None, FileStatus::Added, 1, 0, false)]);
    let patches = commits::patches(&repo, "main", "other", 3).unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].1.files[0].path(), "o.txt");
}

fn assert_same_diff(a: &Diff, b: &Diff, what: &str) {
    assert_eq!(a.files, b.files, "{what}: files");
    assert_eq!(a.lines, b.lines, "{what}: lines");
    assert_eq!(a.text, b.text, "{what}: text");
}

#[test]
fn patches_match_each_commits_own_diff() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, ..] = linear(&r);
    // A long file changed in two places, so hunks depend on the context size.
    let long: String = (1..=40).map(|i| format!("line {i}\n")).collect();
    write(&r, "long.txt", long.as_bytes());
    commit_all(&r, "long", 4_000);
    write(&r, "long.txt", long.replace("line 5\n", "five\n").replace("line 30\n", "thirty\n").as_bytes());
    std::fs::remove_file(r.join("a.txt")).unwrap();
    std::fs::write(r.join("no newline.txt"), "x").unwrap();
    commit_all(&r, "edits", 5_000);
    git(&r, &["checkout", "-q", "-b", "side", "HEAD~1"]);
    write(&r, "side.txt", b"s\n");
    commit_all(&r, "side", 6_000);
    git(&r, &["checkout", "-q", "main"]);
    git(&r, &["merge", "-q", "--no-ff", "--no-commit", "side"]);
    commit(&r, "merge", 7_000);

    let repo = Repo::new(&r);
    for context in [0, 3, 10] {
        let commits = commits::list(&repo, &root, "main").unwrap();
        let patches = commits::patches(&repo, &root, "main", context).unwrap();
        assert_eq!(commits.len(), 6);
        assert_eq!(patches.len(), commits.len());
        for (c, (sha, p)) in commits.iter().zip(&patches) {
            assert_eq!(*sha, c.sha);
            let (doc, _) = DiffDocument::load_commit(&repo, &c.sha, context).unwrap();
            assert_same_diff(p, &doc.diff, &format!("{} -U{context}", c.subject));
            // The listed files are the patch's files.
            let mut listed: Vec<&str> = c.files.iter().map(|f| f.path.as_str()).collect();
            let mut patched: Vec<&str> = p.files.iter().map(|f| f.path()).collect();
            listed.sort();
            patched.sort();
            assert_eq!(listed, patched, "{}", c.subject);
            // Same patch as a direct diff against the first parent.
            if let Some(parent) = c.parents.first() {
                let spec = DiffSpec { context, ..DiffSpec::direct(parent, &c.sha) };
                let direct = parse::parse(&repo.diff(&spec).unwrap()).unwrap();
                assert_same_diff(p, &direct, &format!("{} vs git diff", c.subject));
            }
        }
    }
}

#[test]
fn load_commit_uses_the_context_size() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let long: String = (1..=20).map(|i| format!("{i}\n")).collect();
    write(&r, "f.txt", long.as_bytes());
    commit_all(&r, "init", 1_000);
    write(&r, "f.txt", long.replace("10\n", "ten\n").as_bytes());
    let c = commit_all(&r, "ten", 2_000);
    let repo = Repo::new(&r);
    let (doc, _) = DiffDocument::load_commit(&repo, &c, 3).unwrap();
    assert_eq!(doc.diff.lines.len(), 8);
    let (doc, _) = DiffDocument::load_commit(&repo, &c, 0).unwrap();
    assert_eq!(doc.diff.lines.len(), 2);
    // A branch name works too.
    let (doc, _) = DiffDocument::load_commit(&repo, "main", 1).unwrap();
    assert_eq!(doc.diff.lines.len(), 4);
}

#[test]
fn empty_commits_at_both_ends() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"1\n");
    let root = commit_all(&r, "root", 1_000);
    let e1 = commit(&r, "empty first", 2_000);
    write(&r, "a.txt", b"2\n");
    let c = commit_all(&r, "change", 3_000);
    let e2 = commit(&r, "", 4_000);
    let repo = Repo::new(&r);
    let commits = commits::list(&repo, &root, "main").unwrap();
    let got: Vec<(&str, &str, usize)> = commits.iter().map(|c| (&*c.sha, c.subject.as_str(), c.files.len())).collect();
    assert_eq!(got, [(e2.as_str(), "", 0), (c.as_str(), "change", 1), (e1.as_str(), "empty first", 0)]);
    let patches = commits::patches(&repo, &root, "main", 3).unwrap();
    let files: Vec<usize> = patches.iter().map(|(_, d)| d.files.len()).collect();
    assert_eq!(files, [0, 1, 0]);
    let (doc, _) = DiffDocument::load_commit(&repo, &e1, 3).unwrap();
    assert!(doc.diff.files.is_empty() && doc.rows.is_empty());
}

#[test]
fn repository_config_does_not_change_the_output() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, c1, c2] = linear(&r);
    git(&r, &["notes", "add", "-m", "a note", &c1]);
    let repo = Repo::new(&r);
    let clean = (commits::list(&repo, &root, &c2).unwrap(), commits::patches(&repo, &root, &c2, 3).unwrap());
    let root_doc = DiffDocument::load_commit(&repo, &root, 3).unwrap().0.diff;
    for (key, value) in [
        ("log.showRoot", "false"),
        ("log.showSignature", "true"),
        ("diff.renames", "false"),
        ("diff.noprefix", "true"),
        ("diff.submodule", "log"),
        ("diff.external", "false"),
        ("format.pretty", "oneline"),
        ("i18n.logOutputEncoding", "ISO-8859-1"),
        ("notes.displayRef", "refs/notes/commits"),
        ("log.decorate", "full"),
    ] {
        git(&r, &["config", key, value]);
    }
    let (list, patches) = (commits::list(&repo, &root, &c2).unwrap(), commits::patches(&repo, &root, &c2, 3).unwrap());
    assert_eq!(list, clean.0);
    assert_eq!(patches.len(), clean.1.len());
    for ((_, a), (_, b)) in patches.iter().zip(&clean.1) {
        assert_same_diff(a, b, "patches");
    }
    assert_same_diff(&DiffDocument::load_commit(&repo, &root, 3).unwrap().0.diff, &root_doc, "root commit");
}

#[test]
fn unpushed_commits_are_those_on_no_remote() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"1\n");
    let root = commit_all(&r, "root", 1_000);
    let repo = Repo::new(&r);
    write(&r, "a.txt", b"2\n");
    let c1 = commit_all(&r, "c1", 2_000);
    // No remotes: nothing to compare against.
    assert_eq!(commits::unpushed(&repo, &root, &c1).unwrap(), None);

    let origin = sb.join("origin.git");
    git(&sb.path, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&r, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&r, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    git(&r, &["fetch", "-q", "origin"]);
    write(&r, "a.txt", b"3\n");
    let c2 = commit_all(&r, "c2", 3_000);
    let set = commits::unpushed(&repo, &root, &c2).unwrap().expect("has a remote");
    assert!(set.contains(&c2), "c2 is only local");
    assert!(!set.contains(&c1), "c1 is on origin/main");
    assert_eq!(set.len(), 1);
}

/// By a hash, its start, and what may come after it; not what is no commit, or only called so.
#[test]
fn commits_are_found_by_the_names_in_a_text() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let [root, c1, c2] = linear(&r);
    let repo = Repo::new(&r);
    let blob = git(&r, &["rev-parse", "HEAD:a.txt"]);
    // A branch whose name could be a hash's start.
    git(&r, &["branch", "abcdef1", &c1]);
    let names = [&c1[..7], &c1.to_uppercase()[..12], &c2, &format!("{c2}^"), &format!("{}~2", &c2[..9]), &root[..8], "abcdef1", "1234567", &blob, &format!("{root}^")].map(str::to_owned);
    let found = commits::named(&repo, &names).unwrap();
    let of = |i: usize| found.get(&names[i]).map(|n| (n.sha.as_str(), n.parent.as_deref(), n.subject.as_str()));
    let (first, second, third) = ((&*root, None, "root"), (&*c1, Some(&*root), "c1: many"), (&*c2, Some(&*c1), "c2"));
    assert_eq!((0..6).map(of).collect::<Vec<_>>(), [second, second, third, second, first, first].map(Some));
    assert_eq!((6..10).map(of).collect::<Vec<_>>(), [None; 4]);
    assert!(commits::named(&repo, &[]).unwrap().is_empty());
}

/// A commit is as the list has it: its message as it was meant, and without a parent where a shallow
/// clone ends.
#[test]
fn a_commit_named_is_as_git_has_it() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a", b"1\n");
    commit_all(&r, "one", 1_000);
    write(&r, "a", b"2\n");
    write(&r, "message", b"caf\xe9");
    git(&r, &["add", "a"]);
    git(&r, &["-c", "i18n.commitEncoding=ISO-8859-1", "commit", "-q", "-F", "message"]);
    let last = git(&r, &["rev-parse", "HEAD"]);
    let of = |path: &Path| commits::named(&Repo::new(path), std::slice::from_ref(&last)).unwrap().remove(&last).unwrap();
    assert_eq!((of(&r).subject.as_str(), of(&r).parent.is_some()), ("café", true));
    git(&sb.path, &["clone", "-q", "--depth", "1", &format!("file://{}", r.display()), "shallow"]);
    assert_eq!(of(&sb.path.join("shallow")).parent, None);
}

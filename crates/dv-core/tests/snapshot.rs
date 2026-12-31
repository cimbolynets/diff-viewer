mod common;

use common::{Sandbox, commit_all, git, write};
use dv_core::search::{SearchOptions, matcher};
use dv_core::{GitError, Repo, snapshot::{Hit, Occurrences, Texts, Tree, occurrences, visit}};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::symlink;

fn collect(repo: &Repo, rev: Option<&str>) -> (BTreeMap<String, String>, bool) {
    let mut files = BTreeMap::new();
    let incomplete = visit(repo, rev, |p| !p.starts_with('.'), |path, text| {
        assert!(files.insert(path.into(), text.into()).is_none(), "duplicate path: {path}");
        true
    }).unwrap();
    (files, incomplete)
}

#[test]
fn visits_exact_revisions_and_raw_worktree_files_from_the_root() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, ".gitignore", b"ignored.txt\n");
    write(&r, ".gitattributes", b"changed.txt diff=custom filter=custom\n");
    write(&r, "changed.txt", b"first revision\r\n");
    write(&r, "dir/-odd\tname\n.txt", b"unchanged");
    write(&r, "ignored.txt", b"not tracked");
    write(&r, "binary", b"text\0more text");
    write(&r, "invalid-utf8", b"text \xff");
    symlink("changed.txt", r.join("tracked-link")).unwrap();
    let first = commit_all(&r, "first", 1_700_000_000);
    git(&r, &["tag", "first"]);

    write(&r, "changed.txt", b"second revision\n");
    let second = commit_all(&r, "second", 1_700_000_001);
    write(&r, "changed.txt", b"staged contents\n");
    git(&r, &["add", "changed.txt"]);
    write(&r, "changed.txt", b"unstaged contents\n");
    write(&r, "untracked.txt", b"untracked contents\n");
    symlink(s.path.join("outside"), r.join("untracked-link")).unwrap();
    git(&r, &["config", "diff.custom.textconv", "exit 1"]);
    git(&r, &["config", "filter.custom.clean", "exit 1"]);
    git(&r, &["config", "filter.custom.smudge", "exit 1"]);
    git(&r, &["config", "filter.custom.required", "true"]);

    let repo = Repo::new(r.join("dir"));
    let expected = |changed: &str| BTreeMap::from([
        ("changed.txt".into(), changed.into()),
        ("dir/-odd\tname\n.txt".into(), "unchanged".into()),
    ]);
    assert_eq!(collect(&repo, Some("first")), (expected("first revision\r\n"), false));
    assert_eq!(collect(&repo, Some(&first)), (expected("first revision\r\n"), false));
    assert_eq!(collect(&repo, Some(&second)), (expected("second revision\n"), false));
    let mut working = expected("unstaged contents\n");
    working.insert("untracked.txt".into(), "untracked contents\n".into());
    assert_eq!(collect(&repo, None), (working, false));
    assert!(visit(&repo, Some("--not-a-revision"), |_| true, |_, _| true).is_err());
}

#[test]
fn a_tree_reads_what_is_asked_for_and_stamps_tell_versions_apart() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, "same.txt", b"same\n");
    write(&r, "dir/changed\n.txt", "first é\n".as_bytes());
    write(&r, "binary", b"a\0b");
    write(&r, ".hidden", b"not wanted");
    symlink("same.txt", r.join("link")).unwrap();
    let first = commit_all(&r, "first", 1_700_000_000);
    write(&r, "dir/changed\n.txt", b"second\n");
    let second = commit_all(&r, "second", 1_700_000_001);
    write(&r, "new.txt", b"untracked\n");

    let repo = Repo::new(r.join("dir"));
    let open = |rev| Tree::open(&repo, rev, |p| !p.starts_with('.')).unwrap();
    let (mut a, mut b, mut w) = (open(Some(&first)), open(Some(&second)), open(None));
    assert_eq!(a.paths().collect::<Vec<_>>(), ["binary", "dir/changed\n.txt", "same.txt"]);
    assert_eq!(w.paths().collect::<Vec<_>>(), ["binary", "dir/changed\n.txt", "link", "new.txt", "same.txt"]);
    for _ in 0..2 {
        assert_eq!(a.read("dir/changed\n.txt").as_deref(), Some("first é\n"));
        assert_eq!(b.read("dir/changed\n.txt").as_deref(), Some("second\n"));
        assert_eq!(a.read("same.txt").as_deref(), Some("same\n"));
        for path in ["binary", "link", ".hidden", "new.txt", "../repo/same.txt"] {
            assert_eq!(a.read(path), None, "{path}");
        }
    }
    assert_eq!(a.stamp("same.txt"), b.stamp("same.txt"));
    assert_ne!(a.stamp("dir/changed\n.txt"), b.stamp("dir/changed\n.txt"));
    assert_eq!((a.stamp("new.txt"), w.read("link"), w.read(".hidden")), (None, None, None));
    assert_eq!(w.read("new.txt").as_deref(), Some("untracked\n"));
    let before = w.stamp("new.txt");
    assert!(before.is_some());
    write(&r, "new.txt", b"Untracked\n");
    assert_ne!(w.stamp("new.txt"), before);
    assert_eq!(w.read("new.txt").as_deref(), Some("Untracked\n"));
    fs::remove_file(r.join("new.txt")).unwrap();
    assert_eq!((w.read("new.txt"), w.stamp("new.txt")), (None, None));
}

#[test]
fn texts_are_read_by_path_from_a_revision_or_the_working_tree_without_a_listing() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, "a.ts", b"first\n");
    write(&r, "dir/with space.ts", b"spaced\n");
    write(&r, "binary", b"text\0more");
    let first = commit_all(&r, "first", 1_700_000_000);
    write(&r, "a.ts", b"second\n");
    // From a subdirectory: paths are from the top level, and only plain ones are read.
    let repo = Repo::new(r.join("dir"));
    let asked = ["a.ts", "dir/with space.ts", "binary", "dir", "gone.ts", "../repo/a.ts", "./a.ts", ""];
    let texts = |pairs: &[(&str, &str)]| pairs.iter().map(|(p, t)| ((*p).to_owned(), (*t).to_owned())).collect::<HashMap<_, _>>();
    let mut at = Texts::open(&repo, Some(&first)).unwrap();
    assert_eq!(at.read(&asked), texts(&[("a.ts", "first\n"), ("dir/with space.ts", "spaced\n")]));
    // The same reader goes on.
    assert_eq!(at.read(&["a.ts"]), texts(&[("a.ts", "first\n")]));
    assert_eq!(Texts::open(&repo, None).unwrap().read(&asked), texts(&[("a.ts", "second\n"), ("dir/with space.ts", "spaced\n")]));
    assert_eq!(Texts::open(&repo, Some("no-such-revision")).unwrap().read(&asked), HashMap::new());
}

#[test]
fn a_reader_holds_no_pipe_it_was_not_given() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, "a.ts", b"a\n");
    commit_all(&r, "first", 1_700_000_000);
    let mut reader = None;
    assert!(dv_platform::testing::leaves_pipes_alone(|| reader = Some(Texts::open(&Repo::new(&r), Some("HEAD")).unwrap())));
    assert_eq!(reader.unwrap().read(&["a.ts"]).len(), 1, "it ran on");
}

#[test]
fn a_symlinked_directory_does_not_expose_a_tracked_paths_external_contents() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, "dir/sub/file", b"tracked");
    commit_all(&r, "tracked", 1_700_000_000);
    let outside = s.join("outside");
    fs::rename(r.join("dir"), &outside).unwrap();
    write(&outside, "sub/file", b"external");
    symlink(outside, r.join("dir")).unwrap();

    let repo = Repo::new(r);
    assert_eq!(collect(&repo, None), (BTreeMap::new(), false));
    assert_eq!(collect(&repo, Some("HEAD")).0["dir/sub/file"], "tracked");
}

#[test]
fn reports_only_wanted_unavailable_sources_and_keeps_reading_other_blobs() {
    let s = Sandbox::new();
    let r = s.init("repo");
    fs::File::create(r.join("big")).unwrap().set_len(8 * 1024 * 1024).unwrap();
    write(&r, "missing", b"unique blob which will go missing");
    for n in 0..300 {
        write(&r, &format!("text-{n:03}"), b"present");
    }
    commit_all(&r, "sources", 1_700_000_000);
    let oid = git(&r, &["rev-parse", "HEAD:missing"]);
    let (fanout, name) = oid.split_at(2);
    fs::remove_file(r.join(".git/objects").join(fanout).join(name)).unwrap();
    fs::remove_file(r.join("missing")).unwrap();

    let repo = Repo::new(r);
    for rev in [None, Some("HEAD")] {
        let (files, incomplete) = collect(&repo, rev);
        assert!(incomplete);
        assert_eq!(files.len(), 300);
        assert!(files.values().all(|text| text == "present"));
        let mut calls = 0;
        assert!(!visit(&repo, rev, |p| p.starts_with("text-"), |_, _| {
            calls += 1;
            false
        }).unwrap());
        assert_eq!(calls, 1);
    }
}

/// [`occurrences`] of a literal.
fn find(repo: &Repo, rev: Option<&str>, query: &str, case_sensitive: bool, whole_word: bool, limit: usize) -> Result<Occurrences, GitError> {
    let re = matcher(query, SearchOptions { case_sensitive, ..SearchOptions::default() }).unwrap().unwrap();
    occurrences(repo, rev, &re, whole_word, limit, |_| true, || true)
}

#[test]
fn a_repository_is_searched_with_a_regex_until_it_isnt_wanted_any_more() {
    let s = Sandbox::new();
    let r = s.init("repo");
    for n in 0..5 {
        write(&r, &format!("{n}.txt"), format!("id_{n} = {n}\n\nid\n").as_bytes());
    }
    let repo = Repo::new(r);
    let re = |query: &str| matcher(query, SearchOptions { regex: true, ..SearchOptions::default() }).unwrap().unwrap();
    let all = |re: &regex::Regex| occurrences(&repo, None, re, false, usize::MAX, |_| true, || true).unwrap().hits;
    let found: Vec<_> = all(&re(r"ID_\d$|\d$")).iter().map(|h| (h.path.clone(), h.line, h.start, h.end)).collect();
    assert_eq!(found, (0..5).map(|n| (format!("{n}.txt"), 1, 7, 8)).collect::<Vec<_>>());
    assert_eq!(all(&re("=|x*")).len(), 5, "nothing is no match");
    let asked = std::cell::Cell::new(0);
    let wanted = || {
        asked.set(asked.get() + 1);
        asked.get() < 5
    };
    assert_eq!(occurrences(&repo, None, &re("id"), false, usize::MAX, |_| true, wanted).unwrap().hits.len(), 3, "a file, and one in the next");
}

#[test]
fn occurrences_are_literal_and_use_unicode_identifier_boundaries_and_byte_columns() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, "text.js", "é $Foo.foo ρFoo _Foo Foo_ Foo$ Foo\u{301} FOO foo\r\nΣ σ ς\r\nx...".as_bytes());
    let repo = Repo::new(r);

    let line = "é $Foo.foo ρFoo _Foo Foo_ Foo$ Foo\u{301} FOO foo";
    let result = find(&repo, None, "foo", false, true, usize::MAX).unwrap();
    let cols: Vec<_> = result.hits.iter().map(|h| (h.start, h.end)).collect();
    assert_eq!(cols, vec![(8, 11), (39, 42), (43, 46)]);
    assert!(result.hits.iter().all(|h| h.path == "text.js" && h.text == line && h.line == 1));
    assert!(!result.more && !result.incomplete);

    let result = find(&repo, None, "$Foo.foo", true, true, 1).unwrap();
    assert_eq!(result.hits, vec![Hit { path: "text.js".into(), line: 1, start: 3, end: 11, text: line.into() }]);
    assert!(!result.more);
    assert!(find(&repo, None, "$foo.foo", true, true, 1).unwrap().hits.is_empty());

    let result = find(&repo, None, "σ", false, true, 1).unwrap();
    assert_eq!(result.hits, vec![Hit { path: "text.js".into(), line: 2, start: 0, end: 2, text: "Σ σ ς".into() }]);
    assert!(result.more);
    let result = find(&repo, None, "..", true, true, 1).unwrap();
    assert_eq!(result.hits, vec![Hit { path: "text.js".into(), line: 3, start: 2, end: 4, text: "x...".into() }]);
    assert!(find(&repo, None, "σ", false, true, 0).unwrap().more);
    assert!(!find(&repo, None, "absent", false, true, 0).unwrap().more);
}

#[test]
fn occurrences_cap_repeated_long_lines_and_flag_an_extra_match() {
    let s = Sandbox::new();
    let r = s.init("repo");
    let line = "x".repeat(1024 * 1024);
    write(&r, "text", line.as_bytes());
    commit_all(&r, "long line", 1_700_000_000);
    let repo = Repo::new(r);
    let result = find(&repo, Some("HEAD"), "x", true, false, usize::MAX).unwrap();
    assert!(result.more);
    assert!(!result.incomplete);
    assert!(!result.hits.is_empty() && result.hits.len() < 32);
    assert_eq!(result.hits.last().unwrap().text, line);
}

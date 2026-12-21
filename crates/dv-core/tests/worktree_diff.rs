mod common;

use common::*;
use dv_core::model::FileStatus;
use dv_core::repo::{self, RepoInfo};
use dv_core::{DiffSpec, Repo, Target, parse};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::time::{Duration, Instant};

/// (path, status letter, additions, deletions, binary, new mode) per file.
fn summary(raw: &[u8]) -> Vec<(String, char, u32, u32, bool, Option<String>)> {
    let d = parse::parse(raw).expect("parse");
    d.files
        .iter()
        .map(|f| (f.path().to_owned(), f.status.letter(), f.additions, f.deletions, f.binary, f.new_mode.clone()))
        .collect()
}

fn set_executable(p: &Path) {
    let mut perm = std::fs::metadata(p).unwrap().permissions();
    perm.set_mode(0o755);
    std::fs::set_permissions(p, perm).unwrap();
}

/// An untracked binary file has no blob that tells its versions apart: its size and time do.
#[test]
fn an_untracked_binary_file_changed_is_another_change() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "base", 1_700_000_000);
    let changes = || {
        let (mut doc, _) = dv_core::DiffDocument::load(&Repo::new(&r), &DiffSpec::working_tree("HEAD", false)).unwrap();
        doc.find_changes(Some(&r));
        doc.changes.clone()
    };
    write(&r, "i.bin", b"\0one");
    let before = changes();
    assert_eq!(before, changes(), "as it was");
    write(&r, "i.bin", b"\0other");
    assert_ne!(before, changes());
}

/// What `git diff --no-index -- /dev/null <path>` prints for each untracked file, in
/// `ls-files` order, without the `index` line.
fn git_no_index_patches(r: &Path) -> Vec<u8> {
    let list = git_status(r, &["ls-files", "--others", "--exclude-standard", "-z"], &[0]);
    let mut out = Vec::new();
    for p in list.split(|&b| b == 0).filter(|p| !p.is_empty() && !p.ends_with(b"/")) {
        let p = std::str::from_utf8(p).unwrap();
        let patch = git_status(
            r,
            &["diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "--no-index", "--", "/dev/null", p],
            &[1],
        );
        let mut lines = patch.split_inclusive(|&b| b == b'\n');
        let mut skipped = false;
        for l in &mut lines {
            if !skipped && l.starts_with(b"index ") {
                skipped = true;
                continue;
            }
            out.extend_from_slice(l);
        }
    }
    out
}

#[test]
fn spec_constructors_and_range() {
    let s = DiffSpec::merge_base("main", "feat");
    assert_eq!(s.target, Target::Rev("feat".into()));
    assert_eq!(s.range(), "main...feat");
    assert_eq!(DiffSpec::direct("main", "feat").range(), "main..feat");
    let w = DiffSpec::working_tree("main", true);
    assert_eq!((w.target.clone(), w.merge_base, w.context), (Target::WorkingTree, true, 3));
    assert_eq!(w.range(), "main...(working tree)");
    assert_eq!(DiffSpec::working_tree("main", false).range(), "main..(working tree)");
}

#[test]
fn working_tree_diff_has_tracked_and_untracked_changes() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"1\n2\n3\n");
    write(&r, "b.txt", b"b\n");
    write(&r, "c.txt", b"c\n");
    write(&r, ".gitignore", b"ignored.log\n");
    commit_all(&r, "init", 100);

    write(&r, "a.txt", b"1\nTWO\n3\n");
    write(&r, "b.txt", b"b\nb2\n");
    write(&r, "staged new.txt", b"s\n");
    git(&r, &["add", "b.txt", "staged new.txt"]);
    std::fs::remove_file(r.join("c.txt")).unwrap();

    write(&r, "text.txt", b"x\ny\n");
    write(&r, "empty.txt", b"");
    write(&r, "blob.dat", &[0x89, b'P', b'N', b'G', 0, 1, 2, 3]);
    write(&r, "run.sh", b"#!/bin/sh\necho hi\n");
    set_executable(&r.join("run.sh"));
    symlink("text.txt", r.join("link")).unwrap();
    write(&r, "nonl.txt", b"no newline");
    write(&r, "sp ace.txt", b"s\n");
    write(&r, "q\"uote.txt", b"q\n");
    write(&r, "sub/deep.txt", b"d\n");
    write(&r, "ignored.log", b"i\n");
    sb.init("r/nested");
    write(&r, "nested/inner.txt", b"inner\n");

    let raw = Repo::new(&r).diff(&DiffSpec::working_tree("main", true)).unwrap();
    let files = summary(&raw);
    let f = |p: &str, s: char, a: u32, d: u32, bin: bool, mode: Option<&str>| {
        (p.to_owned(), s, a, d, bin, mode.map(str::to_owned))
    };
    assert_eq!(
        files,
        vec![
            // git's own output for tracked changes, staged and unstaged together...
            f("a.txt", 'M', 1, 1, false, None),
            f("b.txt", 'M', 1, 0, false, None),
            f("c.txt", 'D', 0, 1, false, None),
            f("staged new.txt", 'A', 1, 0, false, Some("100644")),
            // ...then the untracked files in `ls-files` order.
            f("blob.dat", 'A', 0, 0, true, Some("100644")),
            f("empty.txt", 'A', 0, 0, false, Some("100644")),
            f("link", 'A', 1, 0, false, Some("120000")),
            f("nonl.txt", 'A', 1, 0, false, Some("100644")),
            f("q\"uote.txt", 'A', 1, 0, false, Some("100644")),
            f("run.sh", 'A', 2, 0, false, Some("100755")),
            f("sp ace.txt", 'A', 1, 0, false, Some("100644")),
            f("sub/deep.txt", 'A', 1, 0, false, Some("100644")),
            f("text.txt", 'A', 2, 0, false, Some("100644")),
        ]
    );
}

#[test]
fn untracked_patches_match_git_no_index() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, ".gitattributes", b"*.nodiff -diff\n*forced.txt diff\nmacro.txt binary\n");
    commit_all(&r, "init", 100);

    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("text.txt", b"x\ny\n".to_vec()),
        ("one.txt", b"single\n".to_vec()),
        ("empty.txt", Vec::new()),
        ("empty.nodiff", Vec::new()),
        ("empty-forced.txt", Vec::new()),
        ("blob.dat", vec![0x89, b'P', b'N', b'G', 0, 1, 2, 3]),
        ("nonl.txt", b"one\ntwo".to_vec()),
        ("crlf.txt", b"a\r\nb\r\n".to_vec()),
        ("blank lines.txt", b"\n\n\n".to_vec()),
        ("sp ace.txt", b"s\n".to_vec()),
        ("q\"uote.txt", b"q\n".to_vec()),
        ("sp ace \"q\".txt", b"s\n".to_vec()),
        ("back\\slash.txt", b"b\n".to_vec()),
        ("tab\tname.txt", b"t\n".to_vec()),
        ("ctrl\x01.txt", b"c\n".to_vec()),
        ("del\x7f.txt", b"d\n".to_vec()),
        ("ünï cödé.txt", b"u\n".to_vec()),
        ("dir/x y.txt", b"d\n".to_vec()),
        ("sp ace.bin", vec![0, 1]),
        ("q\"b.bin", vec![0, 1]),
        ("late-nul.txt", [vec![b'a'; 8000], b"\n\0\n".to_vec()].concat()),
        ("x.nodiff", b"plain\n".to_vec()),
        ("macro.txt", b"plain\n".to_vec()),
        ("forced.txt", b"a\0b\n".to_vec()),
        ("run.sh", b"#!/bin/sh\n".to_vec()),
        ("empty-exec.sh", Vec::new()),
    ];
    for (p, content) in &cases {
        write(&r, p, content);
    }
    set_executable(&r.join("run.sh"));
    set_executable(&r.join("empty-exec.sh"));
    symlink("text.txt", r.join("link")).unwrap();
    symlink("../somewhere else", r.join("dir/link with space")).unwrap();

    let ours = Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap();
    let theirs = git_no_index_patches(&r);
    assert_eq!(String::from_utf8_lossy(&ours), String::from_utf8_lossy(&theirs));
    assert_eq!(ours, theirs);

    let d = parse::parse(&ours).unwrap();
    let mut paths: Vec<_> = d.files.iter().map(|f| f.path().to_owned()).collect();
    let mut expected: Vec<String> = cases.iter().map(|c| c.0.to_owned()).collect();
    expected.extend(["link".to_owned(), "dir/link with space".to_owned()]);
    paths.sort();
    expected.sort();
    assert_eq!(paths, expected);
    assert!(d.files.iter().all(|f| f.status == FileStatus::Added));
    let file = |p: &str| d.files.iter().find(|f| f.path() == p).unwrap();
    assert!(file("x.nodiff").binary && file("macro.txt").binary && file("blob.dat").binary);
    assert!(!file("forced.txt").binary && !file("late-nul.txt").binary);
    assert_eq!(file("late-nul.txt").additions, 2);
    assert_eq!(file("blank lines.txt").additions, 3);
}

#[test]
fn merge_base_working_tree_diff_excludes_changes_on_base() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "x.txt", b"x\n");
    write(&r, "y.txt", b"y\n");
    commit_all(&r, "c1", 100);
    git(&r, &["checkout", "-q", "-b", "feat"]);
    write(&r, "x.txt", b"x\nfeat\n");
    commit_all(&r, "c2", 200);
    git(&r, &["checkout", "-q", "main"]);
    write(&r, "y.txt", b"y\nmain\n");
    commit_all(&r, "c3", 300);
    git(&r, &["checkout", "-q", "feat"]);
    write(&r, "x.txt", b"x\nfeat\nwip\n");
    write(&r, "new.txt", b"n\n");

    let repo = Repo::new(&r);
    let mb = summary(&repo.diff(&DiffSpec::working_tree("main", true)).unwrap());
    let names: Vec<_> = mb.iter().map(|f| (f.0.as_str(), f.1, f.2, f.3)).collect();
    assert_eq!(names, vec![("x.txt", 'M', 2, 0), ("new.txt", 'A', 1, 0)]);

    let direct = summary(&repo.diff(&DiffSpec::working_tree("main", false)).unwrap());
    let names: Vec<_> = direct.iter().map(|f| (f.0.as_str(), f.1, f.2, f.3)).collect();
    assert_eq!(names, vec![("x.txt", 'M', 2, 0), ("y.txt", 'M', 0, 1), ("new.txt", 'A', 1, 0)]);
}

#[test]
fn working_tree_diff_from_a_subdirectory_covers_the_whole_worktree() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "sub/tracked.txt", b"t\n");
    commit_all(&r, "init", 100);
    write(&r, "sub/tracked.txt", b"t\nt\n");
    write(&r, "top.txt", b"top\n");
    write(&r, "sub/inner.txt", b"inner\n");

    let raw = Repo::new(r.join("sub")).diff(&DiffSpec::working_tree("HEAD", true)).unwrap();
    let names: Vec<_> = summary(&raw).into_iter().map(|f| (f.0, f.1)).collect();
    assert_eq!(
        names,
        vec![("sub/tracked.txt".to_owned(), 'M'), ("sub/inner.txt".to_owned(), 'A'), ("top.txt".to_owned(), 'A')]
    );
}

#[test]
fn many_untracked_files_are_fast() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    commit(&r, "init", 100);
    for i in 0..2000 {
        write(&r, &format!("d{}/f{i}.txt", i % 20), format!("line {i}\n").as_bytes());
    }
    let t = Instant::now();
    let raw = Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", true)).unwrap();
    let elapsed = t.elapsed();
    let files = summary(&raw);
    assert_eq!(files.len(), 2000);
    assert!(files.iter().all(|f| f.1 == 'A' && f.2 == 1));
    eprintln!("2,000 untracked files: {:.0} ms", elapsed.as_secs_f64() * 1e3);
    // One process per file would take seconds.
    assert!(elapsed < Duration::from_millis(1500), "took {elapsed:?}");
}

#[test]
fn reading_never_writes_the_index() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    for i in 0..20 {
        write(&r, &format!("f{i}.txt"), format!("{i}\n").as_bytes());
    }
    commit_all(&r, "init", 100);
    git(&r, &["checkout", "-q", "-b", "feat"]);
    write(&r, "f0.txt", b"changed\n");
    commit_all(&r, "feat", 200);
    for i in 1..10 {
        make_stat_dirty(&r.join(format!("f{i}.txt")));
    }
    write(&r, "f10.txt", b"modified\n");
    write(&r, "untracked.txt", b"u\n");

    let before = index_snapshot(&r);
    let repo = Repo::new(&r);
    let raw = repo.diff(&DiffSpec::working_tree("main", true)).unwrap();
    assert_eq!(summary(&raw).len(), 3, "f0 (committed), f10 (modified), untracked; stat-only changes hidden");
    repo.diff(&DiffSpec::working_tree("main", false)).unwrap();
    repo.diff(&DiffSpec::merge_base("main", "feat")).unwrap();
    repo::status(&r).unwrap();
    RepoInfo::load(&r).unwrap();
    repo::merge_base(&repo, "main", "feat").unwrap();
    repo::resolve(&repo, "feat").unwrap();
    assert_eq!(index_snapshot(&r), before);
}

#[test]
fn an_unreadable_untracked_file_is_still_listed() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    commit_all(&r, "init", 100);
    write(&r, "secret.txt", b"s\n");
    std::fs::set_permissions(r.join("secret.txt"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let raw = Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap();
    std::fs::set_permissions(r.join("secret.txt"), std::fs::Permissions::from_mode(0o644)).unwrap();
    let files = summary(&raw);
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!((files[0].0.as_str(), files[0].1, files[0].4), ("secret.txt", 'A', true));
}

#[test]
fn a_binary_diff_driver_makes_untracked_files_binary() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, ".gitattributes", b"*.dat diff=opaque\n*.txt diff=plain\n");
    git(&r, &["config", "diff.opaque.binary", "true"]);
    commit_all(&r, "init", 100);
    write(&r, "x.dat", b"ascii\n");
    write(&r, "y.txt", b"text\n");
    let files = summary(&Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap());
    let binary = |p: &str| files.iter().find(|f| f.0 == p).unwrap().4;
    assert!(binary("x.dat"));
    assert!(!binary("y.txt"), "a driver without binary: by content");
    // As git sees it once tracked.
    git(&r, &["add", "x.dat"]);
    assert!(summary(&Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap()).iter().any(|f| f.0 == "x.dat" && f.4));
}

#[test]
fn viewing_never_writes_the_textconv_cache() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, ".gitattributes", b"*.up diff=upper\n");
    git(&r, &["config", "diff.upper.textconv", "tr a-z A-Z <"]);
    git(&r, &["config", "diff.upper.cachetextconv", "true"]);
    write(&r, "a.up", b"hello\n");
    commit_all(&r, "init", 100);
    git(&r, &["checkout", "-q", "-b", "feat"]);
    write(&r, "a.up", b"world\n");
    let sha = commit_all(&r, "feat", 200);
    let repo = Repo::new(&r);
    let raw = repo.diff(&DiffSpec::merge_base("main", "feat")).unwrap();
    assert!(String::from_utf8_lossy(&raw).contains("+WORLD"), "textconv still applies");
    dv_core::commits::patches(&repo, "main", "feat", 3).unwrap();
    dv_core::DiffDocument::load_commit(&repo, &sha, 3).unwrap();
    assert_eq!(git(&r, &["for-each-ref", "refs/notes"]), "");
}

#[test]
fn the_users_diff_settings_do_not_change_hunks_or_order() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let text = |a: &str, b: &str| (1..=30).map(|i| format!("{}\n", match i { 5 => a.into(), 20 => b.into(), _ => i.to_string() })).collect::<String>();
    write(&r, "a.txt", text("x", "y").as_bytes());
    write(&r, "z.txt", b"z\n");
    commit_all(&r, "init", 100);
    write(&r, "a.txt", text("X", "Y").as_bytes());
    write(&r, "z.txt", b"Z\n");
    let shown = || {
        let d = parse::parse(&Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap()).unwrap();
        d.files.iter().map(|f| (f.path().to_owned(), f.hunks.len())).collect::<Vec<_>>()
    };
    let want = vec![("a.txt".to_owned(), 2), ("z.txt".to_owned(), 1)];
    assert_eq!(shown(), want);
    write(&sb.path, "order", b"z.txt\n");
    git(&r, &["config", "diff.orderFile", sb.join("order").to_str().unwrap()]);
    git(&r, &["config", "diff.interHunkContext", "20"]);
    assert_eq!(shown(), want);
}

#[test]
fn a_text_conversion_set_up_later_is_not_cached_either() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.up", b"a\n");
    commit_all(&r, "one", 100);
    write(&r, "a.up", b"b\n");
    commit_all(&r, "two", 200);
    let repo = Repo::new(&r);
    let spec = DiffSpec::direct("HEAD~1", "HEAD");
    repo.diff(&spec).unwrap();
    write(&r, ".git/info/attributes", b"*.up diff=upper\n");
    git(&r, &["config", "diff.upper.textconv", "tr a-z A-Z <"]);
    git(&r, &["config", "diff.upper.cachetextconv", "true"]);
    assert!(String::from_utf8(repo.diff(&spec).unwrap()).unwrap().contains("+B"));
    assert_eq!(git(&r, &["for-each-ref", "refs/notes"]), "");
}

/// Files that git converts, or tells apart from text its own way, look as they will once added.
#[test]
fn untracked_files_are_converted_like_tracked_ones() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    git(&r, &["config", "diff.body.textconv", "sed 1d"]);
    git(&r, &["config", "diff.txt.binary", "false"]);
    git(&r, &["config", "filter.up.clean", "tr a-z A-Z"]);
    git(&r, &["config", "core.bigFileThreshold", "2k"]);
    write(&r, ".gitattributes", b"*.b diff=body\n*.u working-tree-encoding=UTF-16LE\n*.f filter=up\n*.t diff=txt\n*.rs diff=rust\n*.i ident\n");
    commit_all(&r, "init", 100);
    write(&r, "a.b", b"name\nfirst\n");
    write(&r, "b.u", &"one\ntwo\n".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    write(&r, "c.f", b"abc\n");
    write(&r, "d.t", b"a\0b\n");
    write(&r, "e.rs", b"fn a() {}\n");
    write(&r, "f.txt", "long\n".repeat(600).as_bytes());
    write(&r, "g.i", b"$Id: whatever $\n");
    let ours = Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap();
    let plain = |patch: &[u8]| String::from_utf8_lossy(patch).lines().filter(|l| !l.starts_with("index ")).map(|l| format!("{l}\n")).collect::<String>();
    let ours = plain(&ours);
    assert_eq!(ours, plain(&git_no_index_patches(&r)));
    for part in ["+first", "+two", "+ABC", "+a\0b", "+fn a", "b/f.txt differ", "+$Id$"] {
        assert!(ours.contains(part), "{part}: {ours}");
    }
}

/// Filters of big files (Git LFS) take a while: an image that isn't added yet needs none.
#[test]
fn filters_dont_run_on_untracked_binaries() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let ran = sb.join("ran");
    git(&r, &["config", "filter.slow.clean", &format!("tee '{}'", ran.display())]);
    write(&r, ".gitattributes", b"*.png filter=slow\n");
    commit_all(&r, "init", 100);
    write(&r, "a.png", b"\x89PNG\0\0");
    let files = summary(&Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap());
    assert!(files.iter().any(|f| f.0 == "a.png" && f.4));
    assert!(!ran.exists());
}

#[test]
fn an_untracked_link_is_its_target_path_whatever_is_there() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, ".gitattributes", b"*.txt filter=head\n");
    write(&r, "a.ts", b"a\n");
    commit_all(&r, "first", 1_700_000_000);
    git(&r, &["config", "filter.head.clean", "cat"]);
    // A link to a pipe: opening it would wait for a writer.
    let pipe = s.join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    symlink(&pipe, r.join("link.txt")).unwrap();
    let repo = Repo::new(&r);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(repo.diff(&DiffSpec::working_tree("HEAD", false))).ok());
    let got = rx.recv_timeout(Duration::from_secs(10));
    if got.is_err() {
        // Let the read that waits go, then fail.
        use std::os::unix::fs::OpenOptionsExt;
        let _ = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&pipe);
    }
    let raw = got.expect("the diff came back").unwrap();
    assert_eq!(summary(&raw), [("link.txt".to_owned(), 'A', 1, 0, false, Some("120000".to_owned()))]);
}

#[test]
fn reading_starts_no_file_system_monitor() {
    let s = Sandbox::new();
    let r = s.init("repo");
    write(&r, "a.ts", b"a\n");
    commit_all(&r, "first", 1_700_000_000);
    write(&r, "a.ts", b"b\n");
    write(&r, "new.ts", b"n\n");
    git(&r, &["config", "core.fsmonitor", "true"]);
    Repo::new(&r).diff(&DiffSpec::working_tree("HEAD", false)).unwrap();
    RepoInfo::load(&r).unwrap();
    let started = r.join(".git/fsmonitor--daemon").exists() || r.join(".git/fsmonitor--daemon.ipc").exists();
    if started {
        git_status(&r, &["fsmonitor--daemon", "stop"], &[0, 1]);
    }
    assert!(!started, "a daemon was started");
}

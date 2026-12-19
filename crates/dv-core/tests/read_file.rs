mod common;

use common::*;
use dv_core::Repo;

const BIN: &[u8] = &[0x89, b'P', b'N', b'G', 0, 1, 2, 0xff];

#[test]
fn reads_at_a_revision_and_in_the_working_tree() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"v1\n");
    write(&r, "sub/b.txt", b"b1\n");
    write(&r, "bin.dat", BIN);
    write(&r, "sp ace/ünï.txt", b"u\n");
    write(&r, "st*r.txt", b"glob\n");
    write(&r, "star.txt", b"plain\n");
    let c1 = commit_all(&r, "c1", 1_000);
    write(&r, "a.txt", b"v2\n");
    commit_all(&r, "c2", 2_000);
    write(&r, "a.txt", b"v3 uncommitted");
    write(&r, "untracked.txt", b"new\n");
    std::fs::remove_file(r.join("sub/b.txt")).unwrap();

    let repo = Repo::new(&r);
    let read = |rev: Option<&str>, path: &str| repo.read_file(rev, path).unwrap();
    assert_eq!(read(Some(&c1), "a.txt").as_deref(), Some(&b"v1\n"[..]));
    assert_eq!(read(Some("HEAD"), "a.txt").as_deref(), Some(&b"v2\n"[..]));
    assert_eq!(read(None, "a.txt").as_deref(), Some(&b"v3 uncommitted"[..]));
    assert_eq!(read(Some("HEAD"), "sub/b.txt").as_deref(), Some(&b"b1\n"[..]));
    assert_eq!(read(None, "sub/b.txt"), None);
    assert_eq!(read(None, "untracked.txt").as_deref(), Some(&b"new\n"[..]));
    assert_eq!(read(Some("HEAD"), "untracked.txt"), None);
    assert_eq!(read(Some("HEAD"), "sp ace/ünï.txt").as_deref(), Some(&b"u\n"[..]));
    assert_eq!(read(Some("HEAD"), "bin.dat").as_deref(), Some(BIN));
    assert_eq!(read(None, "bin.dat").as_deref(), Some(BIN));
    // Paths are literal, not patterns.
    assert_eq!(read(Some("HEAD"), "st*r.txt").as_deref(), Some(&b"glob\n"[..]));
    assert_eq!(read(Some("HEAD"), "s*.txt"), None);
    // Missing, directories and paths through a file.
    assert_eq!(read(Some("HEAD"), "missing.txt"), None);
    assert_eq!(read(None, "missing.txt"), None);
    assert_eq!(read(Some("HEAD"), "sub"), None);
    assert_eq!(read(None, "sp ace"), None);
    assert_eq!(read(Some("HEAD"), "a.txt/x"), None);
    assert_eq!(read(None, "a.txt/x"), None);
    assert_eq!(read(None, ""), None);
    assert_eq!(read(None, "../r/a.txt"), None);
    // A bad revision is an error, not a missing file.
    assert!(repo.read_file(Some("nope"), "a.txt").is_err());
    assert!(repo.read_file(Some("--all"), "a.txt").is_err());
}

#[test]
fn paths_are_relative_to_the_top_level_even_from_a_subdirectory() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "top.txt", b"top\n");
    write(&r, "sub/b.txt", b"b1\n");
    commit_all(&r, "c1", 1_000);
    write(&r, "sub/b.txt", b"b2\n");

    let repo = Repo::new(r.join("sub"));
    assert_eq!(repo.read_file(Some("HEAD"), "sub/b.txt").unwrap().as_deref(), Some(&b"b1\n"[..]));
    assert_eq!(repo.read_file(None, "sub/b.txt").unwrap().as_deref(), Some(&b"b2\n"[..]));
    assert_eq!(repo.read_file(Some("HEAD"), "top.txt").unwrap().as_deref(), Some(&b"top\n"[..]));
    assert_eq!(repo.read_file(None, "top.txt").unwrap().as_deref(), Some(&b"top\n"[..]));
    assert_eq!(repo.read_file(Some("HEAD"), "b.txt").unwrap(), None);
    assert_eq!(repo.read_file(None, "b.txt").unwrap(), None);
}

#[test]
fn linked_worktrees_read_their_own_files() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"main\n");
    commit_all(&r, "c1", 1_000);
    git(&r, &["worktree", "add", "-q", "-b", "wt", "../wt"]);
    let wt = sb.join("wt");
    write(&wt, "a.txt", b"linked\n");
    let index = index_snapshot(&wt);
    assert_eq!(Repo::new(wt.join("")).read_file(None, "a.txt").unwrap().as_deref(), Some(&b"linked\n"[..]));
    assert_eq!(Repo::new(&r).read_file(None, "a.txt").unwrap().as_deref(), Some(&b"main\n"[..]));
    assert_eq!(Repo::new(&wt).read_file(Some("wt"), "a.txt").unwrap().as_deref(), Some(&b"main\n"[..]));
    // Reading never touches the index.
    assert_eq!(index_snapshot(&wt), index);
}

#[cfg(unix)]
#[test]
fn symlinks_read_as_their_target() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"a\n");
    std::os::unix::fs::symlink("a.txt", r.join("link")).unwrap();
    commit_all(&r, "c1", 1_000);
    let repo = Repo::new(&r);
    assert_eq!(repo.read_file(Some("HEAD"), "link").unwrap().as_deref(), Some(&b"a.txt"[..]));
    assert_eq!(repo.read_file(None, "link").unwrap().as_deref(), Some(&b"a.txt"[..]));
}

#[test]
fn lists_the_files_of_a_revision_and_of_the_working_tree() {
    let sb = Sandbox::new();
    let lib = sb.init("lib");
    write(&lib, "l.txt", b"l\n");
    commit_all(&lib, "l", 1_000);
    let r = sb.init("r");
    write(&r, ".gitignore", b"out/\n");
    write(&r, "b.txt", b"b\n");
    write(&r, "sub/ünï x.txt", b"u\n");
    write(&r, "gone.txt", b"g\n");
    git(&r, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", lib.to_str().unwrap(), "mod"]);
    let c1 = commit_all(&r, "c1", 1_000);
    write(&r, "a new.txt", b"n\n");
    write(&r, "out/built.txt", b"o\n");
    std::fs::remove_file(r.join("gone.txt")).unwrap();
    std::os::unix::fs::symlink("nowhere", r.join("link")).unwrap();

    // From a directory inside it too.
    for repo in [Repo::new(&r), Repo::new(r.join("sub"))] {
        assert_eq!(repo.list_files(Some(&c1)).unwrap(), [".gitignore", ".gitmodules", "b.txt", "gone.txt", "sub/ünï x.txt"]);
        assert_eq!(repo.list_files(None).unwrap(), [".gitignore", ".gitmodules", "a new.txt", "b.txt", "link", "sub/ünï x.txt"]);
    }
    assert!(Repo::new(&r).list_files(Some("nope")).is_err());
}

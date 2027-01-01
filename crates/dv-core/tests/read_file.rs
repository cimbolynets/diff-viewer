mod common;

use common::*;
use dv_core::Repo;

/// Several files read at once are what each is alone.
fn read_alike(repo: &Repo, revs: &[Option<&str>], paths: &[&str]) {
    let all: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
    for &rev in revs {
        let each = all.iter().filter_map(|p| Some((p.clone(), repo.read_file(rev, p).unwrap()?))).collect();
        assert_eq!(repo.read_files(rev, &all).unwrap(), each, "{rev:?}");
    }
}

#[test]
fn larger_files_are_left_out() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    for (name, size) in [("a.bin", 100), ("b.bin", 101), ("c.bin", 5 << 20)] {
        write(&r, name, &vec![0; size]);
    }
    let c = commit_all(&r, "c", 1_000);
    let repo = Repo::new(&r);
    let all = ["a.bin", "b.bin", "c.bin"].map(str::to_owned);
    for rev in [None, Some(c.as_str())] {
        let names = |most| repo.read_files_up_to(most, rev, &all).unwrap().into_keys().collect::<std::collections::BTreeSet<_>>();
        assert_eq!((names(100).len(), names(101).len(), names(5 << 20).len()), (1, 2, 3), "{rev:?}");
        let alone = |path| repo.read_file_up_to(100, rev, path).unwrap().is_some();
        assert!(alone("a.bin") && !alone("b.bin") && !alone("c.bin"), "{rev:?}");
    }
}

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
    let all = ["a.txt", "sub/b.txt", "untracked.txt", "sp ace/ünï.txt", "bin.dat", "st*r.txt", "s*.txt", "missing.txt", "sub", "sub/", "sp ace", "a.txt/x", "", "../r/a.txt"];
    read_alike(&repo, &[Some(&c1), Some("HEAD"), None], &all);
    read_alike(&Repo::new(r.join("sp ace")), &[Some("HEAD"), None], &all);
    assert!(repo.read_files(Some("nope"), &["a.txt", "bin.dat"].map(str::to_owned)).is_err());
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
    read_alike(&repo, &[Some("HEAD"), None], &["link", "a.txt"]);
}

/// Files left out of the working tree are as the index has them; ones larger than what is read in
/// one go are whole.
#[test]
fn several_files_are_read_wherever_they_are() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let large = b"0123456789abcde\n".repeat(300_000);
    write(&r, "in/large.txt", &large);
    write(&r, "in/a.txt", b"a\n");
    write(&r, "out/b.txt", b"b\n");
    commit_all(&r, "c1", 1_000);
    git(&r, &["sparse-checkout", "set", "in"]);
    let repo = Repo::new(&r);
    let all = ["in/large.txt", "in/a.txt", "out/b.txt", "out/none.txt"];
    let read = repo.read_files(None, &all.map(str::to_owned)).unwrap();
    assert!(!r.join("out/b.txt").exists() && read["out/b.txt"] == b"b\n" && read["in/large.txt"] == large);
    read_alike(&repo, &[Some("HEAD"), None], &all);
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

#[test]
fn a_folder_that_is_a_link_now_leads_nowhere() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "dir/a.txt", b"in the repository\n");
    commit_all(&r, "init", 100);
    let outside = sb.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("a.txt"), "a secret\n").unwrap();
    std::fs::remove_dir_all(r.join("dir")).unwrap();
    std::os::unix::fs::symlink(&outside, r.join("dir")).unwrap();
    let repo = Repo::new(&r);
    assert_eq!(repo.read_file(None, "dir/a.txt").unwrap(), None);
    assert_eq!(repo.read_file(None, "dir").unwrap().as_deref(), Some(outside.to_str().unwrap().as_bytes()));
    read_alike(&repo, &[Some("HEAD"), None], &["dir/a.txt", "dir"]);
    assert_eq!(repo.list_files(None).unwrap(), ["dir"]);
}

/// A repository whose files git converts: `x.b` is shown without its first line, `y.u` is UTF-16
/// on disk, `z.f` is stored in capitals. `a.rs` has a driver that converts nothing.
fn converting(sb: &Sandbox) -> std::path::PathBuf {
    let r = sb.init("r");
    git(&r, &["config", "diff.body.textconv", "sed 1d"]);
    git(&r, &["config", "diff.body.cachetextconv", "true"]);
    git(&r, &["config", "filter.up.clean", "tr a-z A-Z"]);
    git(&r, &["config", "filter.up.smudge", "tr A-Z a-z"]);
    write(&r, ".gitattributes", b"*.b diff=body\n*.u working-tree-encoding=UTF-16LE\n*.f filter=up\n*.rs diff=rust\n");
    write(&r, "in/x.b", b"name\nfirst\n");
    write(&r, "y.u", &utf16("one\ntwo\n"));
    write(&r, "z.f", b"abc\n");
    write(&r, "a.rs", b"fn a() {}\n");
    commit_all(&r, "c1", 1_000);
    r
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Comments and the lines around hunks are counted in what git makes of a file, as its diffs are.
#[test]
fn converted_files_read_as_diffs_show_them() {
    let sb = Sandbox::new();
    let r = converting(&sb);
    write(&r, "in/x.b", b"name\nsecond\n");
    write(&r, "y.u", &utf16("one\nthree\n"));
    write(&r, "z.f", b"def");
    write(&r, "new.b", b"title\nbody\n");
    write(&r, "empty.b", b"");
    for repo in [Repo::new(&r), Repo::new(r.join("in"))] {
        let read = |rev: Option<&str>, path: &str| repo.read_file(rev, path).unwrap().map(|b| String::from_utf8(b).unwrap());
        for (path, committed, on_disk) in
            [("in/x.b", "first\n", "second\n"), ("y.u", "one\ntwo\n", "one\nthree\n"), ("z.f", "ABC\n", "DEF"), ("a.rs", "fn a() {}\n", "fn a() {}\n")]
        {
            assert_eq!(read(Some("HEAD"), path).as_deref(), Some(committed), "{path}");
            assert_eq!(read(None, path).as_deref(), Some(on_disk), "{path} on disk");
        }
        assert_eq!(read(None, "new.b").as_deref(), Some("body\n"), "not in git yet");
        assert_eq!(read(None, "empty.b").as_deref(), Some(""));
        assert_eq!(read(None, "gone.b"), None);
        read_alike(&repo, &[Some("HEAD"), None], &["in/x.b", "y.u", "z.f", "a.rs", "new.b", "empty.b", "gone.b"]);
    }
    assert_eq!(git(&r, &["for-each-ref", "refs/notes"]), "", "nothing is cached in the repository");
}

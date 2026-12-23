//! `dv diff --file`: the same as the whole diff has of it, without reading the rest.

mod common;
use common::*;
use serde_json::Value;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// `n` lines that no other `seed` has.
fn text(seed: &str, n: usize) -> String {
    (0..n).map(|i| format!("{seed} line {i}\n")).collect()
}

/// Every file of the comparison, and every folder, asked for alone.
fn each_is_as_in_the_whole(r: &Path, compare: &[&str]) {
    let e = env(r);
    let files = |more: &[&str]| -> Vec<Value> {
        let v = json(&e, &[&["diff"], compare, more].concat());
        v["files"].as_array().unwrap().clone()
    };
    let names = |f: &Value| -> Vec<String> { ["path", "old_path"].iter().filter_map(|k| f[k].as_str().map(str::to_owned)).collect() };
    let whole = files(&[]);
    let mut wanted = BTreeSet::from([".".to_owned()]);
    for name in whole.iter().flat_map(names) {
        wanted.extend(name.match_indices('/').map(|(i, _)| name[..i].to_owned()));
        wanted.insert(name);
    }
    for w in &wanted {
        let has = |f: &&Value| names(f).iter().any(|n| w == "." || n == w || n.starts_with(&format!("{w}/")));
        let expected: Vec<Value> = whole.iter().filter(has).cloned().collect();
        assert_eq!(files(&["--file", w]), expected, "{w}");
    }
}

#[test]
fn only_the_files_asked_for_are_read() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (log, script) = (sb.join("log"), sb.join("read.sh"));
    std::fs::write(&script, format!("#!/bin/sh\ncat \"$1\" >> '{}'\ncat \"$1\"\n", log.display())).unwrap();
    std::fs::set_permissions(&script, PermissionsExt::from_mode(0o755)).unwrap();
    git(&r, &["config", "diff.logged.textconv", script.to_str().unwrap()]);
    write(&r, ".gitattributes", b"*.txt diff=logged\n");
    for name in ["changed", "gone", "moved", "other"] {
        write(&r, &format!("{name}.txt"), text(name, 20).as_bytes());
    }
    commit_all(&r, "init", 1_700_000_000);
    write(&r, "changed.txt", (text("changed", 20) + "more\n").as_bytes());
    write(&r, "other.txt", (text("other", 20) + "more\n").as_bytes());
    git(&r, &["rm", "-q", "gone.txt"]);
    git(&r, &["mv", "moved.txt", "there.txt"]);
    write(&r, "there.txt", (text("moved", 20) + "more\n").as_bytes());
    write(&r, "untracked.txt", text("untracked", 20).as_bytes());
    write(&r, "o*r.txt", text("star", 20).as_bytes());
    git(&r, &["add", "o*r.txt"]);
    for (file, has) in [("changed.txt", "changed"), ("gone.txt", "gone"), ("there.txt", "moved"), ("moved.txt", "moved"), ("untracked.txt", "untracked"), ("o*r.txt", "star")] {
        let _ = std::fs::remove_file(&log);
        assert!(ok(&env(&r), &["diff", "--file", file]).contains(&format!("{has} line 19")), "{file}");
        let read = std::fs::read_to_string(&log).unwrap();
        let of: BTreeSet<&str> = read.lines().filter_map(|l| l.split_once(" line ")).map(|(seed, _)| seed).collect();
        assert_eq!(of, BTreeSet::from([has]), "{file}");
    }
}

#[test]
fn a_file_or_folder_is_as_in_the_whole_diff() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "keep.txt", b"one\n");
    write(&r, "out/of/a.txt", text("a", 40).as_bytes());
    write(&r, "within/b.txt", text("b", 40).as_bytes());
    write(&r, "becomes", text("folder", 40).as_bytes());
    write(&r, "linked", b"text\n");
    write(&r, "near/old.txt", text("near", 40).as_bytes());
    write(&r, "we[i]rd*.txt", b"one\n");
    write(&r, "weird1.txt", b"one\n");
    write(&r, "tab\t\"q\".txt", b"one\n");
    commit_all(&r, "init", 1_700_000_000);

    write(&r, "keep.txt", b"two\n");
    // Across folders, and in one.
    std::fs::create_dir_all(r.join("into")).unwrap();
    git(&r, &["mv", "out/of/a.txt", "into/a.txt"]);
    git(&r, &["mv", "within/b.txt", "within/c.txt"]);
    // A folder now has the name that the renamed file had.
    git(&r, &["mv", "becomes", "became"]);
    write(&r, "becomes/x.txt", b"x\n");
    std::fs::remove_file(r.join("linked")).unwrap();
    std::os::unix::fs::symlink("keep.txt", r.join("linked")).unwrap();
    // The new file beside the one that left is like it, but not as much as the one it became.
    git(&r, &["mv", "near/old.txt", "far.txt"]);
    write(&r, "near/new.txt", (text("near", 25) + &text("else", 15)).as_bytes());
    for name in ["we[i]rd*.txt", "weird1.txt", "tab\t\"q\".txt"] {
        write(&r, name, b"two\n");
    }
    git(&r, &["add", "-A"]);
    write(&r, "un tracked/d.txt", b"d\n");
    write(&r, "within/e.txt", b"e\n");
    each_is_as_in_the_whole(&r, &[]);

    git(&r, &["checkout", "-q", "-b", "feat"]);
    commit_all(&r, "all", 1_700_000_100);
    each_is_as_in_the_whole(&r, &["--base", "main"]);
    each_is_as_in_the_whole(&r, &["--base", "main", "--worktree"]);
}

/// Git looks for renames only up to a number of files, which the ones asked for alone don't reach.
#[test]
fn renames_the_whole_diff_doesnt_find_arent_found_for_a_folder() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    git(&r, &["config", "diff.renameLimit", "1"]);
    for f in ["a/one", "b/two", "c/three"] {
        write(&r, f, text(f, 40).as_bytes());
    }
    commit_all(&r, "init", 1_700_000_000);
    for (from, to) in [("a/one", "a/uno"), ("b/two", "b/dos"), ("c/three", "c/tres")] {
        git(&r, &["mv", from, to]);
        write(&r, to, (text(from, 40) + "more\n").as_bytes());
    }
    git(&r, &["add", "-A"]);
    let files = ok(&env(&r), &["files"]);
    assert!(files.contains("D  +0 -40  a/one\n") && files.contains("A +41  -0  a/uno\n"), "{files}");
    each_is_as_in_the_whole(&r, &[]);
}

#[test]
fn a_name_that_isnt_utf_8_is_found_as_it_is_listed() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "init", 1_700_000_000);
    git(&r, &["checkout", "-q", "-b", "feat"]);
    let blob = git(&r, &["hash-object", "-w", "a.txt"]);
    let entry = [format!("100644,{blob},").as_bytes(), b"caf\xe9.txt"].concat();
    let added = std::process::Command::new("git").arg("-C").arg(&r).args(["update-index", "--add", "--cacheinfo"]).arg(OsStr::from_bytes(&entry)).status();
    assert!(added.unwrap().success());
    commit(&r, "latin", 1_700_000_100);
    git(&r, &["branch", "-q", "tip"]);
    each_is_as_in_the_whole(&r, &["--base", "main", "--branch", "tip"]);
}

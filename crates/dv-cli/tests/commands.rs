//! `dv info/files/diff/search` output on temporary repositories.

mod common;
use common::*;
use serde_json::{Value, json};

#[test]
fn files_text() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let want = "\
A +2 -0  dir with space/new file.txt
D +0 -2  gone.txt
M  -  -  img.bin  [binary]
M +2 -1  keep.txt
R +1 -1  old name.txt => new name.txt
5 files  +5 -4  (HEAD..working tree)
";
    assert_eq!(ok(&env(&r), &["files"]), want);
    // From a subdirectory, and with PATH.
    assert_eq!(ok(&env(&r.join("dir with space")), &["files"]), want);
    assert_eq!(ok(&env(&sb.path), &["files", "mixed"]), want);
}

#[test]
fn files_text_tags_and_quoting() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "run.sh", b"echo\n");
    commit_all(&r, "init", 1_700_000_000);
    std::fs::set_permissions(r.join("run.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    write(&r, "Cargo.lock", b"x\n");
    write(&r, "web/app.min.js", b"y\n");
    write(&r, "tab\there", b"z\n");
    let out = ok(&env(&r), &["files"]);
    assert_eq!(
        out,
        "\
A +1 -0  web/app.min.js  [generated]
A +1 -0  Cargo.lock  [lockfile]
M +0 -0  run.sh  [mode 100644 → 100755]
A +1 -0  \"tab\\there\"
4 files  +3 -0  (HEAD..working tree)
"
    );
    // Nothing to show.
    let clean = sb.init("clean");
    write(&clean, "a", b"a\n");
    commit_all(&clean, "init", 1_700_000_000);
    assert_eq!(ok(&env(&clean), &["files"]), "0 files  +0 -0  (HEAD..working tree)\n");
}

#[test]
fn files_json() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let v = json(&env(&r), &["files"]);
    let file = |status: &str,
                path: &str,
                old: Value,
                a: u32,
                d: u32,
                binary: bool,
                card: Value,
                old_mode: Value,
                new_mode: Value| {
        json!({"status": status, "path": path, "old_path": old, "additions": a, "deletions": d, "binary": binary,
               "card": card, "old_mode": old_mode, "new_mode": new_mode})
    };
    let n = Value::Null;
    assert_eq!(
        v,
        json!({
            "comparison": {"branch": "main", "preset": "uncommitted", "range": "HEAD..working tree", "base": "HEAD",
                           "target": null, "merge_base": false},
            "files": [
                file("A", "dir with space/new file.txt", n.clone(), 2, 0, false, n.clone(), n.clone(), json!("100644")),
                file("D", "gone.txt", n.clone(), 0, 2, false, json!("deleted"), json!("100644"), n.clone()),
                file("M", "img.bin", n.clone(), 0, 0, true, json!("binary"), n.clone(), n.clone()),
                file("M", "keep.txt", n.clone(), 2, 1, false, n.clone(), n.clone(), n.clone()),
                file("R", "new name.txt", json!("old name.txt"), 1, 1, false, n.clone(), n.clone(), n.clone()),
            ],
            "totals": {"files": 5, "additions": 5, "deletions": 4}
        })
    );
}

#[test]
fn json_is_pretty_on_a_terminal() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let compact = ok(&env(&r), &["files", "--json"]);
    assert_eq!(compact.lines().count(), 1);
    let tty = dv_cli::Env { stdout_is_terminal: true, ..env(&r) };
    let pretty = ok(&tty, &["files", "--json"]);
    assert!(pretty.lines().count() > 10);
    assert_eq!(serde_json::from_str::<Value>(&pretty).unwrap(), serde_json::from_str::<Value>(&compact).unwrap());
}

const UNTRACKED_PATCH: &str = "\
diff --git a/dir with space/new file.txt b/dir with space/new file.txt
new file mode 100644
--- /dev/null
+++ b/dir with space/new file.txt\t
@@ -0,0 +1,2 @@
+hello world
+second
";

#[test]
fn diff_text() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let e = env(&r);
    let all = ok(&e, &["diff"]);
    assert_eq!(all.matches("diff --git ").count(), 5);
    assert!(all.ends_with(UNTRACKED_PATCH), "{all}");
    assert!(all.contains("Binary files a/img.bin and b/img.bin differ\n"));

    let renamed = ok(&e, &["diff", "--file", "new name.txt"]);
    assert!(renamed.starts_with("diff --git a/old name.txt b/new name.txt\n"), "{renamed}");
    assert!(renamed.contains("rename from old name.txt\nrename to new name.txt\n"), "{renamed}");
    assert!(renamed.contains("-three\n+THREE\n"), "{renamed}");
    assert_eq!(renamed.matches("diff --git ").count(), 1);
    // By old path, as a directory, several files.
    assert_eq!(ok(&e, &["diff", "--file", "old name.txt"]), renamed);
    assert_eq!(ok(&e, &["diff", "--file", "dir with space"]), UNTRACKED_PATCH);
    assert_eq!(ok(&e, &["diff", "--file", "dir with space/"]), UNTRACKED_PATCH);
    let two = ok(&e, &["diff", "--file", "dir with space/new file.txt", "--file", "new name.txt"]);
    assert_eq!(two, format!("{renamed}{UNTRACKED_PATCH}"));
    let abs = r.join("keep.txt");
    let keep = ok(&e, &["diff", "--file", abs.to_str().unwrap()]);
    assert!(keep.starts_with("diff --git a/keep.txt b/keep.txt\n"), "{keep}");
    // Spelled with `.` and `//` on the way.
    assert_eq!(ok(&e, &["diff", "--file", "dir with space/./new file.txt"]), UNTRACKED_PATCH);
    assert_eq!(ok(&e, &["diff", "--file", "dir with space//new file.txt"]), UNTRACKED_PATCH);
    assert_eq!(ok(&e, &["diff", "--file", &format!("{}/./keep.txt", r.display())]), keep);

    let err = fails(&e, &["diff", "--file", "nope.txt"], 1);
    assert!(err.contains("nope.txt"), "{err}");
    let err = fails(&e, &["diff", "--file", "../mixed/keep.txt"], 1);
    assert!(err.contains("not in the repository"), "{err}");
}

#[test]
fn diff_json() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let e = env(&r);
    let v = json(&e, &["diff"]);
    assert_eq!(v["comparison"]["range"], "HEAD..working tree");
    let paths: Vec<&str> = v["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["dir with space/new file.txt", "gone.txt", "img.bin", "keep.txt", "new name.txt"]);
    assert_eq!(v["files"][2]["hunks"], json!([]));
    let keep = json(&e, &["diff", "--file", "keep.txt"]);
    let line = |kind: &str, old: Value, new: Value, text: &str| json!({"kind": kind, "old_line": old, "new_line": new, "text": text});
    let n = Value::Null;
    assert_eq!(
        keep["files"],
        json!([{
            "status": "M", "path": "keep.txt", "old_path": null, "additions": 2, "deletions": 1, "binary": false,
            "card": null, "old_mode": null, "new_mode": null,
            "hunks": [{
                "old_start": 1, "old_count": 3, "new_start": 1, "new_count": 4, "section": "",
                "lines": [
                    line("context", json!(1), json!(1), "a"),
                    line("removed", json!(2), n.clone(), "b"),
                    line("added", n.clone(), json!(2), "B"),
                    line("context", json!(3), json!(3), "c"),
                    line("added", n.clone(), json!(4), "d"),
                ]
            }]
        }])
    );
}

#[test]
fn diff_json_marks_a_missing_newline() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a", b"x\n");
    commit_all(&r, "init", 1_700_000_000);
    write(&r, "a", b"y");
    let v = json(&env(&r), &["diff"]);
    let kinds: Vec<&str> =
        v["files"][0]["hunks"][0]["lines"].as_array().unwrap().iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["removed", "added", "no-newline"]);
}

#[test]
fn search_text() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let e = env(&r);
    // Removed lines carry the old path and line.
    assert_eq!(ok(&e, &["search", "three"]), "old name.txt:3:1: -three\nnew name.txt:3:1: +THREE\n");
    assert_eq!(ok(&e, &["search", "three", "--case-sensitive"]), "old name.txt:3:1: -three\n");
    assert_eq!(ok(&e, &["search", "two"]), "new name.txt:2:1:  two\n");
    assert_eq!(ok(&e, &["search", "wor.d", "--regex"]), "dir with space/new file.txt:1:7: +hello world\n");
    assert_eq!(ok(&e, &["search", "wor.d"]), "");
    // One line per match.
    assert_eq!(
        ok(&e, &["search", "l", "--case-sensitive"]),
        "dir with space/new file.txt:1:3: +hello world\ndir with space/new file.txt:1:4: +hello world\ndir with space/new file.txt:1:10: +hello world\n"
    );
    // With PATH and a compare option.
    assert_eq!(
        ok(&env(&sb.path), &["search", "THREE", "mixed", "--preset", "uncommitted", "--case-sensitive"]),
        "new name.txt:3:1: +THREE\n"
    );
    let err = fails(&e, &["search", "(", "--regex"], 2);
    assert!(err.contains("regex") && err.contains("usage: dv search"), "{err}");
}

#[test]
fn search_json() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    let v = json(&env(&r), &["search", "three"]);
    assert_eq!(
        v,
        json!({
            "comparison": {"branch": "main", "preset": "uncommitted", "range": "HEAD..working tree", "base": "HEAD",
                           "target": null, "merge_base": false},
            "query": "three", "regex": false, "case_sensitive": false,
            "matches": [
                {"path": "new name.txt", "old_path": "old name.txt", "kind": "removed", "old_line": 3, "new_line": null,
                 "column": 1, "start": 0, "end": 5, "text": "three", "cut": false},
                {"path": "new name.txt", "old_path": "old name.txt", "kind": "added", "old_line": null, "new_line": 3,
                 "column": 1, "start": 0, "end": 5, "text": "THREE", "cut": false},
            ]
        })
    );
    let v = json(&env(&r), &["search", "é|world", "--regex"]);
    assert_eq!(v["matches"][0]["column"], 7);
}

/// Each match of a minified file's one line comes with the part of it around the match.
#[test]
fn search_in_a_long_line() {
    let sb = Sandbox::new();
    let r = sb.init("long");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "one", 1_700_000_000);
    let line: String = (0..2000).map(|i| format!("é{i:04}e;")).collect();
    write(&r, "a.txt", format!("{line}\n").as_bytes());
    let v = json(&env(&r), &["search", "e;"]);
    let matches = v["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2000);
    for (i, m) in matches.iter().enumerate() {
        let (text, start, end) = (m["text"].as_str().unwrap(), m["start"].as_u64().unwrap() as usize, m["end"].as_u64().unwrap() as usize);
        assert_eq!(&text[start..end], "e;", "match {i}");
        assert!(line.contains(text) && text.len() <= 402, "match {i}: {} bytes", text.len());
        assert_eq!(m["column"], i * 8 + 7, "its place in the line itself");
        assert_eq!(m["cut"], true);
    }
    let text = ok(&env(&r), &["search", "0000e;"]);
    assert!(text.starts_with("a.txt:1:3: +é0000e;é0001e;") && text.ends_with("…\n") && text.len() < 300, "{text}");
    let text = ok(&env(&r), &["search", "1999e;"]);
    assert!(text.starts_with("a.txt:1:15995: +…") && text.ends_with("é1999e;\n") && text.len() < 300, "{text}");
}

/// The end of a long line is marked as left out only when some of it is.
#[test]
fn a_long_lines_end_is_marked_only_when_left_out() {
    let sb = Sandbox::new();
    let r = sb.init("long-end");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "one", 1_700_000_000);
    write(&r, "a.txt", format!("{}abc{}\n", "z".repeat(20_000), "x".repeat(200)).as_bytes());
    let text = ok(&env(&r), &["search", "abc"]);
    assert!(text.starts_with("a.txt:1:20001: +…") && text.ends_with(&format!("abc{}\n", "x".repeat(200))), "{text}");
    write(&r, "a.txt", format!("{}abc{}\n", "z".repeat(20_000), "x".repeat(201)).as_bytes());
    assert!(ok(&env(&r), &["search", "abc"]).ends_with("x…\n"));
}

#[test]
fn info_text() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    write(&c, "wip.txt", b"uncommitted\n");
    let p = c.display();
    assert_eq!(
        ok(&env(&c), &["info"]),
        format!(
            "\
repo     clone
root     {p}
head     feat
remote   origin
base     main
presets  uncommitted, local-base, remote-base, upstream, remote-pr
default  remote-base

branches
* feat  origin/feat ↑1  base ↑2  {p}
  main  origin/main ↓1  base =

worktrees
* {p}  feat  1 dirty
"
        )
    );
}

#[test]
fn info_json() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    write(&c, "wip.txt", b"uncommitted\n");
    let wt = sb.join("wt");
    git(&c, &["worktree", "add", "-q", wt.to_str().unwrap(), "main"]);
    let v = json(&env(&c), &["info"]);
    let p = c.to_str().unwrap();
    assert_eq!(v["name"], "clone");
    assert_eq!(v["root"], p);
    assert_eq!(v["main_root"], p);
    assert_eq!(v["head"], json!({"kind": "branch", "name": "feat"}));
    assert_eq!(v["remotes"], json!(["origin"]));
    assert_eq!((&v["remote"], &v["base"]), (&json!("origin"), &json!("main")));
    assert_eq!(v["branch"], "feat");
    assert_eq!(v["presets"], json!(["uncommitted", "local-base", "remote-base", "upstream", "remote-pr"]));
    assert_eq!(v["default_preset"], "remote-base");
    let feat = &v["branches"][0];
    assert_eq!(feat["name"], "feat");
    assert_eq!(feat["time"], 1_700_000_200);
    assert_eq!(feat["sha"], git(&c, &["rev-parse", "feat"]));
    assert_eq!(
        (&feat["upstream"], &feat["upstream_gone"], &feat["ahead_upstream"], &feat["behind_upstream"]),
        (&json!("origin/feat"), &json!(false), &json!(1), &json!(0))
    );
    assert_eq!((&feat["ahead_base"], &feat["behind_base"], &feat["worktree"]), (&json!(2), &json!(0), &json!(p)));
    assert_eq!(v["branches"][1]["worktree"], wt.to_str().unwrap());
    assert_eq!(
        v["worktrees"],
        json!([
            {"path": p, "head": {"kind": "branch", "name": "feat"}, "main": true, "locked": false, "prunable": false, "dirty": 1},
            {"path": wt.to_str().unwrap(), "head": {"kind": "branch", "name": "main"}, "main": false, "locked": false,
             "prunable": false, "dirty": 0},
        ])
    );

    // From the linked worktree, presets for another branch.
    let v = json(&env(&wt), &["info", "--branch", "feat"]);
    assert_eq!(v["root"], wt.to_str().unwrap());
    assert_eq!(v["head"], json!({"kind": "branch", "name": "main"}));
    assert_eq!(v["branch"], "feat");
    assert_eq!(v["presets"], json!(["local-base", "remote-base", "upstream", "remote-pr"]));
    let err = fails(&env(&wt), &["info", "--branch", "nope"], 1);
    assert!(err.contains("nope"), "{err}");
}

#[test]
fn info_detached_and_unborn() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let v = json(&env(&r), &["info"]);
    assert_eq!(v["head"], json!({"kind": "unborn", "name": "main"}));
    assert_eq!((&v["presets"], &v["default_preset"]), (&json!([]), &Value::Null));
    let out = ok(&env(&r), &["info"]);
    assert!(out.contains("head     main (unborn)\n") && out.contains("presets  -\ndefault  -\n"), "{out}");
    write(&r, "a", b"a\n");
    let sha = commit_all(&r, "init", 1_700_000_000);
    git(&r, &["checkout", "-q", "--detach"]);
    let v = json(&env(&r), &["info"]);
    assert_eq!(v["head"], json!({"kind": "detached", "sha": sha}));
    assert_eq!(v["branch"], "HEAD");
    assert!(ok(&env(&r), &["info"]).contains(&format!("head     detached {}\n", &sha[..12])));
}

#[test]
fn queries_outside_a_repository() {
    let sb = Sandbox::new();
    for cmd in ["info", "files", "diff"] {
        let err = fails(&env(&sb.path), &[cmd], 1);
        assert!(err.contains("not a git repository"), "{cmd}: {err}");
    }
    let err = fails(&env(&sb.path), &["search", "x"], 1);
    assert!(err.contains("not a git repository"), "{err}");
    let err = fails(&env(&sb.path), &["files", "nowhere"], 1);
    assert!(err.contains("nowhere"), "{err}");
}

#[test]
fn nothing_writes_to_the_repository() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    // A plain `git status` may refresh the index itself: snapshot after it.
    let status = git(&r, &["status", "--porcelain"]);
    let index = std::fs::read(r.join(".git/index")).unwrap();
    let e = env(&r);
    for args in [&["info"][..], &["files"], &["diff"], &["diff", "--json"], &["search", "e"], &["--wip"]] {
        run(&e, args);
    }
    assert_eq!(std::fs::read(r.join(".git/index")).unwrap(), index);
    assert_eq!(git(&r, &["status", "--porcelain"]), status);
}

#[test]
fn log_text_and_json() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let pushed = git(&c, &["rev-parse", "HEAD~1"]);
    let local = git(&c, &["rev-parse", "HEAD"]);
    assert_eq!(
        ok(&env(&c), &["log", "--preset", "local-base"]),
        format!("{}  +1 -0  unpushed  [unpushed]\n{}  +1 -0  pushed\n2 commits  (main...feat)\n", &local[..7], &pushed[..7])
    );

    let v = json(&env(&c), &["log", "--preset", "local-base"]);
    assert_eq!(v["comparison"]["range"], "main...feat");
    let commits = v["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0]["sha"], local.as_str());
    assert_eq!(commits[0]["parents"], json!([pushed]));
    assert_eq!(commits[0]["subject"], "unpushed");
    assert_eq!(commits[0]["time"], 1_700_000_200);
    assert_eq!(commits[0]["unpushed"], true);
    assert_eq!((commits[0]["additions"].as_u64(), commits[0]["deletions"].as_u64()), (Some(1), Some(0)));
    assert_eq!(
        commits[0]["files"],
        json!([{"status": "A", "path": "local.txt", "old_path": null, "additions": 1, "deletions": 0, "binary": false}])
    );
    assert_eq!(commits[1]["unpushed"], false);
}

#[test]
fn log_without_commits_or_remotes() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    assert_eq!(ok(&env(&r), &["log"]), "0 commits  (HEAD..working tree)\n");
    let v = json(&env(&r), &["log"]);
    assert_eq!(v["commits"], json!([]));
    // A branch of its own, on a repository without remotes: unpushed is unknown.
    git(&r, &["stash", "-q", "-u"]);
    git(&r, &["checkout", "-q", "-b", "topic"]);
    write(&r, "t.txt", b"t\n");
    commit_all(&r, "topic work", 1_700_000_500);
    let v = json(&env(&r), &["log", "--base", "main"]);
    assert_eq!(v["commits"][0]["subject"], "topic work");
    assert_eq!(v["commits"][0]["unpushed"], Value::Null);
    assert!(fails(&env(&r), &["log", "--regex"], 2).contains("unknown option --regex"));
}

/// Where git keeps them composed. Elsewhere they are names of different files.
#[cfg(target_os = "macos")]
#[test]
fn an_accented_path_is_found_however_it_is_spelled() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (composed, decomposed) = ("caf\u{e9}/na\u{ef}ve.txt", "cafe\u{301}/nai\u{308}ve.txt");
    write(&r, composed, b"a\n");
    write(&r, "other.txt", b"a\n");
    commit_all(&r, "init", 1_700_000_000);
    write(&r, composed, b"b\n");
    write(&r, "other.txt", b"b\n");
    let want = ok(&env(&r), &["diff", "--file", composed]);
    assert!(want.contains("+b") && !want.contains("other.txt"), "{want}");
    assert_eq!(ok(&env(&r), &["diff", "--file", decomposed]), want);
    assert_eq!(ok(&env(&r), &["diff", "--file", "cafe\u{301}/"]), want, "the folder");
    assert_eq!(ok(&env(&r), &["diff", "--file", r.join(decomposed).to_str().unwrap()]), want);
}

/// Two lines that read the same: one says how it ends.
#[test]
fn diff_json_says_where_only_the_line_ending_changed() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a", b"x\nsame\n");
    write(&r, "dos", b"x\r\nsame\r\n");
    commit_all(&r, "init", 1_700_000_000);
    write(&r, "a", b"x\r\nsame\n");
    write(&r, "dos", b"y\r\nsame\r\n");
    let v = json(&env(&r), &["diff"]);
    let lines = |f: usize| v["files"][f]["hunks"][0]["lines"].as_array().unwrap().clone();
    let cr: Vec<(&str, bool)> = lines(0).iter().map(|l| (if l["kind"] == "added" { "+" } else { "-" }, l["cr"] == true)).take(2).collect();
    assert_eq!(cr, [("-", false), ("+", true)]);
    assert!(lines(1).iter().all(|l| l.get("cr").is_none()), "all of that file's lines end so");
}

/// Colours are all that a terminal adds: without them it is the same text.
#[test]
fn a_terminal_has_the_same_in_colour() {
    let sb = Sandbox::new();
    let r = mixed_repo(&sb);
    // Lines that look like a patch's own, on both sides, one without an end.
    write(&r, "keep.txt", b"one\n++ b/two\n\n-- a/three\n@@ -1 +1 @@\nlast");
    let plain = env(&r);
    let colours = dv_cli::Env { ink: dv_cli::ink::Ink(true), ..plain.clone() };
    let strip = |s: &str| -> String {
        let mut parts = s.split("\x1b[");
        parts.next().unwrap().to_owned() + &parts.map(|p| p.split_once('m').unwrap().1).collect::<String>()
    };
    for args in [&["files"][..], &["diff"], &["diff", "--file", "keep.txt"], &["log"], &["info"], &["search", "o"], &["help"], &["help", "diff"], &["comments"], &["agents"]] {
        let (with, without) = (ok(&colours, args), ok(&plain, args));
        assert_eq!(strip(&with), without, "{args:?}");
        assert!(with != without || args == ["agents"], "{args:?} has none");
    }
    let diff = ok(&colours, &["diff", "--file", "keep.txt"]);
    for line in ["\x1b[32m+++ b/two\x1b[0m\n", "\x1b[32m+-- a/three\x1b[0m\n", "\x1b[32m+last\x1b[0m\n\\ No newline", "\x1b[1m--- a/keep.txt\x1b[0m\n", "\x1b[36m@@ -"] {
        assert!(diff.contains(line), "{line:?} in {diff}");
    }
    // JSON never has any.
    assert_eq!(ok(&colours, &["files", "--json"]), ok(&plain, &["files", "--json"]));
}

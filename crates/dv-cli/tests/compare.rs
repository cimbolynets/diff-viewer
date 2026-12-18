//! Compare options against real repositories, through `dv files --json`.

mod common;
use common::*;
use serde_json::{Value, json};

/// Sorted paths and the comparison of `dv files ARGS --json`.
fn files(env: &dv_cli::Env, args: &[&str]) -> (Vec<String>, Value) {
    let mut a = vec!["files"];
    a.extend_from_slice(args);
    let v = json(env, &a);
    let mut paths: Vec<String> =
        v["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().to_owned()).collect();
    paths.sort();
    (paths, v["comparison"].clone())
}

fn paths(env: &dv_cli::Env, args: &[&str]) -> Vec<String> {
    files(env, args).0
}

#[test]
fn default_and_each_preset() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    write(&c, "wip.txt", b"uncommitted\n");
    let e = env(&c);
    let (p, cmp) = files(&e, &[]);
    assert_eq!(p, ["feat.txt", "local.txt"]);
    assert_eq!(
        cmp,
        json!({"branch": "feat", "preset": "remote-base", "range": "origin/main...feat", "base": "origin/main", "target": "feat", "merge_base": true})
    );
    let (p, cmp) = files(&e, &["--preset", "uncommitted"]);
    assert_eq!(p, ["wip.txt"]);
    assert_eq!(
        cmp,
        json!({"branch": "feat", "preset": "uncommitted", "range": "HEAD..working tree", "base": "HEAD", "target": null, "merge_base": false})
    );
    assert_eq!(paths(&e, &["--preset", "local-base"]), ["feat.txt", "local.txt"]);
    assert_eq!(paths(&e, &["--preset", "remote-base"]), ["feat.txt", "local.txt"]);
    let (p, cmp) = files(&e, &["--preset", "upstream"]);
    assert_eq!(p, ["local.txt"]);
    assert_eq!(cmp["range"], "origin/feat..feat");
    assert_eq!(paths(&e, &["--preset", "remote-pr"]), ["feat.txt"]);
}

#[test]
fn modes() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    write(&c, "wip.txt", b"uncommitted\n");
    let e = env(&c);
    // Direct against the moved remote main also shows its change, reversed.
    let (p, cmp) = files(&e, &["--direct"]);
    assert_eq!(p, ["b.txt", "feat.txt", "local.txt"]);
    assert_eq!((&cmp["range"], &cmp["merge_base"]), (&json!("origin/main..feat"), &json!(false)));
    let (p, cmp) = files(&e, &["--wip"]);
    assert_eq!(p, ["feat.txt", "local.txt", "wip.txt"]);
    assert_eq!(cmp["range"], "origin/main...working tree");
    assert_eq!(cmp["target"], Value::Null);
    // Swapped, from the merge base: what the base gained since the branch forked.
    let (p, cmp) = files(&e, &["--swap"]);
    assert_eq!(p, ["b.txt"]);
    assert_eq!(cmp["range"], "feat...origin/main");
    let (p, cmp) = files(&e, &["--preset", "local-base", "--swap", "--direct"]);
    assert_eq!(p, ["feat.txt", "local.txt"]);
    assert_eq!(cmp["range"], "feat..main");
    let err = fails(&e, &["files", "--preset", "uncommitted", "--swap"], 1);
    assert!(err.contains("swap"), "{err}");
    let err = fails(&e, &["files", "--preset", "remote-pr", "--wip"], 1);
    assert!(err.contains("working tree"), "{err}");
}

#[test]
fn explicit_ranges() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    write(&c, "wip.txt", b"uncommitted\n");
    let e = env(&c);
    let (p, cmp) = files(&e, &["--base", "main"]);
    assert_eq!(p, ["feat.txt", "local.txt"]);
    assert_eq!(
        cmp,
        json!({"branch": "feat", "preset": null, "range": "main...feat", "base": "main", "target": "feat", "merge_base": true})
    );
    assert_eq!(paths(&e, &["--base", "main", "--target", "origin/feat"]), ["feat.txt"]);
    assert_eq!(
        paths(&e, &["--base", "origin/main", "--target", "feat", "--direct"]),
        ["b.txt", "feat.txt", "local.txt"]
    );
    let (p, cmp) = files(&e, &["--base", "origin/feat", "--worktree"]);
    assert_eq!(p, ["local.txt", "wip.txt"]);
    assert_eq!(cmp["range"], "origin/feat...working tree");
    let err = fails(&e, &["files", "--base", "nope"], 1);
    assert!(err.contains("nope"), "{err}");
    let err = fails(&e, &["files", "--base", "main", "--target", "nope"], 1);
    assert!(err.contains("nope"), "{err}");
}

#[test]
fn another_branch() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    git(&c, &["checkout", "-q", "main"]);
    write(&c, "wip.txt", b"uncommitted on main\n");
    let e = env(&c);
    // The checked-out base branch defaults to Upstream: origin/main..main lacks b.txt.
    let (p, cmp) = files(&e, &[]);
    assert_eq!(p, ["b.txt"]);
    assert_eq!((&cmp["branch"], &cmp["preset"]), (&json!("main"), &json!("upstream")));
    let (p, cmp) = files(&e, &["--branch", "feat"]);
    assert_eq!(p, ["feat.txt", "local.txt"]);
    assert_eq!((&cmp["branch"], &cmp["preset"]), (&json!("feat"), &json!("remote-base")));
    assert_eq!(paths(&e, &["--branch", "feat", "--preset", "upstream"]), ["local.txt"]);
    // Not checked out here: no working tree.
    let err = fails(&e, &["files", "--branch", "feat", "--preset", "uncommitted"], 1);
    assert!(err.contains("uncommitted") && err.contains("local-base"), "{err}");
    let err = fails(&e, &["files", "--branch", "feat", "--wip"], 1);
    assert!(err.contains("not checked out"), "{err}");
    let err = fails(&e, &["files", "--branch", "feat", "--base", "main", "--worktree"], 1);
    assert!(err.contains("not checked out"), "{err}");
    let err = fails(&e, &["files", "--branch", "nope"], 1);
    assert!(err.contains("nope"), "{err}");
}

#[test]
fn unavailable_presets_list_the_available_ones() {
    let sb = Sandbox::new();
    let r = sb.init("solo");
    write(&r, "a.txt", b"1\n");
    commit_all(&r, "init", 1_700_000_000);
    let err = fails(&env(&r), &["files", "--preset", "remote-base"], 1);
    assert!(err.contains("remote-base") && err.contains("uncommitted, local-base"), "{err}");
    let empty = sb.init("empty");
    let err = fails(&env(&empty), &["files"], 1);
    assert!(err.contains("nothing to compare"), "{err}");
}

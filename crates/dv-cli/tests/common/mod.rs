//! Throwaway repositories (independent of the user's git config) and a harness that runs
//! the CLI in-process. Repository helpers are copied from dv-core's tests.

#![allow(dead_code)]

use dv_cli::{Env, Outcome};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs git in `dir` with a neutral config; panics unless the exit code is in `ok`.
#[rustfmt::skip]
pub fn git_status(dir: &Path, args: &[&str], ok: &[i32]) -> Vec<u8> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c", "user.name=t",
            "-c", "user.email=t@example.com",
            "-c", "init.defaultBranch=main",
            "-c", "commit.gpgsign=false",
            "-c", "tag.gpgsign=false",
            "-c", "core.quotePath=false",
            "-c", "protocol.file.allow=always",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .output()
        .expect("spawn git");
    let code = out.status.code().unwrap_or(-1);
    assert!(
        ok.contains(&code),
        "git {args:?} in {} exited {code}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// Runs git in `dir`; panics on failure. Returns trimmed stdout.
pub fn git(dir: &Path, args: &[&str]) -> String {
    String::from_utf8(git_status(dir, args, &[0])).unwrap().trim_end().to_owned()
}

/// A temporary directory with a canonical path (git reports real paths; on macOS the
/// temp dir lives behind the `/var` → `/private/var` symlink).
pub struct Sandbox {
    _dir: tempfile::TempDir,
    pub path: PathBuf,
}

impl Sandbox {
    pub fn new() -> Sandbox {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().canonicalize().unwrap();
        Sandbox { _dir: dir, path }
    }

    pub fn join(&self, p: &str) -> PathBuf {
        self.path.join(p)
    }

    /// `git init` of a new repository `name` inside the sandbox.
    pub fn init(&self, name: &str) -> PathBuf {
        let p = self.join(name);
        std::fs::create_dir_all(&p).unwrap();
        git(&p, &["init", "-q"]);
        p
    }
}

pub fn write(repo: &Path, path: &str, content: &[u8]) {
    let p = repo.join(path);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(p, content).unwrap();
}

/// Commits everything in the worktree at `time` (Unix seconds). Returns the new sha.
pub fn commit_all(repo: &Path, msg: &str, time: i64) -> String {
    git(repo, &["add", "-A"]);
    commit(repo, msg, time)
}

/// Commits the index (allowing empty commits) at `time`.
pub fn commit(repo: &Path, msg: &str, time: i64) -> String {
    let date = format!("@{time} +0000");
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(["commit", "-q", "--allow-empty", "-m", msg])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "commit failed: {}", String::from_utf8_lossy(&out.stderr));
    git(repo, &["rev-parse", "HEAD"])
}

/// A clone of `origin` on branch `feat` (pushed `feat.txt`, plus an unpushed commit with
/// `local.txt`), with `origin/main` one commit (`b.txt`) ahead of the local `main`.
pub fn feature_clone(sb: &Sandbox) -> PathBuf {
    let up = sb.init("up");
    write(&up, "a.txt", b"1\n");
    commit_all(&up, "init", 1_700_000_000);
    git(&sb.path, &["clone", "-q", "--bare", "up", "origin.git"]);
    git(&sb.path, &["clone", "-q", "origin.git", "clone"]);
    let c = sb.join("clone");
    git(&c, &["checkout", "-q", "-b", "feat"]);
    write(&c, "feat.txt", b"pushed\n");
    commit_all(&c, "pushed", 1_700_000_100);
    git(&c, &["push", "-q", "-u", "origin", "feat"]);
    write(&c, "local.txt", b"unpushed\n");
    commit_all(&c, "unpushed", 1_700_000_200);
    // Someone else advances main on the remote.
    write(&up, "b.txt", b"2\n");
    commit_all(&up, "main moves", 1_700_000_300);
    git(&sb.join("origin.git"), &["fetch", "-q", "../up", "main:main"]);
    git(&c, &["fetch", "-q", "origin"]);
    c
}

/// A repository on `main` without remotes whose working tree has a rename (with an
/// edit), a binary change, a modification, a deletion and an untracked file in a
/// directory with a space.
pub fn mixed_repo(sb: &Sandbox) -> PathBuf {
    let r = sb.init("mixed");
    write(&r, "old name.txt", b"one\ntwo\nthree\nfour\nfive\n");
    write(&r, "img.bin", b"\x00\x01\x02bin");
    write(&r, "keep.txt", b"a\nb\nc\n");
    write(&r, "gone.txt", b"x\ny\n");
    commit_all(&r, "init", 1_700_000_000);
    git(&r, &["mv", "old name.txt", "new name.txt"]);
    write(&r, "new name.txt", b"one\ntwo\nTHREE\nfour\nfive\n");
    write(&r, "img.bin", b"\x00\x01\x02bin2");
    write(&r, "keep.txt", b"a\nB\nc\nd\n");
    std::fs::remove_file(r.join("gone.txt")).unwrap();
    write(&r, "dir with space/new file.txt", b"hello world\nsecond\n");
    r
}

/// An environment as a terminal in `cwd` sees it, with no app listening.
pub fn env(cwd: &Path) -> Env {
    Env {
        gui_request: None,
        stdin_is_terminal: true,
        stdout_is_terminal: false,
        ink: Default::default(),
        err_ink: Default::default(),
        started_by_desktop: false,
        cwd: cwd.to_owned(),
        socket: cwd.join("no-app-here.sock"),
        state_dir: cwd.join(".git/dv-state"),
        agent: None,
        exe: "/Applications/Diff Viewer.app/Contents/MacOS/dv".into(),
        command: "dv",
    }
}

pub struct Ran {
    pub outcome: Outcome,
    pub out: String,
    pub err: String,
}

pub fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Runs `dv args` in-process.
pub fn run(env: &Env, args: &[&str]) -> Ran {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let outcome = dv_cli::run(os(args), env, &mut out, &mut err);
    Ran { outcome, out: String::from_utf8(out).unwrap(), err: String::from_utf8(err).unwrap() }
}

/// Runs `dv args`, expecting exit 0 and nothing on stderr; returns stdout.
pub fn ok(env: &Env, args: &[&str]) -> String {
    let r = run(env, args);
    assert_eq!((&r.outcome, r.err.as_str()), (&Outcome::Exit(0), ""), "dv {args:?}");
    r.out
}

/// Runs `dv args`, expecting exit `code`; returns stderr.
pub fn fails(env: &Env, args: &[&str], code: i32) -> String {
    let r = run(env, args);
    assert_eq!(r.outcome, Outcome::Exit(code), "dv {args:?}: stdout {:?}, stderr {:?}", r.out, r.err);
    assert!(r.out.is_empty(), "dv {args:?} printed {:?}", r.out);
    r.err
}

/// `dv args --json`, parsed.
pub fn json(env: &Env, args: &[&str]) -> serde_json::Value {
    let mut a = args.to_vec();
    a.push("--json");
    serde_json::from_str(&ok(env, &a)).unwrap()
}

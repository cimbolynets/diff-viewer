//! Throwaway repositories for integration tests, independent of the user's git config.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

/// Runs git in `dir` with a neutral config; panics unless the exit code is in `ok`.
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

/// Where git makes objects for the app in this run's tests.
pub fn objects() -> PathBuf {
    std::env::temp_dir().join(format!("dv-objects-{}", std::process::id()))
}

impl Sandbox {
    pub fn new() -> Sandbox {
        let dir = tempfile::tempdir().expect("tempdir");
        dv_core::git::keep_objects_in(objects());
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

/// Commits everything in the worktree with fixed author and committer dates (`time`
/// in Unix seconds), so branch ordering by date is deterministic. Returns the new sha.
pub fn commit_all(repo: &Path, msg: &str, time: i64) -> String {
    git(repo, &["add", "-A"]);
    commit(repo, msg, time)
}

/// Commits the index (allowing empty commits and messages) at `time`.
pub fn commit(repo: &Path, msg: &str, time: i64) -> String {
    let date = format!("@{time} +0000");
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(["commit", "-q", "--allow-empty", "--allow-empty-message", "-m", msg])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "commit failed: {}", String::from_utf8_lossy(&out.stderr));
    git(repo, &["rev-parse", "HEAD"])
}

/// Hash, size and mtime of `.git/index` (or of a linked worktree's index).
pub fn index_snapshot(worktree: &Path) -> (u64, u64, SystemTime) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let p = PathBuf::from(git(worktree, &["rev-parse", "--path-format=absolute", "--git-path", "index"]));
    let meta = std::fs::metadata(&p).unwrap();
    let mut h = DefaultHasher::new();
    std::fs::read(&p).unwrap().hash(&mut h);
    (h.finish(), meta.len(), meta.modified().unwrap())
}

/// Sets a file's mtime to an old fixed time: its index entry no longer matches the
/// file's stat data although the content is unchanged ("stat-dirty"), which tempts
/// git to refresh and rewrite the index.
pub fn make_stat_dirty(path: &Path) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
}

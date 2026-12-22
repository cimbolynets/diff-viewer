//! A comparison with a local branch that is behind its upstream. What the branch reviewed has of
//! the upstream shows as its own changes then: others' commits, and files only they changed.

use crate::git::{DiffSpec, GitError, PATCH_ARGS, Repo, Target};
use crate::repo::merge_base;
use std::collections::HashSet;

/// What a comparison shows of the upstream of its base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    /// What the base is behind, e.g. `origin/main`.
    pub upstream: String,
    /// The upstream's commits that the target has and the base lacks.
    pub commits: usize,
    /// Files that are only in the comparison for them: with the upstream they aren't.
    pub files: usize,
}

/// What `spec`, whose target is on the commit `tip`, shows of `upstream`, which its base (a
/// commit) is a copy of. `None`: nothing; or it has nothing else.
pub fn find(repo: &Repo, spec: &DiffSpec, tip: &str, upstream: &str) -> Result<Option<Behind>, GitError> {
    let out = repo.run_allowing(&["merge-base", "--all", "--end-of-options", tip, upstream], 1)?.unwrap_or_default();
    let out = String::from_utf8_lossy(&out);
    // Where the branch left the upstream; several where they were merged both ways.
    let left: Vec<&str> = out.lines().collect();
    let Some(&from) = left.first().filter(|_| !left.contains(&tip)) else { return Ok(None) };
    let mut count = vec!["rev-list", "--count", "--not", &spec.base, "--not"];
    count.extend(&left);
    let commits = String::from_utf8_lossy(&repo.run(&count)?).trim().parse().unwrap_or(0);
    if commits == 0 {
        return Ok(None);
    }
    let base = if spec.merge_base { merge_base(repo, &spec.base, tip)? } else { None };
    let (all, own) = std::thread::scope(|s| {
        let all = s.spawn(|| changed(repo, base.as_deref().unwrap_or(&spec.base), &spec.target));
        (all.join().expect("git thread panicked"), changed(repo, from, &spec.target))
    });
    let own = own?;
    let files = all?.iter().filter(|f| !own.contains(*f)).count();
    Ok(Some(Behind { upstream: upstream.to_owned(), commits, files }))
}

/// The files changed from `base` to `target`, by their names now. (Untracked ones aren't told:
/// they are, whatever the working tree is compared with.)
fn changed(repo: &Repo, base: &str, target: &Target) -> Result<HashSet<Vec<u8>>, GitError> {
    // Unlike the names alone, these are of files with other contents, not just another time.
    let mut args = vec!["diff", "--numstat", "-z"];
    args.extend(PATCH_ARGS);
    args.extend(["--end-of-options", base]);
    if let Target::Rev(t) = target {
        args.push(t);
    }
    args.push("--");
    let out = repo.run(&args)?;
    // `added TAB deleted TAB path`, or without a path, and the old and the new one after it.
    let mut fields = out.split(|&b| b == 0).filter(|f| !f.is_empty());
    let mut files = HashSet::new();
    while let Some(f) = fields.next() {
        let path = f.splitn(3, |&b| b == b'\t').nth(2).unwrap_or_default();
        let path = if path.is_empty() { fields.nth(1).unwrap_or_default() } else { path };
        files.insert(path.to_owned());
    }
    Ok(files)
}

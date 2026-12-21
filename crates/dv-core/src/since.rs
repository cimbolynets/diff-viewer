//! What changed since the user last commented: what an agent made of the comments, whether it
//! committed, amended or rebased.

use crate::comments::Thread;
use crate::doc::LoadError;
use crate::git::{DiffSpec, GitError, Repo, Target};
use crate::parse::parse;
use crate::repo::{head_ref, resolve};
use std::collections::HashSet;
use std::sync::Arc;

/// What is compared: its rounds are those of the comments on it.
#[derive(Clone, Debug)]
pub struct Query {
    pub branch: String,
    pub target: Target,
    /// The target is as the remote has it: what is newer isn't undone, it isn't pushed yet.
    pub remote: bool,
    /// What the branch is on, as far as it exists.
    pub bases: Vec<String>,
    /// The one of them it is compared with.
    pub base: Option<String>,
    /// The branch as it is on its remote, if it is there.
    pub pushed: Option<String>,
}

/// The changes since the user's comments: from `from`, compared directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Since {
    /// The commit the user commented on last, of those that aren't the target.
    pub from: String,
    /// When (Unix seconds).
    pub time: i64,
    pub files: usize,
    pub additions: u64,
    pub deletions: u64,
    /// The paths left out: only the base changed them, and the branch is on another one now.
    pub out: Arc<HashSet<String>>,
}

impl Since {
    pub fn spec(&self, target: &Target, context: u32) -> DiffSpec {
        DiffSpec { base: self.from.clone(), target: target.clone(), merge_base: false, context }
    }
}

/// The commits that `branch` ended at as the user began to write, and when: the last one first.
fn reviewed<'a>(threads: &'a [Thread], branch: &str) -> Vec<(i64, &'a str)> {
    let messages = threads.iter().flat_map(|t| t.messages.iter().map(move |m| (t.id, m)));
    let own = messages.filter_map(|(thread, m)| m.reviewed.as_ref().filter(|r| m.agent.is_none() && r.branch == branch).map(|r| (r.time, thread, m.id, r.commit.as_str())));
    let mut states: Vec<_> = own.collect();
    states.sort_unstable_by(|a, b| b.cmp(a));
    states.dedup_by(|a, b| a.3 == b.3);
    states.into_iter().map(|(time, _, _, commit)| (time, commit)).collect()
}

/// What changed since the last comments on another state than the one compared now; none if
/// nothing did, or git doesn't have that state any more.
pub fn find(repo: &Repo, threads: &[Thread], q: &Query) -> Result<Option<Since>, LoadError> {
    let mut states = reviewed(threads, &q.branch).into_iter().peekable();
    if states.peek().is_none() {
        return Ok(None);
    }
    let target = match &q.target {
        Target::Rev(t) => t,
        Target::WorkingTree => "HEAD",
    };
    let Some(tip) = resolve(repo, target)? else { return Ok(None) };
    // Another branch can be checked out by now.
    if q.target == Target::WorkingTree && head_ref(repo)?.as_deref().and_then(|r| r.strip_prefix("refs/heads/")) != Some(&q.branch) {
        return Ok(None);
    }
    // On the base itself, what others did comes with what it is pulled from.
    let itself = q.bases.is_empty() && !q.remote;
    let bases = if itself { q.pushed.as_slice() } else { &q.bases };
    let on = base_of(repo, &tip, bases)?;
    for (time, commit) in states {
        if commit == tip {
            continue;
        }
        let Some(from) = resolve(repo, commit)? else { return Ok(None) };
        let newer = match &q.pushed {
            _ if q.remote => committed(repo, &from)? > committed(repo, &tip)?,
            // As it is pushed, and not pulled here yet.
            Some(pushed) => has(repo, pushed, &from)? && has(repo, &from, &tip)?,
            None => false,
        };
        if newer {
            continue;
        }
        // The base has it by now, as was reviewed.
        if let Some(base) = &q.base && has(repo, base, &from)? {
            return Ok(None);
        }
        let was_on = base_of(repo, &from, bases)?;
        let out = match (&was_on, &on) {
            (Some(was_on), Some(on)) if was_on != on && *on != tip && !(itself && pushed_since(repo, was_on, &from, on)?) => {
                only_the_base_changed(repo, (was_on, &from), (on, &q.target, &tip))?
            }
            _ => HashSet::new(),
        };
        let mut since = Since { from, time, files: 0, additions: 0, deletions: 0, out: out.into() };
        let spec = since.spec(&match &q.target {
            Target::Rev(_) => Target::Rev(tip.clone()),
            Target::WorkingTree => Target::WorkingTree,
        }, 0);
        for f in parse(&repo.diff(&spec)?)?.files.iter().filter(|f| !f.is_all_in(&since.out)) {
            since.files += 1;
            since.additions += u64::from(f.additions);
            since.deletions += u64::from(f.deletions);
        }
        if since.files == 0 {
            continue;
        }
        return Ok(Some(since));
    }
    Ok(None)
}

/// Whether `commit` is part of `rev`'s history.
fn has(repo: &Repo, rev: &str, commit: &str) -> Result<bool, GitError> {
    Ok(repo.run_allowing(&["merge-base", "--is-ancestor", "--end-of-options", commit, rev], 1)?.is_some())
}

/// Whether some of the commits from `was_on` to `from` are among those from there to `on`: as they
/// are, amended or rebased. Those keep who wrote them, and when.
fn pushed_since(repo: &Repo, was_on: &str, from: &str, on: &str) -> Result<bool, GitError> {
    let written = |to: &str| -> Result<HashSet<String>, GitError> {
        let out = repo.run(&["log", "--no-show-signature", "--format=%at %ae", "--end-of-options", &format!("{was_on}..{to}")])?;
        Ok(String::from_utf8_lossy(&out).lines().map(str::to_owned).collect())
    };
    Ok(!written(from)?.is_disjoint(&written(on)?))
}

/// When `commit` was made, amended or rebased (Unix seconds).
fn committed(repo: &Repo, commit: &str) -> Result<i64, GitError> {
    let out = repo.run(&["log", "-1", "--no-show-signature", "--format=%ct", "--end-of-options", commit])?;
    Ok(String::from_utf8_lossy(&out).trim().parse().unwrap_or_default())
}

/// Where `commit` left `bases`: the last such place, one of them can be behind.
fn base_of(repo: &Repo, commit: &str, bases: &[String]) -> Result<Option<String>, GitError> {
    if bases.is_empty() {
        return Ok(None);
    }
    let mut args = vec!["merge-base", "--end-of-options", commit];
    args.extend(bases.iter().map(String::as_str));
    Ok(repo.run_allowing(&args, 1)?.map(|o| String::from_utf8_lossy(&o).trim_end().to_owned()))
}

/// The paths that changed between the bases, and that neither state of the branch changed: `was`
/// and `is` are each a base and what is on it.
fn only_the_base_changed(repo: &Repo, was: (&str, &str), is: (&str, &Target, &str)) -> Result<HashSet<String>, GitError> {
    let names = |from: &str, to: Option<&str>| -> Result<HashSet<String>, GitError> {
        let mut args = vec!["diff", "--name-only", "--no-renames", "-z", "--end-of-options", from];
        args.extend(to);
        args.push("--");
        Ok(repo.run(&args)?.split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
    };
    let to = if *is.1 == Target::WorkingTree { None } else { Some(is.2) };
    std::thread::scope(|s| {
        let then = s.spawn(|| names(was.0, Some(was.1)));
        let now = s.spawn(|| names(is.0, to));
        let mut base = names(was.0, Some(is.0))?;
        for branch in [then, now] {
            let branch = branch.join().expect("git thread panicked")?;
            base.retain(|p| !branch.contains(p));
        }
        Ok(base)
    })
}

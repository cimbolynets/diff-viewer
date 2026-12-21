//! What changed since the user last commented: what an agent made of the comments, whether it
//! committed, amended or rebased.

use crate::comments::Thread;
use crate::doc::{DiffDocument, LoadError};
use crate::git::{DiffSpec, GitError, Repo, Target};
use crate::repo::{merge_base, resolve};
use std::collections::HashSet;
use std::sync::Arc;

/// What is compared: its rounds are those of the comments on it.
#[derive(Clone, Debug)]
pub struct Query {
    pub branch: String,
    pub target: Target,
    /// The target is as the remote has it: what isn't pushed yet isn't undone.
    pub remote: bool,
    /// What the branch is on, as far as it exists.
    pub bases: Vec<String>,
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

/// The commits the user reviewed as they wrote on `branch`, and when: the last one first.
fn reviewed(threads: &[Thread], branch: &str) -> Vec<(i64, String)> {
    let mut said: Vec<_> = threads
        .iter()
        .filter(|t| t.branch == branch)
        .flat_map(|t| t.messages.iter().filter(|m| m.agent.is_none()).map(move |m| (m.time, t.id, m.id, m.reviewed.as_ref().unwrap_or(&t.commit))))
        .collect();
    said.sort_unstable_by(|a, b| b.cmp(a));
    said.dedup_by(|a, b| a.3 == b.3);
    said.into_iter().map(|(time, _, _, commit)| (time, commit.clone())).collect()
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
    let on = base_of(repo, &tip, &q.bases)?;
    for (time, commit) in states {
        if commit == tip {
            continue;
        }
        let Some(from) = resolve(repo, &commit)? else { return Ok(None) };
        if q.remote && merge_base(repo, &tip, &from)?.as_ref() == Some(&tip) {
            continue;
        }
        let was_on = base_of(repo, &from, &q.bases)?;
        // The base has it by now, as was reviewed.
        if was_on.as_ref() == Some(&from) {
            return Ok(None);
        }
        let out = match (&was_on, &on) {
            (Some(was_on), Some(on)) if was_on != on && *on != tip => only_the_base_changed(repo, (was_on, &from), (on, &q.target, &tip))?,
            _ => HashSet::new(),
        };
        let mut since = Since { from, time, files: 0, additions: 0, deletions: 0, out: out.into() };
        let spec = since.spec(&match &q.target {
            Target::Rev(_) => Target::Rev(tip.clone()),
            Target::WorkingTree => Target::WorkingTree,
        }, 0);
        let files = &DiffDocument::load_but(repo, &spec, &since.out)?.0.diff.files;
        if files.is_empty() {
            continue;
        }
        since.files = files.len();
        (since.additions, since.deletions) = files.iter().fold((0, 0), |(a, d), f| (a + u64::from(f.additions), d + u64::from(f.deletions)));
        return Ok(Some(since));
    }
    Ok(None)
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

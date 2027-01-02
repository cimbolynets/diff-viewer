//! What changed since the user last commented: what an agent made of the comments, whether it
//! committed, amended or rebased.

use crate::comments::Thread;
use crate::doc::LoadError;
use crate::git::{DiffSpec, GitError, Repo, Target};
use crate::parse::parse;
use crate::repo::{head_ref, resolve};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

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

/// The changes since the user's comments: from `old`, compared directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Since {
    /// The commit the user commented on last, of those that aren't the target.
    pub from: String,
    /// That commit, or where the branch is on another base now, what it would be on that one: what
    /// came from the base isn't among the changes.
    pub old: String,
    /// When (Unix seconds).
    pub time: i64,
    pub files: usize,
    pub additions: u64,
    pub deletions: u64,
}

impl Since {
    pub fn spec(&self, target: &Target, context: u32) -> DiffSpec {
        DiffSpec { base: self.old.clone(), target: target.clone(), wip_of: None, merge_base: false, context }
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
    let ons = bases_of(repo, &tip, bases)?;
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
        let was_on = bases_of(repo, &from, bases)?.into_iter().next();
        // Of several, what it wasn't on yet: it has what it was on already.
        let mut on = ons.first();
        for o in ons.iter().rev().filter(|_| ons.len() > 1) {
            if !has(repo, &from, o)? {
                on = Some(o);
            }
        }
        let on = match (&was_on, on) {
            (Some(was_on), Some(on)) if was_on != on && *on != tip && !(itself && shared(repo, [was_on, &from], [was_on, on])?) => Some([was_on, on]),
            _ => None,
        };
        let to = match &q.target {
            Target::Rev(_) => Target::Rev(tip.clone()),
            Target::WorkingTree => Target::WorkingTree,
        };
        let mut since = Since { old: from.clone(), from, time, files: 0, additions: 0, deletions: 0 };
        let patch = match on {
            None => repo.diff(&since.spec(&to, 0))?,
            Some([was_on, on]) => {
                // Where it was on some of the branch's own commits, which the base has by now, those are
                // of what was reviewed.
                let own = shared(repo, [on, was_on], [on, &tip])?;
                let was_on = (!own).then_some(was_on.as_str());
                since.old = moved(repo, &since.from, was_on, on, false)?;
                match repo.diff(&since.spec(&to, 0)) {
                    Ok(patch) => patch,
                    // Git has cleaned up since: what was made was partly of what the repository had.
                    Err(_) => {
                        since.old = moved(repo, &since.from, was_on, on, true)?;
                        repo.diff(&since.spec(&to, 0))?
                    }
                }
            }
        };
        for f in &parse(&patch)?.files {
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

/// Whether some of the commits between two are among those between two others: as they are, amended
/// or rebased. Those keep who wrote them, and when.
fn shared(repo: &Repo, one: [&str; 2], other: [&str; 2]) -> Result<bool, GitError> {
    let written = |[from, to]: [&str; 2]| -> Result<HashSet<String>, GitError> {
        let out = repo.run(&["log", "--no-show-signature", "--format=%at %ae", "--end-of-options", &format!("{from}..{to}")])?;
        Ok(String::from_utf8_lossy(&out).lines().map(str::to_owned).collect())
    };
    let one = written(one)?;
    Ok(!one.is_empty() && !one.is_disjoint(&written(other)?))
}

/// When `commit` was made, amended or rebased (Unix seconds).
fn committed(repo: &Repo, commit: &str) -> Result<i64, GitError> {
    let out = repo.run(&["log", "-1", "--no-show-signature", "--format=%ct", "--end-of-options", commit])?;
    Ok(String::from_utf8_lossy(&out).trim().parse().unwrap_or_default())
}

/// Where `commit` left `bases`: the last such place, one of them can be behind. Several where they
/// were merged both ways.
fn bases_of(repo: &Repo, commit: &str, bases: &[String]) -> Result<Vec<String>, GitError> {
    if bases.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["merge-base", "--all", "--end-of-options", commit];
    args.extend(bases.iter().map(String::as_str));
    let out = repo.run_allowing(&args, 1)?.unwrap_or_default();
    Ok(String::from_utf8_lossy(&out).lines().map(str::to_owned).collect())
}

/// `commit`, which left its base at `was_on` (none: where git says it left `on`), as it would be on
/// `on`, in a commit of the app's own; made `again` if it was before. Where both changed the same
/// lines, or one has a file the other hasn't, it is as in `commit`.
fn moved(repo: &Repo, commit: &str, was_on: Option<&str>, on: &str, again: bool) -> Result<String, GitError> {
    // What was moved, and what that made: once is enough, as git renews the time of objects each time.
    static MADE: Mutex<BTreeMap<(PathBuf, [String; 3]), String>> = Mutex::new(BTreeMap::new());
    let made = || MADE.lock().unwrap_or_else(PoisonError::into_inner);
    let of = (repo.path().to_owned(), [commit, was_on.unwrap_or_default(), on].map(str::to_owned));
    if let Some(known) = made().get(&of).filter(|_| !again) {
        return Ok(known.clone());
    }
    let git = repo.making()?;
    let one = |out: Vec<u8>| String::from_utf8_lossy(&out).trim_end().to_owned();
    let base = was_on.map(|w| format!("--merge-base={w}"));
    let mut merge = vec!["merge-tree", "--write-tree", "-z", "--no-messages", "-X", "theirs"];
    merge.extend(base.as_deref());
    merge.extend([on, commit]);
    let out = git.run(&merge, None)?;
    let mut records = out.split(|&b| b == 0).filter(|r| !r.is_empty());
    let mut tree = String::from_utf8_lossy(records.next().unwrap_or_default()).into_owned();
    // Of a path in conflict, `<mode> SP <object> SP <stage> TAB <path>` for each side that has it. That
    // of `commit` is the third, put aside as `<path>~<commit>` where the other has something else.
    let aside = format!("~{commit}").into_bytes();
    let none = format!("0 {}", "0".repeat(tree.len())).into_bytes();
    let (mut gone, mut its) = (Vec::new(), Vec::new());
    for (entry, path) in records.filter_map(|r| r.iter().position(|&b| b == b'\t').map(|tab| (&r[..tab], &r[tab + 1..]))) {
        gone.extend([&none, &b"\t"[..], path, b"\0"].concat());
        if let Some(entry) = entry.strip_suffix(b" 3") {
            its.extend([entry, b"\t", path.strip_suffix(&*aside).unwrap_or(path), b"\0"].concat());
        }
    }
    if !gone.is_empty() {
        git.run(&["read-tree", &tree], None)?;
        git.run(&["update-index", "-z", "--replace", "--index-info"], Some(&[gone, its].concat()))?;
        // In a partial clone, files that aren't there are fetched to be checked otherwise.
        tree = one(git.run(&["write-tree", "--missing-ok"], None)?);
    }
    let new = one(git.run(&["commit-tree", &tree, "-p", on, "-m", "dv"], None)?);
    made().insert(of, new.clone());
    Ok(new)
}

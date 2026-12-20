//! `dv comments`, `dv reply` and `dv resolve`: an agent reads the review comments the user
//! left in the app, and answers them.

use crate::args::{AnswerArgs, CommentsArgs};
use crate::commands::{Failure, Out, locate, repo_error, write_json};
use crate::request::{self, git_message};
use crate::{Env, ipc, json};
use dv_core::agents::{Agents, clean_name};
use dv_core::comments::{CommentError, Side, Store, Thread, branch_of};
use dv_core::follow::{self, Code, CodeLine, Located, Place, Versions};
use dv_core::when::when;
use dv_core::{Repo, RepoInfo, repo};
use std::collections::HashSet;
use std::time::Duration;

/// How long a command waits for the open app to take note of a change.
pub(crate) const NOTIFY_TIMEOUT: Duration = Duration::from_secs(1);

impl From<CommentError> for Failure {
    fn from(e: CommentError) -> Failure {
        Failure::Error(match e {
            CommentError::Git(e) => git_message(&e),
            e => e.to_string(),
        })
    }
}

pub(crate) fn list(a: &CommentsArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let info = locate(a.path.as_deref(), env, false)?.info;
    let subject = request::subject(&info, a.branch.as_deref())?;
    let repo = Repo::new(&info.root);
    let store = Store::open(&env.state_dir, &repo)?;
    let branch = branch_of(&info, &subject);
    let tip = if subject.checked_out { "HEAD" } else { subject.revs.branch.as_str() };
    let mut threads = store.threads()?;
    if threads.iter().any(|t| t.branch != branch) {
        // Also what was said about the branch's commits under another name.
        let own = own_commits(&repo, &info, tip);
        threads.retain(|t| t.is_about(&branch, &own));
    }
    let resolved = threads.iter().filter(|t| !t.is_open()).count();
    if !a.all {
        threads.retain(Thread::is_open);
    }
    // Read where the agent works: the files on disk, if the branch is checked out here.
    let at = Versions { old: None, new: (!subject.checked_out).then(|| subject.revs.branch.clone()) };
    let code = threads.iter().map(|t| Code::of(&store, t)).collect::<Result<Vec<_>, _>>()?;
    let found = follow::locate(&repo, &code, &at).map_err(CommentError::Git)?;
    if a.json {
        let comments = threads.iter().zip(&found).map(|(t, l)| comment_json(t, l)).collect();
        return write_json(out, env, &json::Comments { branch, comments });
    }
    let open = threads.iter().filter(|t| t.is_open()).count();
    match (open, a.all) {
        (0, false) => writeln!(out, "No open comments on {branch}")?,
        (_, false) => writeln!(out, "{open} open on {branch}")?,
        (_, true) => writeln!(out, "{open} open, {resolved} resolved on {branch}")?,
    }
    for (t, l) in threads.iter().zip(&found) {
        writeln!(out)?;
        print(t, l, out)?;
    }
    Ok(())
}

/// The commits `tip` has and the base branch doesn't.
fn own_commits(repo: &Repo, info: &RepoInfo, tip: &str) -> HashSet<String> {
    let base = info.base_ref().and_then(|b| repo::merge_base(repo, &b, tip).ok().flatten());
    let Some(base) = base else { return HashSet::new() };
    let out = repo.run(&["rev-list", "--end-of-options", &format!("{base}..{tip}"), "--"]).unwrap_or_default();
    String::from_utf8_lossy(&out).lines().map(str::to_owned).collect()
}

fn print(t: &Thread, l: &Located, out: Out) -> Result<(), Failure> {
    let (start, end) = match l.place {
        Some(Place::Lines { start, end, .. }) => (start, end),
        _ => (t.start, t.end),
    };
    let lines = if start == end { start.to_string() } else { format!("{start}-{end}") };
    let side = if t.side == Side::Old { " (old)" } else { "" };
    let commit = &t.commit[..t.commit.len().min(7)];
    let state = match &t.resolved {
        Some(r) => format!("resolved by {} · {}", r.agent.as_deref().unwrap_or("you"), when(r.time)),
        None => format!("{commit} · {}", when(t.messages[0].time)),
    };
    let change = match change(l) {
        "none" => String::new(),
        c => format!(" · {}", c.replace('-', " ")),
    };
    writeln!(out, "#{}  {}:{lines}{side}  {state}{change}", t.id, l.path)?;
    let code = |lines: &[CodeLine], out: &mut dyn std::io::Write| -> std::io::Result<()> {
        let mut last = None;
        for c in lines {
            if last.is_some_and(|n| c.no > n + 1) {
                writeln!(out, "       …")?;
            }
            last = Some(c.no);
            let line = format!("  {} {:>4}  {}", if c.commented { '>' } else { ' ' }, c.no, c.text);
            writeln!(out, "{}", line.trim_end())?;
        }
        Ok(())
    };
    code(&l.now, out)?;
    if !l.unchanged() {
        writeln!(out, "  as commented on:")?;
        code(&l.written, out)?;
    }
    for m in &t.messages {
        writeln!(out, "  {}: {}", m.agent.as_deref().unwrap_or("You"), m.text.replace('\n', "\n    "))?;
    }
    Ok(())
}

fn change(l: &Located) -> &'static str {
    match l.place {
        Some(Place::Lines { changed: false, .. }) => "none",
        Some(Place::Lines { changed: true, .. }) => "line-changed",
        Some(Place::Removed { .. }) => "line-removed",
        None => "file-removed",
    }
}

fn comment_json(t: &Thread, l: &Located) -> json::Comment {
    let by = |agent: &Option<String>| agent.clone().unwrap_or_else(|| "user".into());
    let lines = |lines: &[CodeLine]| lines.iter().map(|c| json::CommentLine { line: c.no, commented: c.commented, text: c.text.clone() }).collect();
    let (start, end) = match l.place {
        Some(Place::Lines { start, end, .. }) => (Some(start), Some(end)),
        _ => (None, None),
    };
    json::Comment {
        id: t.id,
        resolved: t.resolved.as_ref().map(|r| json::CommentResolved { by: by(&r.agent), time: r.time }),
        path: l.path.clone(),
        side: if t.side == Side::Old { "old" } else { "new" },
        start,
        end,
        change: change(l),
        lines: lines(&l.now),
        written: json::CommentWritten {
            commit: t.commit.clone(),
            path: t.path.clone(),
            start: t.start,
            end: t.end,
            lines: lines(&l.written),
        },
        messages: t.messages.iter().map(|m| json::CommentMessage { author: by(&m.agent), text: m.text.clone(), time: m.time }).collect(),
    }
}

pub(crate) fn reply(a: &AnswerArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let store = store(env)?;
    store.reply(a.id, Some(&author(a, env)?), &a.text)?;
    changed(&store, env);
    Ok(writeln!(out, "Replied to #{}", a.id)?)
}

pub(crate) fn resolve(a: &AnswerArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let store = store(env)?;
    store.resolve(a.id, Some(&author(a, env)?), Some(&a.text))?;
    changed(&store, env);
    Ok(writeln!(out, "Resolved #{}", a.id)?)
}

/// The comments of the repository the command runs in.
fn store(env: &Env) -> Result<Store, Failure> {
    Store::open(&env.state_dir, &Repo::new(&env.cwd)).map_err(|e| match e {
        CommentError::Git(e) => Failure::Error(repo_error(&e, &env.cwd)),
        e => e.into(),
    })
}

/// The name an answer is written under: as it is registered, if it is.
fn author(a: &AnswerArgs, env: &Env) -> Result<String, Failure> {
    let name = clean_name(a.name.as_deref().or(env.agent.as_deref()).unwrap_or("Agent"))?;
    Ok(Agents::open(&env.state_dir).find(&name)?.map_or(name, |a| a.name))
}

/// Tells the open app; one that isn't running reads the comments when it starts.
fn changed(store: &Store, env: &Env) {
    let _ = ipc::send_timeout(&env.socket, &ipc::Request::Comments(store.repository().to_owned()), NOTIFY_TIMEOUT);
}

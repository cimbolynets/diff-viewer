//! `dv comments`, `dv reply` and `dv resolve`: an agent reads the review comments the user
//! left in the app, and answers them. `dv comment`: it leaves some of its own.

use crate::args::{AnswerArgs, CommentArgs, CommentsArgs};
use crate::commands::{Failure, Out, check_refs, locate, repo_error, repo_path, write_json};
use crate::request::{self, git_message};
use crate::ink::Ink;
use crate::{Env, ipc, json};
use dv_core::agents::{Agents, clean_name};
use dv_core::comments::{CommentError, NewThread, Side, Store, Thread, branch_compared, branch_of};
use dv_core::follow::{self, Code, CodeLine, Located, Place, Versions};
use dv_core::git::{GitError, is_binary};
use dv_core::when::when;
use dv_core::{Repo, RepoInfo, Target, repo};
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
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
    // What another agent thinks isn't what the user asked for, until they answer it.
    let agents = threads.iter().filter(|t| t.is_open() && !t.is_the_users()).count();
    let counted = |t: &Thread| a.agents || t.is_the_users();
    let open = threads.iter().filter(|t| counted(t) && t.is_open()).count();
    let resolved = threads.iter().filter(|t| counted(t) && !t.is_open()).count();
    if !a.ids.is_empty() {
        if let Some(id) = a.ids.iter().find(|&&id| threads.iter().all(|t| t.id != id)) {
            let elsewhere = store.threads()?.into_iter().find(|t| t.id == *id);
            return Err(Failure::Error(match elsewhere {
                Some(t) => format!("#{id} isn't on {branch}: it is on {}", t.branch),
                None => format!("no comment #{id}"),
            }));
        }
        threads.retain(|t| a.ids.contains(&t.id));
    } else {
        threads.retain(|t| counted(t) && (a.all || t.is_open()));
    }
    // Read where the agent works: the files on disk, if the branch is checked out here.
    let at = Versions { old: None, new: (!subject.checked_out).then(|| subject.revs.branch.clone()) };
    let code = threads.iter().map(|t| Code::of(&store, t)).collect::<Result<Vec<_>, _>>()?;
    let found = follow::locate(&repo, &code, &at).map_err(CommentError::Git)?;
    if a.json {
        let comments = threads.iter().zip(&found).map(|(t, l)| comment_json(t, l)).collect();
        return write_json(out, env, &json::Comments { branch, open, resolved, agents, comments });
    }
    let ink = env.ink;
    let found = threads.iter().zip(&found);
    if !a.ids.is_empty() {
        for (i, (t, l)) in found.enumerate() {
            if i > 0 {
                writeln!(out)?;
            }
            print(t, l, ink, out)?;
        }
        return Ok(());
    }
    let counts = match (open, resolved) {
        (0, 0) => "No comments".to_owned(),
        (_, 0) => format!("{open} open"),
        _ => format!("{open} open, {resolved} resolved"),
    };
    let theirs = if agents > 0 && !a.agents { ink.dim(format!(" · {agents} by agents (--agents)")) } else { String::new() };
    writeln!(out, "{} on {branch}{theirs}", ink.bold(counts))?;
    for (t, l) in found.clone().filter(|(t, _)| t.is_open()) {
        writeln!(out)?;
        print(t, l, ink, out)?;
    }
    // Resolved ones are mostly done with: enough to tell which is which.
    for (i, (t, l)) in found.filter(|(t, _)| !t.is_open()).enumerate() {
        if i == 0 {
            writeln!(out, "\n{}", ink.dim("Resolved (dv comments N: one in full)"))?;
        }
        let text = t.messages[0].text.split_whitespace().collect::<Vec<_>>().join(" ");
        let cut = text.char_indices().nth(BRIEF).map(|(at, _)| format!("{}…", text[..at].trim_end()));
        writeln!(out, "{}  {}{}  {}", ink.bold(format!("#{}", t.id)), ink.cyan(&l.path), ink.dim(format!(":{}", lines(t, l))), cut.unwrap_or(text))?;
    }
    Ok(())
}

/// How much of a resolved comment is listed.
const BRIEF: usize = 80;

/// Where `t` is now: `4`, `3-5`, or on the old side.
fn lines(t: &Thread, l: &Located) -> String {
    let (start, end) = match l.place {
        Some(Place::Lines { start, end, .. }) => (start, end),
        _ => (t.start, t.end),
    };
    numbers(start, end) + if t.side == Side::Old { " (old)" } else { "" }
}

/// `4`, or `3-5`.
fn numbers(start: u32, end: u32) -> String {
    if start == end { start.to_string() } else { format!("{start}-{end}") }
}

/// The commits `tip` has and the base branch doesn't.
fn own_commits(repo: &Repo, info: &RepoInfo, tip: &str) -> HashSet<String> {
    let base = info.base_ref().and_then(|b| repo::merge_base(repo, &b, tip).ok().flatten());
    let Some(base) = base else { return HashSet::new() };
    let out = repo.run(&["rev-list", "--end-of-options", &format!("{base}..{tip}"), "--"]).unwrap_or_default();
    String::from_utf8_lossy(&out).lines().map(str::to_owned).collect()
}

fn print(t: &Thread, l: &Located, ink: Ink, out: Out) -> Result<(), Failure> {
    let commit = dv_core::commits::short(&t.commit);
    let state = match &t.resolved {
        Some(r) => format!("resolved by {} · {}", r.agent.as_deref().unwrap_or("you"), when(r.time)),
        None => format!("{commit} · {}", when(t.messages[0].time)),
    };
    let change = match change(l) {
        "none" => String::new(),
        c => format!(" · {}", c.replace('-', " ")),
    };
    let place = ink.dim(format!(":{}", lines(t, l)));
    writeln!(out, "{}  {}{place}  {}{}", ink.bold(format!("#{}", t.id)), ink.cyan(&l.path), ink.dim(state), ink.yellow(change))?;
    let code = |lines: &[CodeLine], out: &mut dyn std::io::Write| -> std::io::Result<()> {
        let mut last = None;
        for c in lines {
            if last.is_some_and(|n| c.no > n + 1) {
                writeln!(out, "{}", ink.dim("       …"))?;
            }
            last = Some(c.no);
            let no = format!("  {} {:>4}", if c.commented { '>' } else { ' ' }, c.no);
            let text = c.text.trim_end();
            let gap = if text.is_empty() { "" } else { "  " };
            writeln!(out, "{}{gap}{text}", if c.commented { ink.yellow(no) } else { ink.dim(no) })?;
        }
        Ok(())
    };
    code(&l.now, out)?;
    if !l.unchanged() {
        writeln!(out, "  {}", ink.dim("as commented on:"))?;
        code(&l.written, out)?;
    }
    for m in &t.messages {
        writeln!(out, "  {} {}", ink.other(format!("{}:", m.agent.as_deref().unwrap_or("You"))), m.text.replace('\n', "\n    "))?;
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

/// Begins a comment on lines as they are on disk, or in the branch if that isn't checked out here; or
/// on those of the old side.
pub(crate) fn comment(a: &CommentArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let info = locate(None, env, false)?.info;
    let subject = request::subject(&info, a.compare.branch.as_deref())?;
    let repo = Repo::new(&info.root);
    let git = |e| Failure::from(CommentError::Git(e));
    let mut tip = if subject.checked_out { "HEAD".to_owned() } else { subject.revs.branch.clone() };
    // Which version is read: how an error tells it, and the answer.
    let mut branch = branch_of(&info, &subject);
    let (rev, there, version) = if a.old {
        let compared = a.compare.compare(&subject).resolve(&subject)?;
        check_refs(&info, &compared)?;
        branch = branch_compared(&info, &subject, compared.comparison.is_none().then_some(&compared.spec), None);
        let spec = compared.spec;
        if let Target::Rev(target) = &spec.target {
            tip = target.clone();
        }
        let commit = |rev: &str| repo::resolve(&repo, rev).map_err(git)?.ok_or_else(|| Failure::Error(format!("unknown revision: {rev}")));
        let base = commit(&spec.base)?;
        let left = if spec.merge_base { repo::merge_base(&repo, &commit(&tip)?, &base).map_err(git)?.ok_or_else(|| format!("{tip} has no commit in common with {}", spec.base))? } else { base.clone() };
        // The base went on since: its lines are other ones by now.
        let (there, version) = if left == base {
            let there = format!("in {}", spec.base);
            (there.clone(), there)
        } else {
            let (there, sha) = (format!("where {} left {}", subject.branch, spec.base), dv_core::commits::short(&left));
            (format!("{there} ({sha})"), format!("{there}, {sha}"))
        };
        (Some(left), there, format!(" (old, {version})"))
    } else {
        ((!subject.checked_out).then(|| tip.clone()), format!("on {}", subject.branch), String::new())
    };
    let read = |path: &str| repo.read_file(rev.as_deref(), path).map_err(git);
    let (mut path, content) = file_meant(&a.file, &info.root, &env.cwd, read)?.ok_or_else(|| format!("no file {} {there}", a.file))?;
    if rev.is_none() {
        path = as_git_spells(&repo, &info.root, path).map_err(git)?;
    }
    if is_binary(&content) {
        return Err(format!("{path} is binary").into());
    }
    let (start, end) = a.lines;
    let count = String::from_utf8_lossy(&content).lines().count();
    if end as usize > count {
        return Err(format!("{path} has {count} line{} {there}", if count == 1 { "" } else { "s" }).into());
    }
    let commit = repo::resolve(&repo, &tip).map_err(git)?;
    // Of a file on disk: whether the last commit has it like that. What differs is told, as git counts a
    // file saved again without a change too.
    let differs = || {
        let changed = repo.run(&["--literal-pathspecs", "diff", "--numstat", "--no-ext-diff", "--end-of-options", "HEAD", "--", &path])?;
        Ok(!changed.is_empty() || repo.read_file(Some("HEAD"), &path)?.is_none())
    };
    let uncommitted = rev.is_none() && (commit.is_none() || differs().map_err(git)?);
    let store = Store::open(&env.state_dir, &repo)?;
    let new = NewThread {
        branch: &branch,
        commit: &commit.unwrap_or_default(),
        uncommitted,
        path: &path,
        side: if a.old { Side::Old } else { Side::New },
        start,
        end,
        text: &a.text,
        content: &content,
    };
    let t = store.add_by(&new, &author(a.name.as_deref(), env)?)?;
    changed(&store, env);
    Ok(writeln!(out, "Commented on {path}:{}{version} as #{}", numbers(start, end), t.id)?)
}

/// The file that `arg` is, with its content, as `read` has them: by its path in the repository at `root`,
/// or in the folder `cwd`, if only one of them is there. `./` and `../` are the folder's.
fn file_meant(arg: &str, root: &Path, cwd: &Path, read: impl Fn(&str) -> Result<Option<Vec<u8>>, Failure>) -> Result<Option<(String, Vec<u8>)>, Failure> {
    let found = |path: String| Ok::<_, Failure>(read(&path)?.map(|content| (path, content)));
    let folder = cwd.canonicalize().ok().and_then(|c| Some(c.strip_prefix(root).ok()?.to_owned())).unwrap_or_default();
    let explicit = arg.starts_with("./") || arg.split('/').any(|p| p == "..");
    let up = "../".repeat(folder.components().count());
    if Path::new(arg).is_absolute() || folder.as_os_str().is_empty() && !explicit {
        return found(repo_path(arg, root)?);
    }
    let mut here = folder;
    for part in arg.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part != ".." {
            here.push(part);
        } else if !here.pop() {
            return Err(Failure::Error(format!("not in the repository: {arg}")));
        }
    }
    let here = repo_path(&here.to_string_lossy(), root)?;
    if explicit {
        return found(here);
    }
    match (found(repo_path(arg, root)?)?, found(here)?) {
        (Some(_), Some(_)) => Err(Failure::Error(format!("{arg} is here and at the top of the repository: write ./{arg} or {up}{arg}"))),
        (top, here) => Ok(top.or(here)),
    }
}

/// `path` in the capitals that git has it in, where the disk takes others for the same.
fn as_git_spells(repo: &Repo, root: &Path, path: String) -> Result<String, GitError> {
    let out = repo.run(&["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", &format!(":(top,icase,literal){path}")])?;
    let out = String::from_utf8_lossy(&out);
    let same = |p: &str| {
        let of = |p: &str| std::fs::symlink_metadata(root.join(p)).ok().map(|m| (m.dev(), m.ino()));
        of(p).is_some_and(|f| Some(f) == of(&path))
    };
    let known: Vec<&str> = out.split('\0').filter(|p| !p.is_empty()).collect();
    Ok(match known.iter().find(|&&p| p != path && same(p)) {
        Some(p) if !known.contains(&path.as_str()) => (*p).to_owned(),
        _ => path,
    })
}

pub(crate) fn reply(a: &AnswerArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let store = store(env)?;
    store.reply(a.id, Some(&author(a.name.as_deref(), env)?), &a.text)?;
    changed(&store, env);
    Ok(writeln!(out, "Replied to #{}", a.id)?)
}

pub(crate) fn resolve(a: &AnswerArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let store = store(env)?;
    store.resolve(a.id, Some(&author(a.name.as_deref(), env)?), Some(&a.text))?;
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

/// The name an agent writes under, `given` or its own: as it is registered, if it is.
fn author(given: Option<&str>, env: &Env) -> Result<String, Failure> {
    let name = clean_name(given.or(env.agent.as_deref()).unwrap_or("Agent"))?;
    Ok(Agents::open(&env.state_dir).find(&name)?.map_or(name, |a| a.name))
}

/// Tells the open app; one that isn't running reads the comments when it starts.
fn changed(store: &Store, env: &Env) {
    let _ = ipc::send_timeout(&env.socket, &ipc::Request::Comments(store.repository().to_owned()), NOTIFY_TIMEOUT);
}

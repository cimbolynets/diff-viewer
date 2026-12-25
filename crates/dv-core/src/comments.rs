//! Review comments, kept in the app's own folder: never in the repository.
//!
//! A folder per repository (worktrees share it), with a JSON file per comment and a copy of
//! each commented file as it was when commented on, so a comment can be followed to where its
//! lines went ([`crate::follow`]) even when git no longer has that version. The app and the
//! `dv` command line write at the same time: every change is made under the folder's lock, to
//! what the file holds at that moment, and files are replaced whole.

use crate::compare::Subject;
use crate::files::{FileError, io_at, lock, read_json, sha, write_atomic, write_json, write_unsynced};
use crate::git::{DiffSpec, GitError, Repo, Target};
use crate::repo::{Head, RepoInfo, RepositoryId, directory_identity};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::{fs, io};
use std::time::{SystemTime, UNIX_EPOCH};

/// The side of the diff a comment is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Old,
    New,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Unique in its thread, also among deleted ones.
    pub id: u32,
    /// The agent that wrote it; none: the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub text: String,
    /// Unix seconds.
    pub time: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<i64>,
    /// What the user was reviewing: none if it didn't end where a branch does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<Reviewed>,
}

/// What the user was reviewing as they began a message. Its comment can be on a single commit of
/// that, on what it was earlier, or another branch's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewed {
    /// As it is called now ([`Store::threads`]).
    pub branch: String,
    /// Its last commit then.
    pub commit: String,
    /// Unix seconds.
    pub time: i64,
}

/// Who resolved a comment, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolved {
    /// None: the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Unix seconds.
    pub time: i64,
}

/// A comment on some lines, with its replies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// Its number, unique in the repository.
    pub id: u32,
    /// The branch reviewed: as it is called now ([`Store::threads`]).
    pub branch: String,
    /// The commit reviewed (for uncommitted code the last one before it).
    pub commit: String,
    /// The code wasn't in `commit` yet: other branches with that commit don't have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncommitted: bool,
    /// Path of the file on `side`, then.
    pub path: String,
    pub side: Side,
    /// First and last line (1-based) in the saved copy of the file.
    pub start: u32,
    pub end: u32,
    /// Names the saved copy ([`Store::saved`]).
    pub saved: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<Resolved>,
    /// The last message number given out.
    pub last_message: u32,
    /// Never empty: the comment, then its replies.
    pub messages: Vec<Message>,
}

impl Thread {
    pub fn is_open(&self) -> bool {
        self.resolved.is_none()
    }

    /// The agent that began it; none: the user.
    pub fn begun_by(&self) -> Option<&str> {
        self.messages.first()?.agent.as_deref()
    }

    /// Whether the user wrote in it: the comment, or an answer to an agent's. One they didn't is what
    /// an agent thinks, nothing they asked for.
    pub fn is_the_users(&self) -> bool {
        self.messages.iter().any(|m| m.agent.is_none())
    }

    /// Whether it is about `branch`, whose own commits are `own`: also if it was made on one
    /// of those under another name.
    pub fn is_about(&self, branch: &str, own: &HashSet<String>) -> bool {
        self.branch == branch || !self.uncommitted && own.contains(&self.commit)
    }
}

/// What a new comment is on.
#[derive(Clone, Debug)]
pub struct NewThread<'a> {
    pub branch: &'a str,
    pub commit: &'a str,
    /// Whether the code isn't in `commit`.
    pub uncommitted: bool,
    pub path: &'a str,
    pub side: Side,
    pub start: u32,
    pub end: u32,
    pub text: &'a str,
    /// The whole file on `side`.
    pub content: &'a [u8],
}

/// The branch comments on `subject` belong to. Without one, its worktree: several can be
/// detached at once.
pub fn branch_of(info: &RepoInfo, subject: &Subject) -> String {
    named((!subject.detached).then_some(subject.branch.as_str()), info.linked.as_deref())
}

/// The branch `branch` (`None`: detached) of worktree `linked` (`None`: the main one) is to
/// comments.
fn named(branch: Option<&str>, linked: Option<&str>) -> String {
    match (branch, linked) {
        (Some(b), _) => b.to_owned(),
        (None, Some(worktree)) => format!("HEAD ({worktree})"),
        (None, None) => "HEAD".to_owned(),
    }
}

/// [`branch_of`] what `head` is on, in worktree `linked`.
pub fn branch_on(head: &Head, linked: Option<&str>) -> String {
    match head {
        Head::Branch(b) | Head::Unborn(b) => named(Some(b), linked),
        Head::Detached(_) => named(None, linked),
    }
}

/// The branch that comments on what `subject` is compared with belong to, `explicit` being the refs compared
/// if they were named: the target, where that is a branch. Else `of`, the branch these were gone to from,
/// or [`branch_of`] the subject.
pub fn branch_compared(info: &RepoInfo, subject: &Subject, explicit: Option<&DiffSpec>, of: Option<&str>) -> String {
    match explicit.map(|e| &e.target) {
        Some(Target::Rev(t)) if let Some((name, _)) = named_branch(info, t) => name.to_owned(),
        _ => of.map_or_else(|| branch_of(info, subject), str::to_owned),
    }
}

/// The branch `rev` names, and whether as a remote has it: `origin/x` is `x`, as it is called
/// where it is worked on.
pub fn named_branch<'a>(info: &'a RepoInfo, rev: &'a str) -> Option<(&'a str, bool)> {
    let full = rev.strip_prefix("refs/heads/").or_else(|| rev.strip_prefix("heads/"));
    if let Some(b) = info.branches.iter().find(|b| b.rev == rev).or_else(|| info.branches.iter().find(|b| full == Some(&b.name))) {
        return Some((&b.name, false));
    }
    let rev = rev.strip_prefix("refs/remotes/").or_else(|| rev.strip_prefix("remotes/")).unwrap_or(rev);
    info.remotes.iter().find_map(|r| rev.strip_prefix(r.as_str())?.strip_prefix('/')).map(|b| (b, true))
}

#[derive(Debug, thiserror::Error)]
pub enum CommentError {
    #[error("no comment #{0}")]
    Missing(u32),
    #[error("#{0} is already resolved")]
    AlreadyResolved(u32),
    #[error("no text given")]
    Empty,
    /// Another window changed the message; its text now.
    #[error("the message was changed meanwhile, to: {0}")]
    Changed(String),
    /// The file a new comment is on.
    #[error("{0} can't be read")]
    Unreadable(String),
    #[error("another repository is in its place now")]
    Replaced,
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    Git(#[from] GitError),
}

type Result<T> = std::result::Result<T, CommentError>;

/// Which repository a folder belongs to, and the next comment's number.
#[derive(Debug, Serialize, Deserialize)]
struct RepoFile {
    /// The repository's common git directory.
    repository: PathBuf,
    /// That directory itself, wherever it is moved to on its disk ([`identity`]).
    identity: Option<String>,
    /// Its first commit: finds the folder again when the repository was copied to another
    /// disk, and tells another repository in the same place.
    root: Option<String>,
    next: u32,
}

const REPO_FILE: &str = "repo.json";
const SAVED_DIR: &str = "files";
const VIEWED_DIR: &str = "viewed";

/// The comments of one repository.
#[derive(Debug)]
pub struct Store {
    /// Holds a folder per repository.
    all: PathBuf,
    repo: Repo,
    common_dir: PathBuf,
    id: RepositoryId,
    dir: OnceLock<PathBuf>,
    /// The saved files read, by name: one copy of each while a comment holds it.
    texts: Mutex<HashMap<String, Weak<str>>>,
}

impl Store {
    /// The comments of `repo`, under the app's folder `state_dir`. Creates nothing.
    pub fn open(state_dir: &Path, repo: &Repo) -> Result<Store> {
        let common = repo.git_path(&["--git-common-dir"])?;
        let common_dir = common.canonicalize().unwrap_or(common);
        let id = RepositoryId::of(&common_dir);
        Ok(Store { all: state_dir.join("comments"), repo: repo.clone(), common_dir, id, dir: OnceLock::new(), texts: Mutex::default() })
    }

    /// [`Store::open`], for `id` alone: not if another repository is in its place by now.
    pub fn open_of(state_dir: &Path, repo: &Repo, id: &RepositoryId) -> Result<Store> {
        Store::open(state_dir, repo).and_then(|s| if s.id == *id { Ok(s) } else { Err(CommentError::Replaced) })
    }

    /// The repository these are of, as [`Store::open`] finds it: the same for all its worktrees.
    pub fn repository(&self) -> &Path {
        &self.common_dir
    }

    /// Which one that is.
    pub fn id(&self) -> &RepositoryId {
        &self.id
    }

    /// The repository's folder, if it has one.
    fn dir(&self) -> Result<Option<&Path>> {
        if let Some(d) = self.dir.get() {
            return Ok(Some(d));
        }
        Ok(self.find()?.map(|d| self.dir.get_or_init(|| d).as_path()))
    }

    fn find(&self) -> Result<Option<PathBuf>> {
        let entries = match fs::read_dir(&self.all) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_at(&self.all)(e).into()),
        };
        let mut folders: Vec<(PathBuf, RepoFile)> = Vec::new();
        let mut damaged = None;
        for e in entries {
            let dir = e.map_err(io_at(&self.all))?.path();
            match read_json(&dir.join(REPO_FILE)) {
                Ok(file) => folders.push((dir, file)),
                Err(e) if matches!(e.source.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {}
                Err(e) if is_folder_of(&dir, &self.name()) => damaged = Some(e),
                Err(_) => {}
            }
        }
        let mine = directory_identity(&self.common_dir);
        if let Some((dir, f)) = folders.iter().find(|(_, f)| f.identity.is_some() && f.identity == mine) {
            if f.repository != self.common_dir {
                self.claim(dir, mine)?;
            }
            return Ok(Some(dir.clone()));
        }
        let here = |f: &RepoFile| f.root.as_ref().is_none_or(|r| self.has_commit(r));
        // One that was here, or whose place is empty now, with our first commit; not if it is
        // somewhere else on the disk: then this is a clone of it.
        let found = folders.iter().find(|(_, f)| f.repository == self.common_dir && !self.elsewhere(f) && here(f)).or_else(|| {
            let gone = folders.iter().filter(|(_, f)| f.root.is_some() && !f.repository.exists() && !self.elsewhere(f) && here(f));
            gone.max_by_key(|(dir, _)| dir.join(REPO_FILE).metadata().and_then(|m| m.modified()).ok())
        });
        let Some((dir, _)) = found else {
            // It may be this repository's: better no comments than a second set of them.
            return damaged.map_or(Ok(None), |e| Err(e.into()));
        };
        self.claim(dir, mine)?;
        Ok(Some(dir.clone()))
    }

    /// Notes that folder `dir` is this repository's, as it is now.
    fn claim(&self, dir: &Path, identity: Option<String>) -> Result<()> {
        let _lock = lock(dir)?;
        let path = dir.join(REPO_FILE);
        let mut file: RepoFile = read_json(&path)?;
        (file.repository, file.identity) = (self.common_dir.clone(), identity);
        Ok(write_json(&path, &file)?)
    }

    /// Whether the repository of `f` is still on this disk, whatever its path is by now.
    fn elsewhere(&self, f: &RepoFile) -> bool {
        let Some(number) = f.identity.as_deref().and_then(|i| i.split('-').next()) else { return false };
        let Ok(disk) = fs::metadata(&self.common_dir).map(|m| m.dev()) else { return false };
        directory_identity(Path::new(&format!("/.vol/{disk}/{number}"))) == f.identity
    }

    /// The repository's name, for its folder.
    fn name(&self) -> String {
        let name = match self.common_dir.file_name().map(|n| n.to_string_lossy()) {
            Some(n) if n == ".git" => self.common_dir.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()),
            n => n.map(|n| n.trim_end_matches(".git").to_owned()),
        };
        name.filter(|n| !n.is_empty()).unwrap_or_else(|| "repository".into())
    }

    fn has_commit(&self, sha: &str) -> bool {
        self.repo.run(&["cat-file", "-e", &format!("{sha}^{{commit}}")]).is_ok()
    }

    /// The repository's folder, made on its first comment.
    fn dir_or_new(&self) -> Result<&Path> {
        if let Some(d) = self.dir()? {
            return Ok(d);
        }
        fs::create_dir_all(&self.all).map_err(io_at(&self.all))?;
        let _lock = lock(&self.all)?;
        // Another process may have made it meanwhile.
        if let Some(d) = self.dir()? {
            return Ok(d);
        }
        let root = self.repo.run(&["rev-list", "--max-parents=0", "HEAD"]).ok().and_then(|out| {
            let out = String::from_utf8_lossy(&out).into_owned();
            out.lines().last().map(str::to_owned)
        });
        let id = sha(format!("{}\0{}", self.common_dir.display(), root.as_deref().unwrap_or("")).as_bytes());
        let dir = self.new_folder(&format!("{}-{}", self.name(), &id[..8]))?;
        fs::create_dir_all(dir.join(SAVED_DIR)).map_err(io_at(&dir))?;
        let file = RepoFile { repository: self.common_dir.clone(), identity: directory_identity(&self.common_dir), root, next: 1 };
        write_json(&dir.join(REPO_FILE), &file)?;
        Ok(self.dir.get_or_init(|| dir))
    }

    /// Makes a folder called `name`, or `name-2` and on: one that is there belongs to a
    /// repository that was here before.
    fn new_folder(&self, name: &str) -> Result<PathBuf> {
        let mut n = 1;
        loop {
            let dir = self.all.join(if n == 1 { name.to_owned() } else { format!("{name}-{n}") });
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(dir),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(io_at(&dir)(e).into()),
            }
        }
    }

    /// Every comment, by number, each with its branch as that is called now.
    pub fn threads(&self) -> Result<Vec<Thread>> {
        // Texts no comment holds any more go, once a reading rather than at each text read.
        self.texts.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, w| w.strong_count() > 0);
        let mut threads = self.dir()?.map_or(Ok(Vec::new()), read_threads)?;
        let begun = |t: &Thread| t.messages[0].reviewed.as_ref().map_or(i64::MAX, |r| r.time).min(t.messages[0].time);
        let first = threads.iter().map(begun).min();
        let renames = first.map_or(Vec::new(), |first| renames(&self.common_dir, first));
        let rename = |branch: &mut String, mut since: i64| {
            for r in &renames {
                if r.from == *branch && r.time >= since {
                    (*branch, since) = (r.to.clone(), r.time);
                }
            }
        };
        for t in &mut threads {
            rename(&mut t.branch, t.messages[0].time);
            for r in t.messages.iter_mut().filter_map(|m| m.reviewed.as_mut()) {
                rename(&mut r.branch, r.time);
            }
        }
        Ok(threads)
    }

    /// What the app keeps of the review in the repository's folder, `name` being one of the
    /// files of [`crate::marks`]: the default while there is none.
    pub fn read_own<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        let Some(dir) = self.dir()? else { return Ok(T::default()) };
        match read_json(&dir.join(name)) {
            Err(e) if e.source.kind() == io::ErrorKind::NotFound => Ok(T::default()),
            read => Ok(read?),
        }
    }

    /// Writes record `name` whole, making the repository's folder if it has none.
    pub fn write_own<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        let dir = self.dir_or_new()?;
        Ok(write_json(&dir.join(name), value)?)
    }

    /// The file `t` is on, as it was when commented on.
    pub fn saved(&self, t: &Thread) -> Result<String> {
        let dir = self.dir()?.ok_or(CommentError::Missing(t.id))?;
        let path = dir.join(SAVED_DIR).join(&t.saved);
        let bytes = fs::read(&path).map_err(io_at(&path))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// How many texts [`Store::saved_text`] keeps track of (for tests).
    #[doc(hidden)]
    pub fn texts_held(&self) -> usize {
        self.texts.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// [`Store::saved`], shared: the comments on one copy of a file hold one text.
    pub fn saved_text(&self, t: &Thread) -> Result<Arc<str>> {
        let shared = |texts: &HashMap<String, Weak<str>>| texts.get(&t.saved).and_then(Weak::upgrade);
        if let Some(text) = shared(&self.texts.lock().unwrap_or_else(|e| e.into_inner())) {
            return Ok(text);
        }
        let text: Arc<str> = self.saved(t)?.into();
        let mut texts = self.texts.lock().unwrap_or_else(|e| e.into_inner());
        // Read meanwhile for another comment: that copy is the one shared.
        if let Some(text) = shared(&texts) {
            return Ok(text);
        }
        texts.insert(t.saved.clone(), Arc::downgrade(&text));
        Ok(text)
    }

    /// Keeps a copy of a file marked viewed, and gives its name.
    pub fn keep_viewed(&self, text: &str) -> Result<String> {
        let (dir, name) = (self.dir_or_new()?.join(VIEWED_DIR), sha(text.as_bytes()));
        let path = dir.join(&name);
        if self.viewed(&name).is_none() {
            fs::create_dir_all(&dir).map_err(io_at(&dir))?;
            // Of many files at once: not waited for on the disk. One cut short isn't what its name says.
            write_unsynced(&path, text.as_bytes())?;
        }
        Ok(name)
    }

    /// The copy `name` of a file marked viewed, if it is there whole.
    pub fn viewed(&self, name: &str) -> Option<String> {
        let bytes = fs::read(self.dir().ok()??.join(VIEWED_DIR).join(name)).ok()?;
        String::from_utf8(bytes).ok().filter(|t| sha(t.as_bytes()) == name)
    }

    /// Removes the copies of files marked viewed but for those named.
    pub fn keep_only_viewed(&self, names: &HashSet<&str>) {
        let Ok(Some(dir)) = self.dir() else { return };
        for e in fs::read_dir(dir.join(VIEWED_DIR)).into_iter().flatten().flatten() {
            if !e.file_name().to_str().is_some_and(|n| names.contains(n)) {
                fs::remove_file(e.path()).ok();
            }
        }
    }

    /// Adds the user's comment.
    pub fn add(&self, new: &NewThread<'_>) -> Result<Thread> {
        self.add_on(new, None)
    }

    /// [`Store::add`], begun while reviewing `reviewed`.
    pub fn add_on(&self, new: &NewThread<'_>, reviewed: Option<Reviewed>) -> Result<Thread> {
        self.begin(new, None, reviewed)
    }

    /// Adds a comment that `agent` begins.
    pub fn add_by(&self, new: &NewThread<'_>, agent: &str) -> Result<Thread> {
        self.begin(new, Some(agent), None)
    }

    fn begin(&self, new: &NewThread<'_>, agent: Option<&str>, reviewed: Option<Reviewed>) -> Result<Thread> {
        let text = clean(new.text)?;
        let dir = self.dir_or_new()?;
        let _lock = lock(dir)?;
        let repo_path = dir.join(REPO_FILE);
        let mut repo: RepoFile = read_json(&repo_path)?;
        // One put back from a backup can be behind.
        while thread_path(dir, repo.next).exists() {
            repo.next += 1;
        }
        let saved = sha(new.content);
        let copy = dir.join(SAVED_DIR).join(&saved);
        if !copy.exists() {
            fs::create_dir_all(dir.join(SAVED_DIR)).map_err(io_at(dir))?;
            write_atomic(&copy, new.content)?;
        }
        let thread = Thread {
            id: repo.next,
            branch: new.branch.to_owned(),
            commit: new.commit.to_owned(),
            uncommitted: new.uncommitted,
            path: new.path.to_owned(),
            side: new.side,
            start: new.start,
            end: new.end,
            saved,
            resolved: None,
            last_message: 1,
            messages: vec![Message { id: 1, agent: agent.map(str::to_owned), text, time: now(), edited: None, reviewed }],
        };
        // The number first: a crash in between skips one, and never gives one out twice.
        repo.next += 1;
        write_json(&repo_path, &repo)?;
        write_json(&thread_path(dir, thread.id), &thread)?;
        Ok(thread)
    }

    /// Answers comment `id`, as the user (`agent` none) or an agent. The user's reply to a
    /// resolved comment opens it again.
    pub fn reply(&self, id: u32, agent: Option<&str>, text: &str) -> Result<Thread> {
        self.reply_on(id, agent, text, None)
    }

    /// [`Store::reply`], begun while reviewing `reviewed`.
    pub fn reply_on(&self, id: u32, agent: Option<&str>, text: &str, reviewed: Option<Reviewed>) -> Result<Thread> {
        let text = clean(text)?;
        self.change(id, |t| {
            push(t, agent, text);
            if let Some(m) = t.messages.last_mut() {
                m.reviewed = reviewed;
            }
            if agent.is_none() {
                t.resolved = None;
            }
            Ok(())
        })
    }

    /// Resolves comment `id`, with a last message if `text` is given.
    pub fn resolve(&self, id: u32, agent: Option<&str>, text: Option<&str>) -> Result<Thread> {
        let text = text.map(clean).transpose()?;
        self.change(id, |t| {
            if t.resolved.is_some() {
                return Err(CommentError::AlreadyResolved(id));
            }
            if let Some(text) = text {
                push(t, agent, text);
            }
            t.resolved = Some(Resolved { agent: agent.map(str::to_owned), time: now() });
            Ok(())
        })
    }

    /// Opens a resolved comment again.
    pub fn reopen(&self, id: u32) -> Result<Thread> {
        self.change(id, |t| {
            t.resolved = None;
            Ok(())
        })
    }

    /// Changes the text of the user's message `message`, which said `was` when the change
    /// was begun: one changed by another window meanwhile is left as it is.
    pub fn edit(&self, id: u32, message: u32, was: &str, text: &str) -> Result<Thread> {
        let text = clean(text)?;
        self.change(id, |t| {
            let m = t.messages.iter_mut().find(|m| m.id == message && m.agent.is_none()).ok_or(CommentError::Missing(id))?;
            if m.text != text {
                if m.text != was {
                    return Err(CommentError::Changed(m.text.clone()));
                }
                m.text = text;
                m.edited = Some(now());
            }
            Ok(())
        })
    }

    /// Deletes message `message`, the user's, or the one an agent began the comment with. The first
    /// one takes the whole comment with it (then there is none left to return).
    pub fn delete(&self, id: u32, message: u32) -> Result<Option<Thread>> {
        let dir = self.dir()?.ok_or(CommentError::Missing(id))?;
        let _lock = lock(dir)?;
        let path = thread_path(dir, id);
        let mut t = read_thread(&path, id)?;
        let at = t.messages.iter().position(|m| m.id == message).filter(|&at| at == 0 || t.messages[at].agent.is_none()).ok_or(CommentError::Missing(id))?;
        if at > 0 {
            t.last_message = last_message(&t);
            t.messages.remove(at);
            write_json(&path, &t)?;
            return Ok(Some(t));
        }
        fs::remove_file(&path).map_err(io_at(&path))?;
        // The saved copy goes with the last comment on it.
        if !read_threads(dir)?.iter().any(|o| o.saved == t.saved) {
            let _ = fs::remove_file(dir.join(SAVED_DIR).join(&t.saved));
        }
        Ok(None)
    }

    /// Applies `f` to comment `id` as it is now, and saves it.
    fn change(&self, id: u32, f: impl FnOnce(&mut Thread) -> Result<()>) -> Result<Thread> {
        let dir = self.dir()?.ok_or(CommentError::Missing(id))?;
        let _lock = lock(dir)?;
        let path = thread_path(dir, id);
        let mut t = read_thread(&path, id)?;
        f(&mut t)?;
        write_json(&path, &t)?;
        Ok(t)
    }
}

fn push(t: &mut Thread, agent: Option<&str>, text: String) {
    let id = last_message(t) + 1;
    t.last_message = id;
    t.messages.push(Message { id, agent: agent.map(str::to_owned), text, time: now(), edited: None, reviewed: None });
}

/// The last message number given out, also where it wasn't kept yet.
fn last_message(t: &Thread) -> u32 {
    t.messages.iter().map(|m| m.id).max().unwrap_or(0).max(t.last_message)
}

/// A branch that got another name.
struct Rename {
    from: String,
    to: String,
    /// Unix seconds.
    time: i64,
}

/// The renames from `since` on that git still knows of, oldest first: they are in the log of
/// the branch, which is renamed with it.
fn renames(common_dir: &Path, since: i64) -> Vec<Rename> {
    // Of thousands of branches, few have a log written to since.
    let older = |m: &fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).is_some_and(|t| (t.as_secs() as i64) < since);
    fn read(dir: &Path, older: &impl Fn(&fs::Metadata) -> bool, out: &mut Vec<Rename>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                read(&path, older, out);
                continue;
            }
            if e.metadata().is_ok_and(|m| older(&m)) {
                continue;
            }
            let Ok(log) = fs::read(&path) else { continue };
            // `<old> <new> <name> <<email>> <time> <zone>\tBranch: renamed refs/heads/a to refs/heads/b`
            out.extend(String::from_utf8_lossy(&log).lines().filter_map(|l| {
                let (who, what) = l.split_once('\t')?;
                let (from, to) = what.strip_prefix("Branch: renamed refs/heads/")?.split_once(" to refs/heads/")?;
                Some(Rename { from: from.to_owned(), to: to.to_owned(), time: who.rsplit(' ').nth(1)?.parse().ok()? })
            }));
        }
    }
    let mut out = Vec::new();
    read(&common_dir.join("logs/refs/heads"), &older, &mut out);
    out.sort_by_key(|r| r.time);
    out
}

/// Whether `dir` is named for a repository called `name`.
fn is_folder_of(dir: &Path, name: &str) -> bool {
    let dir = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dir.strip_prefix(name).is_some_and(|rest| rest.starts_with('-'))
}

/// A message's text without the space around it; it must say something.
fn clean(text: &str) -> Result<String> {
    let text = text.trim();
    if text.is_empty() { Err(CommentError::Empty) } else { Ok(text.to_owned()) }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn thread_path(dir: &Path, id: u32) -> PathBuf {
    dir.join(format!("{id}.json"))
}

fn read_thread(path: &Path, id: u32) -> Result<Thread> {
    match read_json(path) {
        Err(e) if e.source.kind() == io::ErrorKind::NotFound => Err(CommentError::Missing(id)),
        r => Ok(r?),
    }
}

/// Every comment in `dir`, by number. Files are replaced whole, so this needs no lock; one
/// deleted meanwhile is left out.
fn read_threads(dir: &Path) -> Result<Vec<Thread>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).map_err(io_at(dir))? {
        let path = e.map_err(io_at(dir))?.path();
        let id = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json")?.parse::<u32>().ok());
        let Some(id) = id else { continue };
        match read_thread(&path, id) {
            Ok(t) if !t.messages.is_empty() => out.push(t),
            Ok(_) | Err(CommentError::Missing(_)) => {}
            Err(e) => return Err(e),
        }
    }
    out.sort_by_key(|t| t.id);
    Ok(out)
}

//! Comments not sent yet, kept in the app's own folder (never in the repository), so that none
//! is lost with its card, its tab or the app, or when it can't be saved: a JSON file per text,
//! and a copy of each file a new one is on, as it was then, named by its content. Only the app
//! reads and writes them; the `dv` command line knows nothing of them. One not changed for a
//! month is forgotten.

use crate::comments::{Message, Reviewed, Side, Thread};
use crate::files::{FileError, io_at, read_json, sha, write_atomic, write_json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use std::{fs, io};

const SOURCES: &str = "files";

/// How long a text is kept unchanged.
const KEPT_FOR: i64 = 30 * 86_400;

/// What a text is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    /// A new comment on lines `start..=end` (1-based, in the file as it was) of `path`.
    New {
        side: Side,
        path: String,
        start: u32,
        end: u32,
        /// The commit reviewed (for uncommitted code the last one before it).
        commit: String,
        /// The code isn't in a commit.
        uncommitted: bool,
        /// The whole file as it was commented on ([`Drafts::source`]): none if it wasn't read yet.
        /// The comments store's name for a file is the same.
        source: Option<String>,
    },
    /// An answer to comment `thread`; `instead` a comment of its own on the same lines, should
    /// that be deleted.
    Reply {
        thread: u32,
        instead: Option<Box<Target>>,
    },
    /// A new text for one of the user's messages.
    Edit {
        thread: u32,
        message: u32,
        instead: Option<Box<Target>>,
    },
}

/// Where a text is at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Being written in its card.
    Open,
    /// Put away (Esc, or with its tab): back when its comment is opened again.
    Kept,
    /// Sent: whether it was saved is known when it is read again ([`delivered`]).
    Sent,
    /// Not saved, and why.
    Failed(String),
}

/// A text not sent yet, or not known to be saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// Unique ([`new_key`]): names its file.
    pub key: u64,
    /// The repository ([`crate::comments::Store::repository`]).
    pub repository: PathBuf,
    /// The branch it is for, as it was called then.
    pub branch: String,
    pub target: Target,
    pub text: String,
    /// An edit's message as it was when changing it was begun.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub was: String,
    /// What was reviewed as it was begun.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<Reviewed>,
    pub state: State,
    /// Unix seconds, of its last change: when it was sent, for one sent.
    pub time: i64,
}

/// The texts kept under the app's folder.
#[derive(Clone, Debug)]
pub struct Drafts {
    dir: PathBuf,
}

impl Drafts {
    /// Those under the app's folder `state_dir`. Creates nothing.
    pub fn new(state_dir: &Path) -> Drafts {
        Drafts { dir: state_dir.join("drafts") }
    }

    fn path(&self, key: u64) -> PathBuf {
        self.dir.join(format!("{key:016x}.json"))
    }

    /// Keeps `r`, in place of what it was.
    pub fn put(&self, r: &Record) -> Result<(), FileError> {
        fs::create_dir_all(&self.dir).map_err(io_at(&self.dir))?;
        write_json(&self.path(r.key), r)
    }

    /// Text `key`, if it is kept and can be read.
    pub fn get(&self, key: u64) -> Option<Record> {
        read_json(&self.path(key)).ok()
    }

    /// Forgets text `key`, if it is kept.
    pub fn remove(&self, key: u64) -> Result<(), FileError> {
        let path = self.path(key);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_at(&path)(e)),
            _ => Ok(()),
        }
    }

    /// Every text kept, oldest first. One that can't be read is left alone.
    pub fn all(&self) -> Vec<Record> {
        let Ok(entries) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut all: Vec<Record> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| read_json::<Record>(&p).ok())
            .collect();
        all.sort_by_key(|r| (r.time, r.key));
        all
    }

    /// The texts for `branch` of `repository`, oldest first.
    pub fn of(&self, repository: &Path, branch: &str) -> Vec<Record> {
        self.all().into_iter().filter(|r| r.repository == repository && r.branch == branch).collect()
    }

    /// The path of the copy named `name` ([`name_of`]).
    fn source_path(&self, name: &str) -> Result<PathBuf, FileError> {
        let path = self.dir.join(SOURCES).join(name);
        match !name.is_empty() && name.bytes().all(|b| b.is_ascii_hexdigit()) {
            true => Ok(path),
            false => Err(io_at(&path)(io::ErrorKind::InvalidInput.into())),
        }
    }

    /// Keeps a copy of `text`, the whole file a comment is on, as `name` ([`name_of`]), unless
    /// there is one: kept from now on, as one just made.
    pub fn keep_source(&self, name: &str, text: &str) -> Result<(), FileError> {
        let path = self.source_path(name)?;
        match fs::File::options().write(true).open(&path) {
            Ok(f) => f.set_modified(SystemTime::now()).map_err(io_at(&path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let dir = self.dir.join(SOURCES);
                fs::create_dir_all(&dir).map_err(io_at(&dir))?;
                write_atomic(&path, text.as_bytes())
            }
            Err(e) => Err(io_at(&path)(e)),
        }
    }

    /// The file `name` ([`Drafts::keep_source`]).
    pub fn source(&self, name: &str) -> Result<Arc<str>, FileError> {
        let path = self.source_path(name)?;
        fs::read_to_string(&path).map(Arc::from).map_err(io_at(&path))
    }

    /// Forgets the texts not changed for a month, and removes the copies of files no text is on
    /// but those kept in the last day: a text being begun may not be kept yet.
    pub fn prune(&self) {
        let mut on = std::collections::HashSet::new();
        let now = crate::comments::now();
        for r in self.all() {
            if now - r.time > KEPT_FOR {
                let _ = self.remove(r.key);
                continue;
            }
            let mut target = Some(&r.target);
            while let Some(t) = target {
                target = match t {
                    Target::New { source, .. } => {
                        on.extend(source.clone());
                        None
                    }
                    Target::Reply { instead, .. } | Target::Edit { instead, .. } => instead.as_deref(),
                };
            }
        }
        let Ok(entries) = fs::read_dir(self.dir.join(SOURCES)) else { return };
        let day_ago = SystemTime::now() - Duration::from_secs(86_400);
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < day_ago);
            if old && !on.contains(e.file_name().to_string_lossy().as_ref()) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

/// The name of a copy of `text` ([`Drafts::keep_source`]).
pub fn name_of(text: &str) -> String {
    sha(text.as_bytes())
}

/// A key no other text has.
pub fn new_key() -> u64 {
    loop {
        // SAFETY: arc4random has no preconditions.
        let key = unsafe { (u64::from(libc::arc4random()) << 32) | u64::from(libc::arc4random()) };
        if key != 0 {
            return key;
        }
    }
}

/// Whether `r`, sent, was saved: its text is in `threads` where it was sent, from then on.
pub fn delivered(r: &Record, threads: &[Thread]) -> bool {
    let text = r.text.trim();
    // The time it was sent is that of the last change to the text, before the save.
    let since = r.time - 2;
    let mine = |m: &Message| m.agent.is_none() && m.text == text && m.edited.unwrap_or(m.time) >= since;
    match &r.target {
        Target::New { side, path, start, end, .. } => threads.iter().any(|t| {
            t.branch == r.branch && t.path == *path && t.side == *side && (t.start, t.end) == (*start, *end) && t.messages.first().is_some_and(mine)
        }),
        Target::Reply { thread, .. } => threads.iter().any(|t| t.id == *thread && t.messages.iter().any(mine)),
        Target::Edit { thread, message, .. } => threads.iter().any(|t| t.id == *thread && t.messages.iter().any(|m| m.id == *message && m.text == text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(key: u64, branch: &str, target: Target) -> Record {
        Record { key, repository: "/r/.git".into(), branch: branch.into(), target, text: "hello".into(), was: String::new(), reviewed: None, state: State::Open, time: 100 }
    }

    fn new_on(path: &str) -> Target {
        Target::New { side: Side::New, path: path.into(), start: 2, end: 3, commit: "c".into(), uncommitted: false, source: None }
    }

    #[test]
    fn texts_are_kept_replaced_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let d = Drafts::new(dir.path());
        assert!(d.all().is_empty(), "nothing made yet");
        let mut a = record(1, "feature", new_on("a.rs"));
        d.put(&a).unwrap();
        d.put(&record(2, "other", Target::Reply { thread: 4, instead: Some(Box::new(new_on("b.rs"))) })).unwrap();
        (a.text, a.state, a.time) = ("hello again".into(), State::Failed("changed meanwhile".into()), 200);
        d.put(&a).unwrap();
        assert_eq!(d.of(Path::new("/r/.git"), "feature"), [a.clone()]);
        assert_eq!(d.of(Path::new("/elsewhere/.git"), "feature"), []);
        assert_eq!(d.all().iter().map(|r| r.key).collect::<Vec<_>>(), [2, 1], "oldest first");
        std::fs::write(dir.path().join("drafts/broken.json"), "{").unwrap();
        d.remove(2).unwrap();
        d.remove(2).unwrap();
        assert_eq!(d.all(), [a]);
    }

    #[test]
    fn a_file_is_kept_once_and_goes_once_no_text_is_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let d = Drafts::new(dir.path());
        let (name, other) = (name_of("one\ntwo\n"), name_of("three\n"));
        d.keep_source(&name, "one\ntwo\n").unwrap();
        d.keep_source(&name, "not read again").unwrap();
        assert_eq!(&*d.source(&name).unwrap(), "one\ntwo\n");
        assert!(d.source("../x").is_err() && d.keep_source("../x", "").is_err());
        d.keep_source(&other, "three\n").unwrap();
        let on = |name: &str| {
            let Target::New { side, path, start, end, commit, uncommitted, .. } = new_on("a.rs") else { unreachable!() };
            let instead = Target::New { side, path, start, end, commit, uncommitted, source: Some(name.into()) };
            Target::Edit { thread: 1, message: 1, instead: Some(Box::new(instead)) }
        };
        d.put(&Record { time: crate::comments::now(), ..record(1, "b", on(&name)) }).unwrap();
        d.prune();
        assert!(d.source(&other).is_ok(), "kept today: a text may be begun on it");
        let made = |n: &str, at: SystemTime| fs::File::options().write(true).open(dir.path().join("drafts/files").join(n)).unwrap().set_modified(at).unwrap();
        let days_ago = SystemTime::now() - Duration::from_secs(2 * 86_400);
        made(&name, days_ago);
        made(&other, days_ago);
        d.keep_source(&other, "three\n").unwrap();
        d.prune();
        assert!(d.source(&other).is_ok(), "kept again, as a text is begun on it");
        made(&other, days_ago);
        d.prune();
        assert!(d.source(&name).is_ok() && d.source(&other).is_err());
    }

    #[test]
    fn a_text_not_changed_for_a_month_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let d = Drafts::new(dir.path());
        let now = crate::comments::now();
        d.put(&Record { time: now - 31 * 86_400, ..record(1, "b", new_on("a.rs")) }).unwrap();
        d.put(&Record { time: now - 29 * 86_400, ..record(2, "b", new_on("a.rs")) }).unwrap();
        d.prune();
        assert_eq!(d.all().iter().map(|r| r.key).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_text_sent_is_found_saved_where_it_was_sent() {
        let message = |id: u32, text: &str, time: i64| Message { id, agent: None, text: text.into(), time, edited: None, reviewed: None };
        let thread = Thread {
            id: 7,
            branch: "feature".into(),
            commit: "c".into(),
            uncommitted: false,
            path: "a.rs".into(),
            side: Side::New,
            start: 2,
            end: 3,
            saved: "s".into(),
            resolved: None,
            last_message: 2,
            messages: vec![message(1, "hello", 101), message(2, "an answer", 150)],
        };
        let threads = [thread];
        let sent = |target: Target, text: &str, time: i64| Record { text: text.into(), time, state: State::Sent, ..record(1, "feature", target) };
        assert!(delivered(&sent(new_on("a.rs"), " hello\n", 100), &threads));
        assert!(!delivered(&sent(new_on("b.rs"), "hello", 100), &threads), "another file");
        assert!(!delivered(&sent(new_on("a.rs"), "hello", 120), &threads), "an earlier one says the same");
        assert!(delivered(&sent(Target::Reply { thread: 7, instead: None }, "an answer", 149), &threads));
        assert!(!delivered(&sent(Target::Reply { thread: 8, instead: None }, "an answer", 149), &threads));
        assert!(delivered(&sent(Target::Edit { thread: 7, message: 2, instead: None }, "an answer", 149), &threads));
        assert!(!delivered(&sent(Target::Edit { thread: 7, message: 2, instead: None }, "edited", 149), &threads));
    }
}

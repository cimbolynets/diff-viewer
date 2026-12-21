//! The texts of comments not sent yet, kept on disk as they change ([`dv_core::drafts`]): a
//! thread of their own writes them, the last version of each, so that typing never waits for
//! the disk. Each is shown in one tab at a time: the one that holds it.

use crate::review::Review;
use dv_core::drafts::{Drafts, Record, Target};
use gpui::{App, Entity, EntityId, Global, WeakEntity};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

/// Copies of the files a text is on (name, text): kept with it, unless they are.
pub type Copies = Vec<(String, Arc<str>)>;

enum Job {
    /// The record, and the files it is on that may not be kept yet.
    Put(PathBuf, Record, Copies),
    Remove(PathBuf, u64),
    /// The file a new comment is on, read since it was kept (name, text).
    Read(PathBuf, u64, String, Arc<str>),
    Done(mpsc::Sender<()>),
}

fn send(job: Job) {
    static JOBS: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("drafts".into()).spawn(move || write(rx)).expect("a thread for drafts");
        Mutex::new(tx)
    });
    jobs.lock().unwrap_or_else(|e| e.into_inner()).send(job).ok();
}

/// The texts forgotten since the app started: one still on disk isn't taken again.
static GONE: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn gone() -> std::sync::MutexGuard<'static, Option<HashSet<u64>>> {
    GONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps `r` in the app's folder, in place of its earlier versions, with copies of the files
/// it is on.
pub fn put(r: Record, files: Copies) {
    put_in(crate::persist::dir(), r, files);
}

/// [`put`], in the app's folder `dir` (from any thread).
pub fn put_in(dir: PathBuf, r: Record, files: Copies) {
    if let Some(g) = gone().as_mut() {
        g.remove(&r.key);
    }
    send(Job::Put(dir, r, files));
}

/// Forgets text `key`, in the app's folder `dir` (from any thread).
pub fn remove_in(dir: PathBuf, key: u64) {
    gone().get_or_insert_default().insert(key);
    send(Job::Remove(dir, key));
}

pub fn remove(key: u64) {
    remove_in(crate::persist::dir(), key);
}

pub fn forgotten(key: u64) -> bool {
    gone().as_ref().is_some_and(|g| g.contains(&key))
}

/// The new comments whose file is being read: none is offered to another tab meanwhile.
static READING: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn reading_now() -> std::sync::MutexGuard<'static, Option<HashSet<u64>>> {
    READING.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn begin_read(key: u64) {
    reading_now().get_or_insert_default().insert(key);
}

/// The file of new comment `key` was read as `name` (in the app's folder `dir`), if it could
/// be: a text kept without it, its tab closed meanwhile, is kept with it.
pub fn end_read(dir: PathBuf, key: u64, file: Option<(String, Arc<str>)>) {
    if let Some((name, text)) = file {
        send(Job::Read(dir, key, name, text));
    }
    if let Some(r) = reading_now().as_mut() {
        r.remove(&key);
    }
}

pub fn reading(key: u64) -> bool {
    reading_now().as_ref().is_some_and(|r| r.contains(&key))
}

/// Waits until what was asked for is written, a while at most: as the app quits.
pub fn flush() {
    let (tx, rx) = mpsc::channel();
    send(Job::Done(tx));
    rx.recv_timeout(std::time::Duration::from_secs(2)).ok();
}

fn write(rx: mpsc::Receiver<Job>) {
    while let Ok(first) = rx.recv() {
        let mut jobs = vec![first];
        jobs.extend(rx.try_iter());
        // Of each text, only what comes last is written.
        let last = |from: usize, key: u64| {
            !jobs[from + 1..].iter().any(|j| matches!(j, Job::Put(_, r, _) if r.key == key) || matches!(j, Job::Remove(_, k) if *k == key))
        };
        let keep = |drafts: &Drafts, name: &str, text: &str| {
            if let Err(e) = drafts.keep_source(name, text) {
                eprintln!("dv: can't keep a commented file: {e}");
            }
        };
        let put = |drafts: &Drafts, r: &Record| {
            if let Err(e) = drafts.put(r) {
                eprintln!("dv: can't keep a comment's text: {e}");
            }
        };
        for (i, job) in jobs.iter().enumerate() {
            match job {
                Job::Put(dir, r, files) if last(i, r.key) => {
                    let drafts = Drafts::new(dir);
                    for (name, text) in files {
                        keep(&drafts, name, text);
                    }
                    put(&drafts, r);
                }
                Job::Read(dir, key, name, text) if last(i, *key) => {
                    let drafts = Drafts::new(dir);
                    if let Some(mut r) = drafts.get(*key)
                        && let Target::New { source: source @ None, .. } = &mut r.target
                    {
                        keep(&drafts, name, text);
                        *source = Some(name.clone());
                        put(&drafts, &r);
                    }
                }
                Job::Remove(dir, key) if last(i, *key) => {
                    if let Err(e) = Drafts::new(dir).remove(*key) {
                        eprintln!("dv: can't forget a comment's text: {e}");
                    }
                }
                Job::Done(done) => {
                    done.send(()).ok();
                }
                _ => {}
            }
        }
    }
}

/// The texts whose save is being made: none is offered again meanwhile.
static SENDING: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn sending_now() -> std::sync::MutexGuard<'static, Option<HashSet<u64>>> {
    SENDING.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn begin_send(key: u64) {
    sending_now().get_or_insert_default().insert(key);
}

pub fn end_send(key: u64) {
    if let Some(s) = sending_now().as_mut() {
        s.remove(&key);
    }
}

pub fn sending(key: u64) -> bool {
    sending_now().as_ref().is_some_and(|s| s.contains(&key))
}

/// The tab each text is shown in.
#[derive(Default)]
struct Holders(HashMap<u64, WeakEntity<Review>>);

impl Global for Holders {}

/// Whether `holder` is an open tab, other than `me` (which may be being changed: not read).
fn open_tab(holder: &WeakEntity<Review>, me: EntityId, cx: &App) -> bool {
    holder.entity_id() != me && holder.upgrade().is_some_and(|r| !r.read(cx).closed)
}

/// Whether `by` can show text `key`: no other open tab does. If it can, it does from now on.
pub fn claim(key: u64, by: &Entity<Review>, cx: &mut App) -> bool {
    let holder = cx.try_global::<Holders>().and_then(|h| h.0.get(&key).cloned());
    if holder.is_some_and(|h| open_tab(&h, by.entity_id(), cx)) {
        return false;
    }
    give(key, by, cx);
    true
}

/// `by` shows text `key` from now on.
pub fn give(key: u64, by: &Entity<Review>, cx: &mut App) {
    cx.default_global::<Holders>().0.insert(key, by.downgrade());
}

/// The texts shown in open tabs, `me`'s among them.
pub fn held(me: EntityId, cx: &App) -> HashSet<u64> {
    let Some(holders) = cx.try_global::<Holders>() else { return HashSet::new() };
    holders.0.iter().filter(|(_, h)| h.entity_id() == me || open_tab(h, me, cx)).map(|(k, _)| *k).collect()
}

/// Forgets the texts not changed for a month, and the files no text is on, in the background.
pub fn prune(cx: &mut App) {
    let drafts = Drafts::new(&crate::persist::dir());
    cx.background_executor().spawn(async move { drafts.prune() }).detach();
}

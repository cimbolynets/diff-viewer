//! The texts of comments not sent yet, kept on disk as they change ([`dv_core::drafts`]): a
//! thread of their own writes them, the last version of each, so that typing never waits for
//! the disk. Each is shown in one tab at a time: the one that holds it. The app's other records
//! of the review are written in turn by a thread of their own ([`write_in_turn`]), as one may
//! wait for git, and waited for alike.

use crate::review::Review;
use dv_core::RepositoryId;
use dv_core::drafts::{Drafts, NewOn, Record, Target};
use gpui::{App, Entity, EntityId, Global, WeakEntity};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

/// Copies of the files a text is on (name, text): kept with it, unless they are.
pub type Copies = Vec<(String, Arc<str>)>;

#[expect(clippy::large_enum_variant, reason = "few are waiting at a time")]
enum Job {
    /// The record, and the files it is on that may not be kept yet.
    Put(PathBuf, Record, Copies),
    Remove(PathBuf, u64),
    /// The file a new comment is on, read since it was kept (name, text).
    Read(PathBuf, u64, String, Arc<str>),
    /// Run once what was asked for before it is written.
    Done(Box<dyn Fn() + Send>),
    Write(OwnRecord, Box<dyn Fn() + Send>),
}

/// Another record of a repository, by its name.
pub type OwnRecord = (RepositoryId, &'static str);

/// What a thread writes: the texts, or the other records, so that neither holds the other up.
#[derive(Clone, Copy)]
enum Lane {
    Texts,
    Records,
}

fn send(lane: Lane, job: Job) {
    static TEXTS: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    static RECORDS: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    let (jobs, name) = match lane {
        Lane::Texts => (&TEXTS, "drafts"),
        Lane::Records => (&RECORDS, "records"),
    };
    let jobs = jobs.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name(name.into()).spawn(move || write(rx)).expect("a thread for writing");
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
    send(Lane::Texts, Job::Put(dir, r, files));
}

/// Forgets text `key`, in the app's folder `dir` (from any thread).
pub fn remove_in(dir: PathBuf, key: u64) {
    gone().get_or_insert_default().insert(key);
    send(Lane::Texts, Job::Remove(dir, key));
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
        send(Lane::Texts, Job::Read(dir, key, name, text));
    }
    if let Some(r) = reading_now().as_mut() {
        r.remove(&key);
    }
}

pub fn reading(key: u64) -> bool {
    reading_now().as_ref().is_some_and(|r| r.contains(&key))
}

/// Has `write` write `record` in turn, by the records' thread: of those asked for at
/// once, the last.
pub fn write_in_turn(record: OwnRecord, write: impl Fn() + Send + 'static) {
    send(Lane::Records, Job::Write(record, Box::new(write)));
}

/// Waits until all that was asked for is written, a while at most: whether it is.
#[cfg(test)]
pub fn flush() -> bool {
    flush_within(Duration::from_secs(2), &[Lane::Texts, Lane::Records])
}

/// [`flush`] of the texts alone.
pub fn flush_texts() -> bool {
    flush_within(Duration::from_secs(2), &[Lane::Texts])
}

/// [`flush`] as the app quits: however often it is asked for then, it waits half a second in all.
pub fn flush_at_quit() {
    static BY: OnceLock<Instant> = OnceLock::new();
    let by = *BY.get_or_init(|| Instant::now() + Duration::from_millis(500));
    flush_within(by.saturating_duration_since(Instant::now()), &[Lane::Texts, Lane::Records]);
}

fn flush_within(wait: Duration, lanes: &[Lane]) -> bool {
    let by = Instant::now() + wait;
    let (tx, rx) = mpsc::channel();
    for &lane in lanes {
        let tx = tx.clone();
        send(lane, Job::Done(Box::new(move || {
            tx.send(()).ok();
        })));
    }
    lanes.iter().all(|_| rx.recv_timeout(by.saturating_duration_since(Instant::now())).is_ok())
}

fn write(rx: mpsc::Receiver<Job>) {
    while let Ok(first) = rx.recv() {
        let mut jobs = vec![first];
        jobs.extend(rx.try_iter());
        // Of each text, only what comes last is written: before anything waits for it.
        let last = |from: usize, key: u64| {
            !jobs[from + 1..]
                .iter()
                .take_while(|j| !matches!(j, Job::Done(_)))
                .any(|j| matches!(j, Job::Put(_, r, _) if r.key == key) || matches!(j, Job::Remove(_, k) if *k == key))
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
                    // Sent without the file of the new comment it is, that file is read by now: as
                    // the save of one begun before its file was read fails, say.
                    let mut r = r.clone();
                    if let Target::New(NewOn { source: source @ None, .. }) = &mut r.target {
                        let read = jobs[..i].iter().rev().find_map(|j| match j {
                            Job::Read(_, k, name, text) if *k == r.key => Some((name, text)),
                            _ => None,
                        });
                        *source = match read {
                            Some((name, text)) => {
                                keep(&drafts, name, text);
                                Some(name.clone())
                            }
                            None => drafts.get(r.key).and_then(|was| if let Target::New(on) = was.target { on.source } else { None }),
                        };
                    }
                    put(&drafts, &r);
                }
                Job::Read(dir, key, name, text) if last(i, *key) => {
                    let drafts = Drafts::new(dir);
                    if let Some(mut r) = drafts.get(*key)
                        && let Target::New(NewOn { source: source @ None, .. }) = &mut r.target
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
                Job::Write(record, write) if !jobs[i + 1..].iter().take_while(|j| !matches!(j, Job::Done(_))).any(|j| matches!(j, Job::Write(r, _) if r == record)) => write(),
                Job::Done(done) => done(),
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

/// Text `key` is shown nowhere any more: whoever shows what it is on next can have it.
pub fn let_go(key: u64, cx: &mut App) {
    if cx.has_global::<Holders>() {
        cx.global_mut::<Holders>().0.remove(&key);
    }
}

/// The texts shown in open tabs, `me`'s among them.
pub fn held(me: EntityId, cx: &App) -> HashSet<u64> {
    let Some(holders) = cx.try_global::<Holders>() else { return HashSet::new() };
    holders.0.iter().filter(|(_, h)| h.entity_id() == me || open_tab(h, me, cx)).map(|(k, _)| *k).collect()
}

/// Forgets the texts not changed for a month, and the files no text is on, in the background; and
/// what git made for the app that long ago.
pub fn prune(cx: &mut App) {
    let drafts = Drafts::new(&crate::persist::dir());
    cx.background_executor()
        .spawn(async move {
            drafts.prune();
            dv_core::git::prune_objects();
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::drafts::State;

    fn record(key: u64, text: &str, source: Option<&str>) -> Record {
        let side = dv_core::comments::Side::New;
        let target = Target::New(NewOn { side, path: "a.ts".into(), start: 1, end: 1, commit: "c".into(), uncommitted: false, source: source.map(str::to_owned) });
        Record { key, repository: RepositoryId::of(std::path::Path::new("/r")), branch: "b".into(), target, text: text.into(), reviewed: None, state: State::Open, time: dv_core::comments::now() }
    }

    /// The writer, given `jobs` all at once.
    fn written(jobs: Vec<Job>) {
        let (tx, rx) = mpsc::channel();
        for job in jobs {
            tx.send(job).unwrap();
        }
        drop(tx);
        write(rx);
    }

    /// A record slow to write (the first of a repository looks for its first commit) holds no
    /// text up: the app may quit before it is written.
    #[test]
    fn a_record_slow_to_write_holds_no_text_up() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().to_owned();
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        write_in_turn((RepositoryId::of(&at), "slow"), move || {
            held.lock().unwrap().recv_timeout(Duration::from_secs(5)).ok();
        });
        put_in(at.clone(), record(1, "typed", None), Vec::new());
        let by = Instant::now() + Duration::from_secs(2);
        while Drafts::new(&at).get(1).is_none() && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(5));
        }
        let kept = Drafts::new(&at).get(1).map(|r| r.text);
        release.send(()).ok();
        assert_eq!(kept.as_deref(), Some("typed"));
    }

    /// Of the writes of one record asked for at once, the last is made; one asked for before a
    /// flush is made by then.
    #[test]
    fn a_record_is_written_as_last_asked() {
        let made = Arc::new(Mutex::new(Vec::new()));
        let job = |name: &'static str, n: u32| {
            let made = made.clone();
            Job::Write((RepositoryId::of(std::path::Path::new("/r")), name), Box::new(move || made.lock().unwrap().push(n)))
        };
        written(vec![job("a", 1), job("b", 2), job("a", 3), Job::Done(Box::new(|| {})), job("a", 4)]);
        assert_eq!(*made.lock().unwrap(), [2, 3, 4]);
    }

    #[test]
    fn what_was_asked_for_before_a_flush_is_written_by_then() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().to_owned();
        let seen = Arc::new(Mutex::new(None));
        let (s, d) = (seen.clone(), at.clone());
        written(vec![
            Job::Put(at.clone(), record(1, "first", None), Vec::new()),
            Job::Done(Box::new(move || *s.lock().unwrap() = Drafts::new(&d).get(1).map(|r| r.text))),
            Job::Put(at.clone(), record(1, "first and second", None), Vec::new()),
        ]);
        assert_eq!(seen.lock().unwrap().as_deref(), Some("first"));
        assert_eq!(Drafts::new(&at).get(1).unwrap().text, "first and second");
    }

    /// As when a save fails: what is kept then was taken before the comment's file was read.
    #[test]
    fn a_file_read_for_a_text_stays_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().to_owned();
        let drafts = Drafts::new(&at);
        let file = "the file\n";
        let name = dv_core::drafts::name_of(file);
        let source = |key| drafts.get(key).and_then(|r| if let Target::New(on) = r.target { on.source } else { None });
        written(vec![Job::Read(at.clone(), 1, name.clone(), file.into()), Job::Put(at.clone(), record(1, "not saved", None), Vec::new())]);
        assert_eq!(source(1).as_deref(), Some(name.as_str()), "read just before");
        assert_eq!(&*drafts.source(&name).unwrap(), file);
        written(vec![Job::Put(at.clone(), record(2, "once", Some(&name)), Vec::new())]);
        written(vec![Job::Put(at.clone(), record(2, "again", None), Vec::new())]);
        assert_eq!(source(2).as_deref(), Some(name.as_str()), "read long before");
    }
}

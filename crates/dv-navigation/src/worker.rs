//! Each provider has a thread of its own and stays warm for a while. The compiler runs in another
//! process, a copy of `dv`: whatever a project's types do to it, the app goes on.

use crate::{Backend, Preparation, Provider, Request, Results, lsp::Lsp, typescript::TypeScript, typescript::jsc::RunLoop};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

/// `dv`'s first argument when it is the compiler's process.
pub const WORKER_ARG: &str = "--dv-typescript-worker";
const IDLE: Duration = Duration::from_secs(5 * 60);
const TIMEOUT: Duration = Duration::from_secs(60);
type Reply<T> = Result<T, String>;

struct Query {
    backend: Backend,
    req: Request,
    reply: mpsc::Sender<Result<Results>>,
}

enum Job {
    Query(Box<Query>),
    /// For the compiler only.
    Prepare(Preparation),
    /// To be there, without being asked anything.
    Start(What),
}

/// A compiler or a language server, and the folders it is started for.
#[derive(Clone)]
pub(crate) struct What {
    pub backend: Backend,
    /// The worktree, and the project's folder in it.
    pub root: PathBuf,
    pub project: PathBuf,
}

/// What a thread runs: the compiler, or the server of a language.
type Slot = Option<String>;

fn slot(backend: &Backend) -> Slot {
    match backend {
        Backend::TypeScript => None,
        Backend::Local(server) => Some(server.language.clone()),
    }
}

/// Runs, as the leader of a process group.
struct Started {
    generation: u64,
    pid: u32,
    what: What,
}

/// What the compiler's process is sent.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Message<'a> {
    Query(Cow<'a, Request>),
    Prepare(Cow<'a, Preparation>, usize),
}

/// The threads, by what they run.
static THREADS: Mutex<Option<HashMap<Slot, mpsc::Sender<Job>>>> = Mutex::new(None);
static ENDED: Mutex<Ended> = Mutex::new(Ended { now: 1, all: 0, one: BTreeMap::new() });
static KEPT: AtomicBool = AtomicBool::new(false);
static GROUPS: Mutex<Vec<Started>> = Mutex::new(Vec::new());

/// The generations that have ended: up to one of all providers, and of some up to a later one.
struct Ended {
    now: u64,
    all: u64,
    one: BTreeMap<Slot, u64>,
}

/// Taken when a lookup is asked for, before even its background work starts.
#[derive(Clone, Copy)]
pub struct Generation(u64);

impl Generation {
    pub fn current() -> Self {
        Self(ENDED.lock().unwrap().now)
    }

    /// Whether what `slot` was asked then still counts.
    fn counts(self, slot: &Slot) -> bool {
        let ended = ENDED.lock().unwrap();
        self.0 > ended.all && ended.one.get(slot).is_none_or(|&g| self.0 > g)
    }

    fn check(self, slot: &Slot) -> Result<()> {
        ensure!(self.counts(slot), "The lookup stopped");
        Ok(())
    }

    /// Whether a lookup asked for then would still be answered.
    pub fn is_current(self, backend: &Backend) -> bool {
        self.counts(&slot(backend))
    }

    pub fn query(self, backend: Backend, req: Request) -> Result<Results> {
        let slot = slot(&backend);
        let result = enqueue(self, backend, req)?;
        loop {
            let reply = result.recv_timeout(Duration::from_millis(50));
            self.check(&slot)?;
            match reply {
                Ok(answer) => return answer,
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("The lookup stopped"),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

/// Looks a name up. Blocking; a newer lookup by the same provider takes the place of one that
/// hasn't started yet.
pub fn query(backend: Backend, req: Request) -> Result<Results> {
    Generation::current().query(backend, req)
}

pub(super) fn enqueue(generation: Generation, backend: Backend, req: Request) -> Result<mpsc::Receiver<Result<Results>>> {
    backend.validate(&req)?;
    let (reply, result) = mpsc::channel();
    submit(generation, slot(&backend), Job::Query(Box::new(Query { backend, req, reply })))?;
    Ok(result)
}

/// Has the compiler read what will be asked about while the user reads the diff. Lookups go first,
/// also when it has begun.
pub fn prepare(what: Preparation) {
    let _ = submit(Generation::current(), None, Job::Prepare(what));
}

/// Whether the app is in use: what it has started stays warm, however long nothing is looked up.
pub fn keep(in_use: bool) {
    KEPT.store(in_use, SeqCst);
}

fn submit(generation: Generation, slot: Slot, job: Job) -> Result<()> {
    let sent = {
        let mut threads = THREADS.lock().unwrap();
        generation.check(&slot)?;
        let jobs = threads.get_or_insert_default().entry(slot.clone()).or_insert_with(|| {
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || supervise(receive, slot, generation));
            send
        });
        jobs.send(job)
    };
    sent.ok().context("The lookup stopped")
}

/// Ends every compiler and language server.
pub fn stop() {
    cancel()();
}

/// Cancels immediately. Run the returned part off the UI thread: a spawn may be in progress.
pub fn cancel() -> impl FnOnce() {
    let mut threads = THREADS.lock().unwrap();
    let through = {
        let mut ended = ENDED.lock().unwrap();
        ended.all = ended.now;
        ended.one.clear();
        ended.now += 1;
        ended.all
    };
    *threads = None;
    move || end(|s| s.generation <= through)
}

/// As [`cancel`], of one: the server of a language, or the compiler (`None`). The next lookup
/// starts it again.
pub fn cancel_one(language: Option<&str>) -> impl FnOnce() + use<> {
    let it = language.map(str::to_owned);
    let mut threads = THREADS.lock().unwrap();
    let through = {
        let mut ended = ENDED.lock().unwrap();
        let through = ended.now;
        ended.one.insert(it.clone(), through);
        ended.now += 1;
        through
    };
    if let Some(threads) = threads.as_mut() {
        threads.remove(&it);
    }
    move || end(|s| s.generation <= through && slot(&s.what.backend) == it)
}

/// Kills those of what runs that `gone` is of.
fn end(gone: impl Fn(&Started) -> bool) {
    GROUPS.lock().unwrap().retain(|s| {
        let gone = gone(s);
        if gone {
            kill_group(s.pid);
        }
        !gone
    });
}

/// A compiler or a language server that runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    /// The language of a server; none is the compiler in the app.
    pub language: Option<String>,
    /// The worktree it reads.
    pub root: PathBuf,
    /// Of all its processes, in bytes.
    pub memory: u64,
    /// "Indexing 43%".
    pub busy: Option<String>,
}

/// What runs now. Blocking: something may be starting.
pub fn running() -> Vec<Running> {
    let groups = GROUPS.lock().unwrap();
    let running = |s: &Started| {
        let memory = group_memory(s.pid)?;
        Some(Running { language: slot(&s.what.backend), root: s.what.root.clone(), memory, busy: crate::lsp::progress_of(s.pid) })
    };
    groups.iter().filter_map(running).collect()
}

/// Ends it as [`cancel_one`] does, and starts it where it ran. Blocking.
pub fn restart(language: Option<&str>) {
    let it = language.map(str::to_owned);
    let what = GROUPS.lock().unwrap().iter().find(|s| slot(&s.what.backend) == it).map(|s| s.what.clone());
    cancel_one(language)();
    if let Some(what) = what {
        let _ = submit(Generation::current(), it, Job::Start(what));
    }
}

/// The leader is reaped only after its group has been removed and signalled.
pub(crate) struct Process {
    pub child: Child,
    managed: bool,
}

impl Process {
    pub fn start(command: &mut Command, what: What, generation: Option<Generation>) -> Result<Self> {
        let mut groups = GROUPS.lock().unwrap();
        if let Some(g) = generation {
            g.check(&slot(&what.backend))?;
        }
        // A server runs till it is let go.
        let child = dv_core::process::own_descriptors_only(command).process_group(0).spawn()?;
        if let Some(g) = generation {
            groups.push(Started { generation: g.0, pid: child.id(), what });
        }
        Ok(Self { child, managed: generation.is_some() })
    }
}

pub(crate) fn kill_group(pid: u32) {
    // SAFETY: the unreaped child is the leader of its own process group.
    unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
}

/// The memory of a process group in bytes, as Activity Monitor counts it; none once it has ended.
fn group_memory(leader: u32) -> Option<u64> {
    let mut pids = [0i32; 256];
    // SAFETY: it writes at most the size it is given.
    let n = unsafe { libc::proc_listpgrppids(leader as i32, pids.as_mut_ptr().cast(), size_of_val(&pids) as i32) };
    let of = |&pid: &i32| {
        // SAFETY: it only fills the struct it is given, which is that of this version.
        unsafe {
            let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
            let to = (&raw mut usage).cast();
            (libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, to) == 0).then_some(usage.ri_phys_footprint)
        }
    };
    pids[..usize::try_from(n).unwrap_or(0).min(pids.len())].iter().filter_map(of).reduce(|a, b| a + b)
}

impl Drop for Process {
    fn drop(&mut self) {
        let pid = self.child.id();
        {
            let mut groups = GROUPS.lock().unwrap();
            if !self.managed {
                kill_group(pid);
            } else if let Some(i) = groups.iter().position(|s| s.pid == pid) {
                groups.swap_remove(i);
                kill_group(pid);
            }
        }
        let _ = self.child.wait();
    }
}

/// A provider for `backend`: the warm one, unless it is of something else.
fn provider(warm: &mut Option<(Backend, Box<dyn Provider>)>, backend: &Backend, root: &Path, generation: Generation) -> Result<Box<dyn Provider>> {
    Ok(match (warm.take(), backend) {
        (Some((kept, provider)), _) if kept == *backend => provider,
        (_, Backend::TypeScript) => Box::new(Compiler::start(root, generation)?),
        (_, Backend::Local(server)) => Box::new(Lsp::new(server.clone(), Some(generation))),
    })
}

fn supervise(jobs: mpsc::Receiver<Job>, slot: Slot, generation: Generation) {
    let mut warm: Option<(Backend, Box<dyn Provider>)> = None;
    // What is left to prepare, and the part of it to go on with.
    let mut rest: Option<(Preparation, usize)> = None;
    loop {
        let mut next = None;
        let mut start = None;
        // With something left to prepare, only what is there already is taken first.
        let wait = if rest.is_some() { Duration::ZERO } else { IDLE };
        let mut take = |job| match job {
            Job::Query(query) => {
                if let Some(old) = next.replace(query) {
                    let _ = old.reply.send(Err(anyhow::anyhow!("Replaced by a newer lookup")));
                }
            }
            Job::Prepare(what) => rest = Some((what, 0)),
            Job::Start(what) => start = Some(what),
        };
        match jobs.recv_timeout(wait) {
            Ok(job) => take(job),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        while let Ok(job) = jobs.try_recv() {
            take(job);
        }
        if let Some(query) = next {
            let Query { backend, req, reply } = *query;
            let run = || -> Result<Results> {
                generation.check(&slot)?;
                let mut provider = provider(&mut warm, &backend, &req.root, generation)?;
                // One that fails isn't kept.
                let results = provider.query(&req)?;
                generation.check(&slot)?;
                warm = Some((backend, provider));
                Ok(results)
            };
            // It has started what was to be there, too.
            let _ = reply.send(run());
        } else if let Some(what) = start {
            let mut run = || -> Result<()> {
                generation.check(&slot)?;
                let mut provider = provider(&mut warm, &what.backend, &what.root, generation)?;
                provider.start(&what.root, &what.project)?;
                generation.check(&slot)?;
                warm = Some((what.backend.clone(), provider));
                Ok(())
            };
            let _ = run();
        } else if let Some((what, part)) = rest.take() {
            let mut run = || -> Result<bool> {
                generation.check(&slot)?;
                let mut provider = provider(&mut warm, &Backend::TypeScript, &what.root, generation)?;
                let more = provider.prepare(&what, part)?;
                generation.check(&slot)?;
                warm = Some((Backend::TypeScript, provider));
                Ok(more)
            };
            if run().unwrap_or(false) {
                rest = Some((what, part + 1));
            }
        } else if !KEPT.load(SeqCst) {
            warm = None;
        }
    }
}

struct Compiler {
    generation: Generation,
    /// The worktree it has read. For another one there is another process: what this one holds is of
    /// no use there, and would stay in its memory.
    root: PathBuf,
    _process: Process,
    input: ChildStdin,
    /// A line for each message.
    output: mpsc::Receiver<String>,
}

impl Compiler {
    fn start(root: &Path, generation: Generation) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg(WORKER_ARG).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut process = Process::start(&mut command, What { backend: Backend::TypeScript, root: root.to_owned(), project: root.to_owned() }, Some(generation)).context("Can't start the compiler")?;
        let input = process.child.stdin.take().unwrap();
        let reader = BufReader::new(process.child.stdout.take().unwrap());
        let (tx, output) = mpsc::channel();
        std::thread::spawn(move || {
            for reply in reader.lines() {
                let Ok(reply) = reply else { break };
                if tx.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Self { generation, root: root.to_owned(), _process: process, input, output })
    }

    fn ask<T: DeserializeOwned>(&mut self, message: Message) -> Result<T> {
        let root = match &message {
            Message::Query(q) => &q.root,
            Message::Prepare(p, _) => &p.root,
        };
        if *root != self.root {
            *self = Compiler::start(root, self.generation)?;
        }
        let mut message = serde_json::to_vec(&message)?;
        message.push(b'\n');
        self.input.write_all(&message)?;
        match self.output.recv_timeout(TIMEOUT) {
            Ok(reply) => serde_json::from_str::<Reply<T>>(&reply)?.map_err(anyhow::Error::msg),
            Err(mpsc::RecvTimeoutError::Timeout) => bail!("The compiler took too long"),
            Err(_) => bail!("The compiler stopped"),
        }
    }
}

impl Provider for Compiler {
    fn query(&mut self, req: &Request) -> Result<Results> {
        self.ask(Message::Query(Cow::Borrowed(req)))
    }

    fn prepare(&mut self, what: &Preparation, part: usize) -> Result<bool> {
        self.ask(Message::Prepare(Cow::Borrowed(what), part))
    }
}

/// Once nothing is asked, the compiler's process tidies up for this many steps, from the second (what
/// is prepared comes in parts, one right after another) and again from the middle: what it no longer
/// needs grows into gigabytes else.
const TIDYING: u32 = 8;
const STEP: Duration = Duration::from_millis(250);

/// What the compiler's process does: answers messages, one a line, until there are no more.
pub fn run_worker() -> Result<()> {
    let mut compiler = TypeScript::default();
    let mut out = io::stdout().lock();
    let (send, lines) = mpsc::channel();
    let here = RunLoop::current();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if send.send(line).is_err() {
                return;
            }
            here.stop();
        }
        drop(send);
        here.stop();
    });
    let mut tidied = 0;
    loop {
        let line = match lines.try_recv() {
            Err(mpsc::TryRecvError::Empty) if tidied < TIDYING => {
                if tidied % (TIDYING / 2) == 1 {
                    compiler.tidy();
                }
                RunLoop::run(STEP);
                tidied += 1;
                continue;
            }
            Err(mpsc::TryRecvError::Empty) => lines.recv().ok(),
            line => line.ok(),
        };
        let Some(line) = line else { return Ok(()) };
        tidied = 0;
        let reply = match serde_json::from_str(&line?)? {
            Message::Query(req) => {
                Backend::TypeScript.validate(&req)?;
                serde_json::to_vec(&compiler.query(&req).map_err(|e| format!("{e:#}")))
            }
            Message::Prepare(what, part) => serde_json::to_vec(&compiler.prepare(&what, part).map_err(|e| format!("{e:#}"))),
        };
        out.write_all(&reply?)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_holds_no_pipe_it_was_not_given() {
        let mut server = None;
        let alone = dv_core::process::leaves_pipes_alone(|| server = Some(Process::start(Command::new("/bin/sleep").arg("10"), What { backend: Backend::TypeScript, root: "/".into(), project: "/".into() }, None).unwrap()));
        drop(server);
        assert!(alone);
    }
}

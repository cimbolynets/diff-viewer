//! Each provider has a thread of its own and stays warm for a while. The compiler runs in another
//! process, a copy of `dv`: whatever a project's types do to it, the app goes on.

use crate::{Backend, Preparation, Provider, Request, Results, lsp::Lsp, typescript::TypeScript, typescript::jsc::RunLoop};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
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
}

/// What the compiler's process is sent.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Message<'a> {
    Query(Cow<'a, Request>),
    Prepare(Cow<'a, Preparation>, usize),
}

/// The threads, by what they run.
static THREADS: Mutex<Option<HashMap<String, mpsc::Sender<Job>>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static KEPT: AtomicBool = AtomicBool::new(false);
static GROUPS: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());

/// Taken when a lookup is asked for, before even its background work starts.
#[derive(Clone, Copy, PartialEq)]
pub struct Generation(u64);

impl Generation {
    pub fn current() -> Self {
        Self(GENERATION.load(SeqCst))
    }

    fn check(self) -> Result<()> {
        ensure!(self == Self::current(), "The lookup stopped");
        Ok(())
    }

    pub fn query(self, backend: Backend, req: Request) -> Result<Results> {
        let result = enqueue(self, backend, req)?;
        loop {
            let reply = result.recv_timeout(Duration::from_millis(50));
            self.check()?;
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
    let slot = match &backend {
        Backend::TypeScript => String::new(),
        Backend::Local(server) => server.language.clone(),
    };
    let (reply, result) = mpsc::channel();
    submit(generation, slot, Job::Query(Box::new(Query { backend, req, reply })))?;
    Ok(result)
}

/// Has the compiler read what will be asked about while the user reads the diff. Lookups go first,
/// also when it has begun.
pub fn prepare(what: Preparation) {
    let _ = submit(Generation::current(), String::new(), Job::Prepare(what));
}

/// Whether the app is in use: what it has started stays warm, however long nothing is looked up.
pub fn keep(in_use: bool) {
    KEPT.store(in_use, SeqCst);
}

fn submit(generation: Generation, slot: String, job: Job) -> Result<()> {
    let sent = {
        let mut threads = THREADS.lock().unwrap();
        generation.check()?;
        let jobs = threads.get_or_insert_default().entry(slot).or_insert_with(|| {
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || supervise(receive, generation));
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
    let through = GENERATION.fetch_add(1, SeqCst);
    *threads = None;
    move || {
        GROUPS.lock().unwrap().retain(|&(generation, pid)| {
            if generation <= through {
                kill_group(pid);
            }
            generation > through
        });
    }
}

/// The leader is reaped only after its group has been removed and signalled.
pub(crate) struct Process {
    pub child: Child,
    managed: bool,
}

impl Process {
    pub fn start(command: &mut Command, generation: Option<Generation>) -> Result<Self> {
        let mut groups = GROUPS.lock().unwrap();
        if let Some(g) = generation {
            g.check()?;
        }
        // A server runs till it is let go.
        let child = dv_core::process::own_descriptors_only(command).process_group(0).spawn()?;
        if let Some(g) = generation {
            groups.push((g.0, child.id()));
        }
        Ok(Self { child, managed: generation.is_some() })
    }
}

pub(crate) fn kill_group(pid: u32) {
    // SAFETY: the unreaped child is the leader of its own process group.
    unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
}

impl Drop for Process {
    fn drop(&mut self) {
        let pid = self.child.id();
        {
            let mut groups = GROUPS.lock().unwrap();
            if !self.managed {
                kill_group(pid);
            } else if let Some(i) = groups.iter().position(|&(_, p)| p == pid) {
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

fn supervise(jobs: mpsc::Receiver<Job>, generation: Generation) {
    let mut warm: Option<(Backend, Box<dyn Provider>)> = None;
    // What is left to prepare, and the part of it to go on with.
    let mut rest: Option<(Preparation, usize)> = None;
    loop {
        let mut next = None;
        // With something left to prepare, only what is there already is taken first.
        let wait = if rest.is_some() { Duration::ZERO } else { IDLE };
        let mut take = |job| match job {
            Job::Query(query) => {
                if let Some(old) = next.replace(query) {
                    let _ = old.reply.send(Err(anyhow::anyhow!("Replaced by a newer lookup")));
                }
            }
            Job::Prepare(what) => rest = Some((what, 0)),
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
                generation.check()?;
                let mut provider = provider(&mut warm, &backend, &req.root, generation)?;
                // One that fails isn't kept.
                let results = provider.query(&req)?;
                generation.check()?;
                warm = Some((backend, provider));
                Ok(results)
            };
            let _ = reply.send(run());
        } else if let Some((what, part)) = rest.take() {
            let mut run = || -> Result<bool> {
                generation.check()?;
                let mut provider = provider(&mut warm, &Backend::TypeScript, &what.root, generation)?;
                let more = provider.prepare(&what, part)?;
                generation.check()?;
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
        let mut process = Process::start(&mut command, Some(generation)).context("Can't start the compiler")?;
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
        let alone = dv_core::process::leaves_pipes_alone(|| server = Some(Process::start(Command::new("/bin/sleep").arg("10"), None).unwrap()));
        drop(server);
        assert!(alone);
    }
}

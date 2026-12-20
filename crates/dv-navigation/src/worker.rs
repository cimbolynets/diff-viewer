//! Each provider has a thread of its own and stays warm for a while. The compiler runs in another
//! process, a copy of `dv`: whatever a project's types do to it, the app goes on.

use crate::{Backend, Provider, Request, Results, lsp::Lsp, typescript::TypeScript};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

/// `dv`'s first argument when it is the compiler's process.
pub const WORKER_ARG: &str = "--dv-typescript-worker";
const IDLE: Duration = Duration::from_secs(5 * 60);
const TIMEOUT: Duration = Duration::from_secs(60);
type Reply = Result<Results, String>;

struct Job {
    backend: Backend,
    req: Request,
    reply: mpsc::Sender<Result<Results>>,
}

/// The threads, by what they run.
static THREADS: Mutex<Option<HashMap<String, mpsc::Sender<Job>>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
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
    let (reply, result) = mpsc::channel();
    let slot = match &backend {
        Backend::TypeScript => String::new(),
        Backend::Local(server) => server.language.clone(),
    };
    let job = Job { backend, req, reply };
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
    sent.ok().context("The lookup stopped")?;
    Ok(result)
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
        let child = command.process_group(0).spawn()?;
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

fn supervise(jobs: mpsc::Receiver<Job>, generation: Generation) {
    let mut warm: Option<(Backend, Box<dyn Provider>)> = None;
    loop {
        let mut job = match jobs.recv_timeout(IDLE) {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                warm = None;
                continue;
            }
        };
        while let Ok(newer) = jobs.try_recv() {
            let _ = job.reply.send(Err(anyhow::anyhow!("Replaced by a newer lookup")));
            job = newer;
        }
        let mut run = || -> Result<Results> {
            generation.check()?;
            let (backend, mut provider) = match warm.take() {
                Some(kept) if kept.0 == job.backend => kept,
                _ => match &job.backend {
                    Backend::TypeScript => (Backend::TypeScript, Box::new(Compiler::start(generation)?) as Box<dyn Provider>),
                    Backend::Local(server) => (job.backend.clone(), Box::new(Lsp::new(server.clone(), Some(generation))) as Box<dyn Provider>),
                },
            };
            // One that fails isn't kept.
            let results = provider.query(&job.req)?;
            generation.check()?;
            warm = Some((backend, provider));
            Ok(results)
        };
        let _ = job.reply.send(run());
    }
}

struct Compiler {
    _process: Process,
    input: ChildStdin,
    output: mpsc::Receiver<Reply>,
}

impl Compiler {
    fn start(generation: Generation) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg(WORKER_ARG).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut process = Process::start(&mut command, Some(generation)).context("Can't start the compiler")?;
        let input = process.child.stdin.take().unwrap();
        let reader = BufReader::new(process.child.stdout.take().unwrap());
        let (tx, output) = mpsc::channel();
        std::thread::spawn(move || {
            for reply in serde_json::Deserializer::from_reader(reader).into_iter::<Reply>() {
                let Ok(reply) = reply else { break };
                if tx.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Self { _process: process, input, output })
    }
}

impl Provider for Compiler {
    fn query(&mut self, req: &Request) -> Result<Results> {
        let mut message = serde_json::to_vec(req)?;
        message.push(b'\n');
        self.input.write_all(&message)?;
        match self.output.recv_timeout(TIMEOUT) {
            Ok(reply) => reply.map_err(anyhow::Error::msg),
            Err(mpsc::RecvTimeoutError::Timeout) => bail!("The compiler took too long"),
            Err(_) => bail!("The compiler stopped"),
        }
    }
}

/// What the compiler's process does: answers requests, one a line, until there are no more.
pub fn run_worker() -> Result<()> {
    let mut compiler = TypeScript::default();
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let req: Request = serde_json::from_str(&line?)?;
        Backend::TypeScript.validate(&req)?;
        let answer: Reply = compiler.query(&req).map_err(|e| format!("{e:#}"));
        serde_json::to_writer(&mut out, &answer)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

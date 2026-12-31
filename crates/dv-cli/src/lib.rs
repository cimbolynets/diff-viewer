//! Command line of the diff viewer: queries for agents (`dv info/files/diff/search`),
//! answering the user's review comments (`dv comments/reply/resolve/agents`) and opening the app
//! (`dv [PATH]`, `dv open`), which hands an [`OpenRequest`] to the running app over a
//! socket ([`ipc`]) or starts it. Nothing here writes to a repository: comments are in the
//! app's own folder.
//!
//! In the app's `main`: call [`dispatch`] first; on [`Invocation::Gui`], [`ipc::serve`] on
//! [`ipc::socket_path`] (on `AddrInUse` another app is up: [`ipc::send`] it the request and
//! exit), then show the request: its subject is [`request::subject`], its diff
//! [`Compare::resolve`]. `--json` shapes are in [`json`].

mod agents;
pub mod args;
mod commands;
mod comments;
pub mod help;
pub mod ink;
pub mod ipc;
pub mod json;
pub mod picture;
pub mod request;
mod start;

pub use request::{Compare, OpenRequest};
pub use start::{start, tell_command};

use args::Command;
use commands::Failure;
use ink::Ink;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Environment variable carrying the request (JSON) of an app started by `dv`.
pub const GUI_REQUEST_ENV: &str = "DV_GUI_REQUEST";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    /// Start the GUI in this process with this request.
    Gui(OpenRequest),
    /// Done; exit with this code.
    Exit(i32),
}

/// What [`run`] reads from the process besides the arguments.
#[derive(Clone, Debug)]
pub struct Env {
    /// `DV_GUI_REQUEST`.
    pub gui_request: Option<OsString>,
    pub stdin_is_terminal: bool,
    /// JSON is pretty-printed for a terminal.
    pub stdout_is_terminal: bool,
    /// The colours of the output, and those of errors.
    pub ink: Ink,
    pub err_ink: Ink,
    /// An icon was clicked, or the like: no shell started it.
    pub started_by_desktop: bool,
    pub cwd: PathBuf,
    /// Where the running app listens.
    pub socket: PathBuf,
    /// The app's folder, where comments are.
    pub state_dir: PathBuf,
    /// The agent this runs in, if it says so.
    pub agent: Option<String>,
    /// The program itself, without links to it.
    pub exe: PathBuf,
    /// What it is called in a shell ([`dv_platform::App`]).
    pub command: &'static str,
}

impl Env {
    pub fn current() -> Env {
        Env {
            gui_request: std::env::var_os(GUI_REQUEST_ENV).filter(|v| !v.is_empty()),
            stdin_is_terminal: io::stdin().is_terminal(),
            stdout_is_terminal: io::stdout().is_terminal(),
            ink: Ink::of(io::stdout().is_terminal()),
            err_ink: Ink::of(io::stderr().is_terminal()),
            started_by_desktop: dv_platform::this_process().started_by_desktop(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            socket: ipc::socket_path(),
            state_dir: ipc::state_dir(),
            agent: std::env::var_os("CLAUDECODE").filter(|v| !v.is_empty()).map(|_| "Claude".to_owned()),
            exe: std::env::current_exe().and_then(|p| p.canonicalize()).unwrap_or_default(),
            command: dv_platform::app().command,
        }
    }
}

/// What [`run`] decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Become the app with this request.
    Gui(OpenRequest),
    /// Done; exit with this code.
    Exit(i32),
    /// No app is running: start one, detached, with this request ([`gui_command`]).
    Spawn(OpenRequest),
    /// Become what updates the app ([`dv_platform::Updates`]).
    Update,
}

/// Parses the command line (args without `argv[0]`) and runs CLI commands. Returns Gui only
/// when this process should become the app.
///
/// Call it first in `main`, before any other thread exists: it removes `DV_GUI_REQUEST`
/// from the environment so the app's child processes don't inherit it.
pub fn dispatch(args: Vec<OsString>) -> Invocation {
    let env = Env::current();
    if std::env::var_os(GUI_REQUEST_ENV).is_some() {
        // SAFETY: `dispatch` runs first in `main`, before any other thread exists (see above),
        // so nothing reads the environment concurrently.
        unsafe { std::env::remove_var(GUI_REQUEST_ENV) };
        start::BY_COMMAND.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let mut err = io::stderr().lock();
    let outcome = {
        let mut out = io::BufWriter::new(io::stdout().lock());
        run(args, &env, &mut out, &mut err)
    };
    if matches!(outcome, Outcome::Gui(_) | Outcome::Spawn(_))
        && let Err(why) = dv_platform::this_process().check_display()
    {
        let _ = writeln!(err, "{}: cannot start the app: {why}", env.command);
        return Invocation::Exit(1);
    }
    match outcome {
        Outcome::Gui(req) => Invocation::Gui(req),
        Outcome::Exit(code) => Invocation::Exit(code),
        Outcome::Spawn(req) => match spawn_gui(&req) {
            Ok(()) => Invocation::Exit(0),
            Err(e) => {
                let _ = writeln!(err, "{}: cannot start the app: {e}", env.command);
                Invocation::Exit(1)
            }
        },
        Outcome::Update => {
            let _ = writeln!(err, "{}: not updated: {}", env.command, dv_platform::updates().run());
            Invocation::Exit(1)
        }
    }
}

/// [`dispatch`] without its side effects on the process: reads `env` instead of the real
/// environment, writes to `out`/`err`, and returns [`Outcome::Spawn`] and [`Outcome::Update`]
/// instead of starting the app or updating it.
pub fn run(args: Vec<OsString>, env: &Env, out: &mut dyn Write, err: &mut dyn Write) -> Outcome {
    let cmd = match args::parse(args, env) {
        Ok(cmd) => cmd,
        Err(e) => {
            let failure = match e.usage {
                Some(usage) => Failure::Usage(e.message, usage),
                None => Failure::Error(e.message),
            };
            return fail(err, env, failure);
        }
    };
    let done = match cmd {
        Command::Gui(req) => return Outcome::Gui(req),
        Command::Open(a) => return open(&a, env, err),
        Command::Help(of) => out.write_all(help::text(of, env.command, env.ink).as_bytes()).map_err(Failure::Io),
        Command::Version => writeln!(out, "{} {}", env.command, env!("CARGO_PKG_VERSION")).map_err(Failure::Io),
        Command::Info(a) => commands::info(&a, env, out),
        Command::Files(a) => commands::files(&a, env, out),
        Command::Diff(a) => commands::diff(&a, env, out),
        Command::Search(a) => commands::search(&a, env, out),
        Command::Log(a) => commands::log(&a, env, out),
        Command::Comments(a) => comments::list(&a, env, out),
        Command::Comment(a) => comments::comment(&a, env, out),
        Command::Reply(a) => comments::reply(&a, env, out),
        Command::Resolve(a) => comments::resolve(&a, env, out),
        Command::Agents(a) => agents::run(&a, env, out),
        Command::Update => match dv_platform::updates().check(&env.exe) {
            Ok(()) => return Outcome::Update,
            Err(why) => Err(Failure::Error(why)),
        },
    };
    match done.and_then(|()| out.flush().map_err(Failure::Io)) {
        Ok(()) => Outcome::Exit(0),
        Err(f) => fail(err, env, f),
    }
}

/// `dv open`: hand the request to the running app, or start one.
fn open(a: &args::OpenArgs, env: &Env, err: &mut dyn Write) -> Outcome {
    let req = match commands::open_request(a, env) {
        Ok(req) => req,
        Err(f) => return fail(err, env, f),
    };
    if a.foreground {
        return Outcome::Gui(req);
    }
    match ipc::send(&env.socket, &req) {
        Ok(true) => Outcome::Exit(0),
        Ok(false) => Outcome::Spawn(req),
        Err(e) => fail(err, env, Failure::Error(e.to_string())),
    }
}

/// Reports `f` on `err`; the exit code for it.
fn fail(err: &mut dyn Write, env: &Env, f: Failure) -> Outcome {
    let dv = env.err_ink.red(format!("{}:", env.command));
    // Write errors on stderr have nowhere to go.
    let code = match f {
        // The reader went away (`dv diff | head`): nothing more to do.
        Failure::Io(e) if e.kind() == io::ErrorKind::BrokenPipe => 0,
        Failure::Io(e) => {
            let _ = writeln!(err, "{dv} {e}");
            1
        }
        Failure::Error(msg) => {
            let _ = writeln!(err, "{dv} {msg}");
            1
        }
        Failure::Usage(msg, command) => {
            let help = env.err_ink.dim(format!("{} {} --help says more", env.command, command.name()));
            let _ = writeln!(err, "{dv} {msg}\nusage: {}\n{help}", command.usage(env.command));
            2
        }
    };
    Outcome::Exit(code)
}

/// The command that starts the app detached from this process: `exe` with no arguments,
/// the request in `DV_GUI_REQUEST`, no input or output but for [`start`], on its own, in `/`.
pub fn gui_command(exe: &Path, req: &OpenRequest) -> io::Result<std::process::Command> {
    let mut cmd = std::process::Command::new(exe);
    cmd.env(GUI_REQUEST_ENV, serde_json::to_string(req)?)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(if dv_platform::this_process().window_may_fail() { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::null());
    dv_platform::processes().detach(&mut cmd);
    Ok(cmd)
}

/// Starts the app detached, without waiting for its end.
fn spawn_gui(req: &OpenRequest) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    start(&mut gui_command(&exe, req)?).map(drop)
}

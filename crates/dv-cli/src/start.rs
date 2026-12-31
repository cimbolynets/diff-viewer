//! Starting the app from the command, which waits for its window where that may not open: the app tells
//! it in a line on its standard output.

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::Duration;

/// Where it takes longer than this, the window comes when it comes.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the line begins with: graphics drivers may write some of their own.
const OPEN: &str = "dv window: open";
const FAILED: &str = "dv window: failed ";

/// Whether this process is an app that the command started.
pub(crate) static BY_COMMAND: AtomicBool = AtomicBool::new(false);

/// To be called by the app once its window is open, or can't be opened, and why. Whether a command was
/// there to be told.
pub fn tell_command(window: Result<(), &str>) -> bool {
    if !BY_COMMAND.swap(false, Relaxed) {
        return false;
    }
    let mut out = io::stdout().lock();
    let told = match window {
        Ok(()) => writeln!(out, "{OPEN}"),
        Err(why) => writeln!(out, "{FAILED}{}", why.replace('\n', " ")),
    };
    let told = told.and_then(|()| out.flush()).is_ok();
    dv_platform::this_process().close_output();
    told
}

/// Starts the app by `cmd`, and waits for what it tells if its output is piped.
pub fn start(cmd: &mut Command) -> io::Result<Child> {
    let mut child = cmd.spawn()?;
    let Some(out) = child.stdout.take() else { return Ok(child) };
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        let lines = BufReader::new(out).lines().map_while(Result::ok);
        let window = lines.filter_map(|l| if l == OPEN { Some(Ok(())) } else { l.strip_prefix(FAILED).map(|why| Err(why.to_owned())) });
        tell.send({ window }.next()).ok();
    });
    match told.recv_timeout(PATIENCE) {
        Ok(Some(Err(why))) => Err(io::Error::other(why)),
        Ok(None) => Err(io::Error::other("it ended before it had a window")),
        Ok(Some(Ok(()))) | Err(_) => Ok(child),
    }
}

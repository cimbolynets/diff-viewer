//! LSP framing. Keep pipe I/O off the thread enforcing the request deadline.
use crate::{Failure, Generation, worker::{Process, What}};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_BODY: usize = 8 * 1024 * 1024;
/// The last lines of its log that are kept, to tell what went wrong.
const LAST_WORDS: usize = 5;
/// Of a longer line, its end: that is where the reason is.
const LAST_WORDS_WIDTH: usize = 160;
/// What a server that stopped said may still be read.
const LAST_WORDS_WAIT: Duration = Duration::from_millis(200);

fn read_message(input: &mut impl BufRead) -> Result<Value> {
    let mut size = None;
    let mut headers = input.take(8192);
    loop {
        let mut line = String::new();
        ensure!(headers.read_line(&mut line)? > 0, "The language server stopped");
        if line == "\r\n" || line == "\n" {
            break;
        }
        let (key, value) = line.split_once(':').context("Invalid language server header")?;
        if key.eq_ignore_ascii_case("Content-Length") {
            ensure!(size.is_none(), "Repeated Content-Length");
            size = Some(value.trim().parse::<usize>()?);
        }
    }
    let size = size.context("Missing Content-Length")?;
    ensure!(size <= MAX_BODY, "Language server reply too large");
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Keeps the last lines of `input` in `log`, of each no more than is shown, however long it is.
fn keep_last(mut input: impl Read, log: &Mutex<Vec<String>>) {
    /// Bytes of a line's end: a character has four at most.
    const KEPT: usize = 4 * LAST_WORDS_WIDTH;
    let keep = |line: &[u8], cut: bool| {
        let line = String::from_utf8_lossy(line);
        let line = line.trim_end();
        if line.is_empty() {
            return;
        }
        let skipped = line.chars().count().saturating_sub(LAST_WORDS_WIDTH);
        let end: String = line.chars().skip(skipped).map(|c| if c.is_control() { ' ' } else { c }).collect();
        let mut log = log.lock().unwrap();
        if log.len() == LAST_WORDS {
            log.remove(0);
        }
        log.push(if cut || skipped > 0 { format!("…{end}") } else { end });
    };
    let (mut chunk, mut line, mut cut) = ([0; 4096], Vec::new(), false);
    loop {
        let n = match input.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for part in chunk[..n].split_inclusive(|&b| b == b'\n') {
            line.extend_from_slice(part);
            if part.ends_with(b"\n") {
                keep(&line, cut);
                (line, cut) = (Vec::new(), false);
            } else if line.len() > 2 * KEPT {
                line.drain(..line.len() - KEPT);
                cut = true;
            }
        }
    }
    keep(&line, cut);
}

pub(super) struct Wire {
    process: Process,
    send: SyncSender<Value>,
    receive: Receiver<Result<Value>>,
    /// What it wrote last, beside its messages; and whether there is no more of that to come, which
    /// nothing is sent for.
    log: Arc<Mutex<Vec<String>>>,
    log_ends: Receiver<()>,
    id: u64,
}

impl Wire {
    pub fn start(program: &Path, args: &[String], what: What, path: &OsStr, generation: Option<Generation>) -> Result<Self> {
        let mut command = Command::new(program);
        command.args(args).current_dir(&what.project).env("PATH", path)
            .env("GOTOOLCHAIN", "local")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut process = Process::start(&mut command, what, generation).with_context(|| format!("Cannot start {}", program.display()))?;
        let pid = process.child.id();
        let log = Arc::new(Mutex::new(Vec::new()));
        let stderr = process.child.stderr.take().unwrap();
        let (open, log_ends) = mpsc::channel::<()>();
        let last = log.clone();
        std::thread::spawn(move || {
            let _open = open;
            keep_last(stderr, &last);
        });
        let mut stdin = process.child.stdin.take().unwrap();
        let mut stdout = BufReader::new(process.child.stdout.take().unwrap());
        let (send, to_server) = mpsc::sync_channel::<Value>(16);
        let (from_server, receive) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            for message in to_server {
                let bytes = message.to_string();
                if write!(stdin, "Content-Length: {}\r\n\r\n{}", bytes.len(), bytes).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            loop {
            let message = read_message(&mut stdout);
            // Notifications can arrive long after a query.
            if let Ok(v) = &message
                && v.get("id").is_none()
                && v["method"] != "experimental/serverStatus"
            {
                if v["method"] == "$/progress" {
                    super::note_progress(pid, &v["params"]);
                }
                continue;
            }
            let failed = message.is_err();
            if from_server.send(message).is_err() || failed {
                break;
            }
            }
        });
        Ok(Self { process, send, receive, log, log_ends, id: 0 })
    }

    pub fn pid(&self) -> u32 {
        self.process.child.id()
    }

    pub fn send(&self, message: Value) -> Result<()> {
        self.send.try_send(message).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => anyhow::anyhow!("The language server doesn't respond"),
            mpsc::TrySendError::Disconnected(_) => self.failed("The language server stopped".to_owned()),
        })
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<u64> {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0", "id":self.id, "method":method, "params":params}))?;
        Ok(self.id)
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<()> {
        self.send(json!({"jsonrpc":"2.0", "method":method, "params":params}))
    }

    /// It won't go on, for `why`: with what it said last.
    fn failed(&self, why: String) -> anyhow::Error {
        let _ = self.log_ends.recv_timeout(LAST_WORDS_WAIT);
        Failure { why, said: self.last_words() }.into()
    }

    pub fn last_words(&self) -> Option<String> {
        let last = self.log.lock().unwrap();
        (!last.is_empty()).then(|| last.join("\n"))
    }

    /// Its next message, unless there is none by then. Once that is over, none that is there either: a
    /// server can always have something to say.
    pub fn receive(&self, deadline: Instant) -> Result<Option<Value>> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        match self.receive.recv_timeout(left) {
            Ok(message) => message.map(Some).map_err(|e| self.failed(format!("{e:#}"))),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(self.failed("The language server stopped".to_owned())),
        }
    }

    pub fn wait_for_close(&mut self, deadline: Instant) {
        // Wait for EOF without reaping the leader.
        let left = || Some(deadline.saturating_duration_since(Instant::now())).filter(|left| !left.is_zero());
        while left().is_some_and(|left| self.receive.recv_timeout(left).is_ok_and(|m| m.is_ok())) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_lines_are_kept_and_of_a_long_one_its_end() {
        let said = |text: &str| {
            let log = Mutex::new(Vec::new());
            keep_last(text.as_bytes(), &log);
            log.into_inner().unwrap()
        };
        assert_eq!(said("one\n\n two\tx \nthree"), ["one", " two x", "three"]);
        assert_eq!(said("1\n2\n3\n4\n5\n6\n"), ["2", "3", "4", "5", "6"]);
        let end = "é".repeat(LAST_WORDS_WIDTH);
        assert_eq!(said(&format!("{}{end}\nshort\n", "x".repeat(1 << 20))), [format!("…{end}"), "short".to_owned()]);
        assert_eq!(said(&end), [end]);
    }
}

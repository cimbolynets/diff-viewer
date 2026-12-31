//! LSP framing. Keep pipe I/O off the thread enforcing the request deadline.
use crate::{Generation, worker::{Process, What}};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Instant;

const MAX_BODY: usize = 8 * 1024 * 1024;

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

pub(super) struct Wire {
    process: Process,
    send: SyncSender<Value>,
    receive: Receiver<Result<Value>>,
    id: u64,
}

impl Wire {
    pub fn start(program: &Path, args: &[String], what: What, path: &OsStr, generation: Option<Generation>) -> Result<Self> {
        let mut command = Command::new(program);
        command.args(args).current_dir(&what.project).env("PATH", path)
            .env("GOTOOLCHAIN", "local")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut process = Process::start(&mut command, what, generation).with_context(|| format!("Cannot start {}", program.display()))?;
        let pid = process.child.id();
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
            let mut titles = Default::default();
            loop {
            let message = read_message(&mut stdout);
            // Notifications can arrive long after a query.
            if let Ok(v) = &message
                && v.get("id").is_none()
                && v["method"] != "experimental/serverStatus"
            {
                if v["method"] == "$/progress" {
                    super::note_progress(pid, &v["params"], &mut titles);
                }
                continue;
            }
            let failed = message.is_err();
            if from_server.send(message).is_err() || failed {
                break;
            }
            }
        });
        Ok(Self { process, send, receive, id: 0 })
    }

    pub fn pid(&self) -> u32 {
        self.process.child.id()
    }

    pub fn send(&self, message: Value) -> Result<()> {
        self.send.try_send(message).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => anyhow::anyhow!("The language server doesn't respond"),
            mpsc::TrySendError::Disconnected(_) => anyhow::anyhow!("The language server stopped"),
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

    pub fn receive(&self, deadline: Instant) -> Result<Value> {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else { bail!("The language server took too long") };
        self.receive.recv_timeout(left).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => anyhow::anyhow!("The language server took too long"),
            mpsc::RecvTimeoutError::Disconnected => anyhow::anyhow!("The language server stopped"),
        })?
    }

    pub fn wait_for_close(&mut self, deadline: Instant) {
        // Wait for EOF without reaping the leader.
        while self.receive(deadline).is_ok() {}
    }
}

//! Talking to the running app over a socket ([`dv_platform::Channel`]): handing it an [`OpenRequest`], or telling
//! it that a repository's review comments or the agents changed.
//!
//! Protocol: the client connects, writes one JSON line `{"version": 1, "open":
//! OpenRequest}`, `{"version": 1, "comments": REPOSITORY}` or `{"version": 1, "agents": {}}`
//! and reads one JSON line back:
//! `{"ok": true}` or `{"ok": false, "error": "..."}`. One request per connection. A request
//! with another `version` gets an error reply naming both versions.

use crate::request::OpenRequest;
use dv_platform::{Connection, Environment, Listener, channel, folders};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Version of the line protocol; bumped on any incompatible change.
pub const PROTOCOL_VERSION: u32 = 1;

/// How long [`send`] waits for the app to take and answer a request.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// Environment variable that overrides [`socket_path`].
pub const SOCKET_ENV: &str = "DV_SOCKET";

/// Longest request or reply line read.
const MAX_LINE: u64 = 1 << 20;

/// How long the server waits for a connected client's request line.
const SERVER_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// The app's state directory when not the usual one (the app keeps its socket there too).
pub const STATE_DIR_ENV: &str = "DV_STATE_DIR";

/// The app's state directory: `$DV_STATE_DIR`, or the system's for it.
pub fn state_dir() -> PathBuf {
    state_dir_from(std::env::var_os(STATE_DIR_ENV).map(PathBuf::from), &Environment::current())
}

/// Where what the app can make again is kept, unless it is with its state.
pub fn caches_dir() -> PathBuf {
    folders().caches(&Environment::current())
}

/// [`state_dir`] for the given `$DV_STATE_DIR` (an empty one counts as unset) and environment.
fn state_dir_from(state_dir: Option<PathBuf>, env: &Environment) -> PathBuf {
    state_dir.filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| folders().state(env))
}

/// `$DV_SOCKET`, else `dv.sock` in the app's [`state_dir`]. The app listens where this says.
pub fn socket_path() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    socket_path_from(var(SOCKET_ENV), var(STATE_DIR_ENV), &Environment::current())
}

/// [`socket_path`] for the given `$DV_SOCKET`, `$DV_STATE_DIR` (empty ones count as unset) and
/// environment.
pub fn socket_path_from(dv_socket: Option<PathBuf>, state_dir: Option<PathBuf>, env: &Environment) -> PathBuf {
    match dv_socket.filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => p,
        None => state_dir_from(state_dir, env).join("dv.sock"),
    }
}

/// What the app is asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    Open(OpenRequest),
    /// The review comments of this repository (its common git directory) changed.
    Comments(PathBuf),
    /// The registered agents changed.
    Agents {},
}

#[derive(Serialize)]
struct RequestLine<'a> {
    version: u32,
    #[serde(flatten)]
    request: &'a Request,
}

#[derive(Serialize, Deserialize, Debug)]
struct Reply {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn check_length(path: &Path) -> io::Result<()> {
    let (len, most) = (path.as_os_str().len(), channel().longest_path());
    if len > most {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!(
                "socket path too long ({len} bytes, at most {most}): {}; set {SOCKET_ENV} to a shorter one",
                path.display()
            ),
        ));
    }
    Ok(())
}

/// Hands `req` to a running app. Ok(true) = delivered and accepted; Ok(false) = no app
/// listening (including a stale socket file). Short timeouts; never hangs. An app that
/// rejects the request (e.g. another protocol version) is an error with its message.
pub fn send(path: &Path, req: &OpenRequest) -> io::Result<bool> {
    send_timeout(path, &Request::Open(req.clone()), SEND_TIMEOUT)
}

/// Sends `req` to a running app as [`send`] does, waiting at most `timeout` for the reply.
pub fn send_timeout(path: &Path, req: &Request, timeout: Duration) -> io::Result<bool> {
    check_length(path)?;
    let mut stream = match channel().connect(path) {
        Ok(s) => s,
        // No socket file, or nobody listening on it.
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => return Ok(false),
        Err(e) => return Err(io::Error::new(e.kind(), format!("cannot reach the app at {}: {e}", path.display()))),
    };
    // A zero timeout is "no timeout" to the socket options.
    let timeout = timeout.max(Duration::from_millis(1));
    let deadline = Instant::now() + timeout;
    let mut line = serde_json::to_vec(&RequestLine { version: PROTOCOL_VERSION, request: req })?;
    line.push(b'\n');
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(&line).map_err(|e| timed_out(e, timeout))?;
    let reply = read_line_until(&mut *stream, deadline).map_err(|e| timed_out(e, timeout))?;
    if reply.is_empty() {
        return Err(io::Error::new(ErrorKind::UnexpectedEof, "the app closed the connection without answering"));
    }
    let reply: Reply = serde_json::from_slice(&reply)
        .map_err(|e| io::Error::new(ErrorKind::InvalidData, format!("unreadable answer from the app: {e}")))?;
    match reply {
        Reply { ok: true, .. } => Ok(true),
        Reply { error, .. } => Err(io::Error::other(error.unwrap_or_else(|| "the app rejected the request".into()))),
    }
}

/// A read or write timeout as `TimedOut` with a message for the user.
fn timed_out(e: io::Error, timeout: Duration) -> io::Error {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => {
            io::Error::new(ErrorKind::TimedOut, format!("the app did not answer within {timeout:?}"))
        }
        _ => e,
    }
}

/// Reads up to the first newline (not included) or EOF, failing at `deadline`.
fn read_line_until(stream: &mut dyn Connection, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        let n = match stream.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(line);
        }
        if let Some(i) = buf[..n].iter().position(|&b| b == b'\n') {
            line.extend_from_slice(&buf[..i]);
            return Ok(line);
        }
        line.extend_from_slice(&buf[..n]);
        if line.len() as u64 > MAX_LINE {
            return Err(io::Error::new(ErrorKind::InvalidData, "answer from the app is too long"));
        }
    }
}

type Handler = dyn Fn(Request) -> Result<(), String> + Send + Sync;

/// A listening socket; see [`serve`].
pub struct Server {
    path: PathBuf,
    /// Dropping it ends the thread.
    listening: Option<Box<dyn Send + Sync>>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.listening.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Listens on `path` (creating its directory; replacing a stale socket; failing with
/// ErrorKind::AddrInUse if another live server answers) and calls `on_request` on a
/// background thread for each request. Dropping the Server stops listening and removes the
/// socket file.
pub fn serve(
    path: &Path,
    on_request: impl Fn(Request) -> Result<(), String> + Send + Sync + 'static,
) -> io::Result<Server> {
    check_length(path)?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        dv_platform::files().create_private_folders(dir)?;
    }
    let (listener, listening) = channel().listen(path)?;
    let handler: Arc<Handler> = Arc::new(on_request);
    let thread = std::thread::Builder::new().name("dv-ipc".into()).spawn(move || answer_all(&*listener, &handler))?;
    Ok(Server { path: path.to_owned(), listening: Some(listening), thread: Some(thread) })
}

/// Handles each connection on a thread of its own, until `listener` stops.
fn answer_all(listener: &dyn Listener, handler: &Arc<Handler>) {
    while let Some(connection) = listener.accept() {
        let handler = handler.clone();
        let spawned = std::thread::Builder::new().name("dv-ipc-conn".into()).spawn(move || handle(connection, &*handler));
        if spawned.is_err() {
            // Out of threads: the client sees the connection close.
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Reads one request line from `stream` and answers it.
fn handle(mut stream: Box<dyn Connection>, handler: &Handler) {
    let _ = stream.set_read_timeout(Some(SERVER_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SERVER_READ_TIMEOUT));
    let mut line = Vec::new();
    if BufReader::new((&mut *stream).take(MAX_LINE + 1)).read_until(b'\n', &mut line).is_err() {
        return;
    }
    if line.iter().all(u8::is_ascii_whitespace) {
        // Connected and left without asking (e.g. a liveness check).
        return;
    }
    let reply = if line.len() as u64 > MAX_LINE {
        Reply { ok: false, error: Some("request too long".into()) }
    } else {
        answer(&line, handler)
    };
    let mut out = serde_json::to_vec(&reply).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    out.push(b'\n');
    let _ = stream.write_all(&out);
}

fn answer(line: &[u8], handler: &Handler) -> Reply {
    let fail = |e: String| Reply { ok: false, error: Some(e) };
    let value: serde_json::Value = match serde_json::from_slice(line) {
        Ok(v) => v,
        Err(e) => return fail(format!("malformed request: {e}")),
    };
    match value.get("version").map(|v| v.as_u64()) {
        Some(Some(v)) if v == u64::from(PROTOCOL_VERSION) => {}
        Some(Some(v)) => {
            return fail(format!(
                "{0} speaks protocol version {v}, the running app {PROTOCOL_VERSION}: restart the app or use its {0}",
                dv_platform::app().command
            ));
        }
        _ => return fail("malformed request: no protocol version".into()),
    }
    let req = if let Some(open) = value.get("open") {
        OpenRequest::deserialize(open).map(Request::Open)
    } else if let Some(repo) = value.get("comments") {
        PathBuf::deserialize(repo).map(Request::Comments)
    } else if value.get("agents").is_some() {
        Ok(Request::Agents {})
    } else {
        return fail("malformed request: nothing to open".into());
    };
    let req = match req {
        Ok(r) => r,
        Err(e) => return fail(format!("malformed request: {e}")),
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(req))) {
        Ok(Ok(())) => Reply { ok: true, error: None },
        Ok(Err(e)) => fail(e),
        Err(_) => fail("the app failed to handle the request".into()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    #[test]
    fn an_answer_is_read_after_the_other_end_closed() {
        let (mut here, mut there) = UnixStream::pair().unwrap();
        there.write_all(b"{\"ok\":true}\n").unwrap();
        drop(there);
        assert_eq!(read_line_until(&mut here, Instant::now() + Duration::from_secs(5)).unwrap(), b"{\"ok\":true}");
    }
}

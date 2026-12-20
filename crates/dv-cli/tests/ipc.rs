use dv_cli::OpenRequest;
use dv_cli::ipc::{self, PROTOCOL_VERSION, Request};
use dv_cli::request::Compare;
use dv_core::compare::Preset;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Dir {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn dir() -> Dir {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().canonicalize().unwrap();
    Dir { _dir: d, path }
}

type Seen = Arc<Mutex<Vec<OpenRequest>>>;

/// A server that records what it is asked to open.
fn recording(path: &Path) -> (ipc::Server, Seen) {
    let seen: Seen = Arc::default();
    let s = seen.clone();
    let server = ipc::serve(path, move |r| {
        s.lock().unwrap().push(opened(r));
        Ok(())
    })
    .unwrap();
    (server, seen)
}

fn opened(r: Request) -> OpenRequest {
    match r {
        Request::Open(o) => o,
        other => panic!("not an open request: {other:?}"),
    }
}

fn request() -> OpenRequest {
    OpenRequest {
        path: Some("/repo/with space".into()),
        branch: Some("feat/x".into()),
        compare: Compare::Preset { preset: Preset::RemoteBase, direct: true, wip: false, swapped: false },
        file: Some("src/é.rs".into()),
        line: Some(42),
        new_tab: true,
    }
}

/// Sends a raw line and returns the reply line.
fn raw(path: &Path, line: &str) -> serde_json::Value {
    let mut s = UnixStream::connect(path).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply).unwrap();
    assert!(reply.ends_with('\n'), "{reply:?}");
    serde_json::from_str(&reply).unwrap()
}

#[test]
fn round_trip() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let (server, seen) = recording(&sock);
    assert_eq!(server.path(), sock);
    assert!(ipc::send(&sock, &request()).unwrap());
    assert!(ipc::send(&sock, &OpenRequest::default()).unwrap());
    assert_eq!(*seen.lock().unwrap(), vec![request(), OpenRequest::default()]);
}

#[test]
fn serve_creates_the_directory() {
    let d = dir();
    let sock = d.path.join("App Support/dv/dv.sock");
    let (_server, _) = recording(&sock);
    assert!(ipc::send(&sock, &request()).unwrap());
}

#[test]
fn no_server_is_not_an_error() {
    let d = dir();
    assert!(!ipc::send(&d.path.join("dv.sock"), &request()).unwrap());
    assert!(!ipc::send(&d.path.join("missing/dir/dv.sock"), &request()).unwrap());
}

#[test]
fn stale_socket_file() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    // A server that died without cleaning up leaves its socket file behind.
    drop(UnixListener::bind(&sock).unwrap());
    assert!(sock.exists());
    assert!(!ipc::send(&sock, &request()).unwrap());
    let (_server, seen) = recording(&sock);
    assert!(ipc::send(&sock, &request()).unwrap());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn a_file_that_is_not_a_socket_is_left_alone() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    std::fs::write(&sock, "mine").unwrap();
    assert!(ipc::serve(&sock, |_| Ok(())).is_err());
    assert_eq!(std::fs::read_to_string(&sock).unwrap(), "mine");
}

#[test]
fn second_server_on_a_live_socket() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let (_first, seen) = recording(&sock);
    let err = ipc::serve(&sock, |_| Ok(())).err().expect("second serve must fail");
    assert_eq!(err.kind(), ErrorKind::AddrInUse);
    // The first one still works.
    assert!(ipc::send(&sock, &request()).unwrap());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn dropping_the_server_removes_the_socket() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let (server, _) = recording(&sock);
    assert!(sock.exists());
    let t = Instant::now();
    drop(server);
    assert!(t.elapsed() < Duration::from_secs(1), "drop took {:?}", t.elapsed());
    assert!(!sock.exists());
    assert!(!ipc::send(&sock, &request()).unwrap());
    // And the path can be served again.
    let (_again, _) = recording(&sock);
    assert!(ipc::send(&sock, &request()).unwrap());
}

#[test]
fn bad_requests_get_an_error_reply_and_the_server_keeps_running() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let (_server, seen) = recording(&sock);
    let r = raw(&sock, "not json\n");
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("malformed"), "{r}");
    let r = raw(&sock, "{\"open\": {}}\n");
    assert_eq!(r["ok"], false);
    let r = raw(&sock, "{\"version\": 1, \"open\": {\"line\": \"x\"}}\n");
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("malformed"), "{r}");
    let r = raw(&sock, "{\"version\": 999, \"open\": {}}\n");
    assert_eq!(r["ok"], false);
    let e = r["error"].as_str().unwrap();
    assert!(e.contains("999") && e.contains(&PROTOCOL_VERSION.to_string()), "{e}");
    assert!(seen.lock().unwrap().is_empty());
    let r = raw(&sock, &format!("{{\"version\": {PROTOCOL_VERSION}, \"open\": {{\"line\": 5}}}}\n"));
    assert_eq!(r, serde_json::json!({"ok": true}));
    assert_eq!(*seen.lock().unwrap(), vec![OpenRequest { line: Some(5), ..Default::default() }]);
    // A client that connects and leaves doesn't disturb it either.
    drop(UnixStream::connect(&sock).unwrap());
    assert!(ipc::send(&sock, &request()).unwrap());
}

#[test]
fn rejected_requests_are_errors_with_the_apps_message() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let _server = ipc::serve(&sock, |r| if opened(r).new_tab { Err("no tabs today".into()) } else { Ok(()) }).unwrap();
    let e = ipc::send(&sock, &request()).unwrap_err();
    assert!(e.to_string().contains("no tabs today"), "{e}");
    assert!(ipc::send(&sock, &OpenRequest::default()).unwrap());
}

#[test]
fn a_panicking_handler_does_not_take_the_server_down() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let _server = ipc::serve(&sock, |r| if opened(r).new_tab { panic!("boom") } else { Ok(()) }).unwrap();
    assert!(ipc::send(&sock, &request()).is_err());
    assert!(ipc::send(&sock, &OpenRequest::default()).unwrap());
}

#[test]
fn comments_changed_is_a_request_of_its_own() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let seen: Arc<Mutex<Vec<Request>>> = Arc::default();
    let s = seen.clone();
    let _server = ipc::serve(&sock, move |r| {
        s.lock().unwrap().push(r);
        Ok(())
    })
    .unwrap();
    let changed = Request::Comments("/repo/with space/.git".into());
    assert!(ipc::send_timeout(&sock, &changed, Duration::from_secs(1)).unwrap());
    assert_eq!(raw(&sock, "{\"version\":1,\"comments\":\"/x\"}\n")["ok"], true);
    assert_eq!(*seen.lock().unwrap(), [changed, Request::Comments("/x".into())]);
}

#[test]
fn send_times_out_on_a_server_that_does_not_answer() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    // Listening but never accepting: connect and write succeed, the reply never comes.
    let _silent = UnixListener::bind(&sock).unwrap();
    let t = Instant::now();
    let e = ipc::send_timeout(&sock, &Request::Open(request()), Duration::from_millis(200)).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::TimedOut, "{e}");
    assert!(t.elapsed() < Duration::from_secs(2), "took {:?}", t.elapsed());

    // Accepting and reading, but never answering.
    let sock2 = d.path.join("dv2.sock");
    let listener = UnixListener::bind(&sock2).unwrap();
    let held = std::thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        std::thread::sleep(Duration::from_millis(800));
        drop(s);
    });
    let t = Instant::now();
    let e = ipc::send_timeout(&sock2, &Request::Open(request()), Duration::from_millis(200)).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::TimedOut, "{e}");
    assert!(t.elapsed() < Duration::from_secs(1), "took {:?}", t.elapsed());
    held.join().unwrap();
}

#[test]
fn closing_without_a_reply_is_an_error() {
    let d = dir();
    let sock = d.path.join("dv.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let t = std::thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&s).read_line(&mut line).unwrap();
    });
    let e = ipc::send(&sock, &request()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::UnexpectedEof, "{e}");
    t.join().unwrap();
}

#[test]
fn socket_paths_over_the_macos_limit_fail_clearly() {
    let long = PathBuf::from(format!("/tmp/{}/dv.sock", "d".repeat(100)));
    let e = ipc::send(&long, &request()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
    assert!(e.to_string().contains("too long"), "{e}");
    let e = ipc::serve(&long, |_| Ok(())).err().unwrap();
    assert!(e.to_string().contains("too long"), "{e}");
}

#[test]
fn socket_path_location() {
    let home = Some(PathBuf::from("/Users/u"));
    assert_eq!(
        ipc::socket_path_from(None, None, home.clone()),
        PathBuf::from("/Users/u/Library/Application Support/Diff Viewer/dv.sock")
    );
    assert_eq!(ipc::socket_path_from(Some("/tmp/x.sock".into()), None, home.clone()), PathBuf::from("/tmp/x.sock"));
    assert_eq!(
        ipc::socket_path_from(Some(PathBuf::new()), None, home.clone()),
        PathBuf::from("/Users/u/Library/Application Support/Diff Viewer/dv.sock")
    );
    // With the app's state elsewhere (`DV_STATE_DIR`), its socket is there too.
    assert_eq!(ipc::socket_path_from(None, Some("/tmp/state".into()), home.clone()), PathBuf::from("/tmp/state/dv.sock"));
    assert_eq!(ipc::socket_path_from(Some("/tmp/x.sock".into()), Some("/tmp/state".into()), home), PathBuf::from("/tmp/x.sock"));
    assert!(ipc::socket_path().ends_with("dv.sock") || std::env::var_os(ipc::SOCKET_ENV).is_some());
}

//! What [`dv_platform::Channel`] promises.

use dv_platform::{Connection, channel};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::PathBuf;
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

fn says_nobody(e: std::io::Result<Box<dyn Connection>>) -> bool {
    e.is_err_and(|e| matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused))
}

#[test]
fn both_ends_hear_each_other_until_it_stops() {
    let d = dir();
    let path = d.path.join("dv.sock");
    assert!(says_nobody(channel().connect(&path)));
    let (listener, stop) = channel().listen(&path).unwrap();
    let served = std::thread::spawn(move || {
        let mut heard = Vec::new();
        while let Some(mut c) = listener.accept() {
            let mut line = String::new();
            BufReader::new(&mut *c).read_line(&mut line).unwrap();
            c.write_all(line.to_uppercase().as_bytes()).unwrap();
            heard.push(line);
        }
        heard
    });
    for line in ["one\n", "two\n"] {
        let mut c = channel().connect(&path).unwrap();
        c.write_all(line.as_bytes()).unwrap();
        let mut answer = String::new();
        c.read_to_string(&mut answer).unwrap();
        assert_eq!(answer, line.to_uppercase());
    }
    drop(stop);
    assert_eq!(served.join().unwrap(), ["one\n", "two\n"]);
    assert!(says_nobody(channel().connect(&path)));
}

#[test]
fn only_one_listens_at_a_place() {
    let d = dir();
    let path = d.path.join("dv.sock");
    let first = channel().listen(&path).unwrap();
    assert_eq!(channel().listen(&path).err().unwrap().kind(), ErrorKind::AddrInUse);
    drop(first);
    channel().listen(&path).unwrap();
}

#[test]
fn an_answer_is_not_waited_for_longer_than_told() {
    let d = dir();
    let path = d.path.join("dv.sock");
    let (_listener, _stop) = channel().listen(&path).unwrap();
    let mut c = channel().connect(&path).unwrap();
    c.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    c.set_write_timeout(Some(Duration::from_millis(100))).unwrap();
    let begun = Instant::now();
    let e = c.read(&mut [0; 8]).unwrap_err();
    assert!(matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{e:?}");
    assert!(begun.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_longest_path_works() {
    let d = dir();
    let room = channel().longest_path() - d.path.as_os_str().len() - 1;
    let path = d.path.join("s".repeat(room.min(200)));
    let _listening = channel().listen(&path).unwrap();
    channel().connect(&path).unwrap();
}

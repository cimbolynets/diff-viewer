//! Being asked to end, in a process of its own: only one part of it can listen.

use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn it_is_told_when_the_system_asks_it_to_end() {
    let (tell, told) = mpsc::channel();
    dv_platform::this_process().when_asked_to_end(Box::new(move || tell.send(()).unwrap())).unwrap();
    assert!(told.recv_timeout(Duration::from_millis(50)).is_err(), "not yet");
    assert!(Command::new("kill").arg(std::process::id().to_string()).status().unwrap().success());
    told.recv_timeout(Duration::from_secs(5)).unwrap();
}

//! What [`dv_platform::Processes`] and [`dv_platform::ThisProcess`] promise.

use dv_platform::{processes, this_process};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

/// Prints a line and then goes on, in a process of its own, for a minute.
fn with_a_helper() -> Command {
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("cmd");
        cmd.args(["/c", "echo started& ping -n 60 127.0.0.1"]);
    } else {
        cmd = Command::new("sh");
        cmd.args(["-c", "sleep 60 & echo started; wait"]);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    cmd
}

#[test]
fn a_tree_ends_with_all_that_it_started() {
    let (mut child, tree) = processes().start_tree(&mut with_a_helper()).unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "started");
    let own = tree.memory().unwrap();
    assert!((1 << 16..1 << 30).contains(&own), "{own}");
    let begun = std::time::Instant::now();
    tree.end();
    assert!(!child.wait().unwrap().success());
    // The helper has the output too: it ends once that is gone as well.
    out.read_to_end(&mut Vec::new()).unwrap();
    // Until the system has cleared the helper away.
    while tree.memory().is_some() {
        assert!(begun.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(begun.elapsed().as_secs() < 20);
}

#[cfg(unix)]
#[test]
fn a_process_keeps_nothing_open_that_it_was_not_given() {
    let mut child = None;
    let alone = dv_platform::testing::leaves_pipes_alone(|| {
        child = Some(processes().own_descriptors_only(Command::new("sleep").arg("10")).spawn().unwrap());
    });
    let mut child = child.unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(alone);
}

#[test]
fn this_process_knows_the_time_and_what_it_used() {
    let [year, month, day, hour, minute, second] = this_process().local_time();
    assert!(year >= 2026 && (1..=12).contains(&month) && (1..=31).contains(&day));
    assert!((0..24).contains(&hour) && (0..60).contains(&minute) && (0..=60).contains(&second));
    let used = this_process().usage();
    assert!((1 << 20..1 << 34).contains(&used.peak_memory), "{used:?}");
    assert!(used.user >= 0. && used.system >= 0.);
}

/// Each thread that reads a diff allocates much for it, and a small part of that stays.
#[cfg(target_os = "linux")]
#[test]
fn what_many_threads_free_goes_back_to_the_system() {
    const PIECES: usize = 1 << 14;
    let memory = || {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find_map(|l| l.strip_prefix("RssAnon:")).unwrap();
        line.trim().trim_end_matches(" kB").parse::<usize>().unwrap() << 10
    };
    let all = std::sync::Barrier::new(33);
    std::thread::scope(|s| {
        for _ in 0..32 {
            s.spawn(|| {
                let pieces: Vec<Box<[u8; 512]>> = (0..PIECES).map(|i| Box::new([i as u8; 512])).collect();
                all.wait();
                all.wait();
                let kept: Vec<_> = pieces.into_iter().step_by(1024).collect();
                all.wait();
                all.wait();
                drop(kept);
            });
        }
        all.wait();
        let most = memory();
        all.wait();
        all.wait();
        let begun = std::time::Instant::now();
        while memory() > most / 2 && begun.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let left = memory();
        all.wait();
        assert!(most > 32 * PIECES * 512 && left <= most / 2, "{} MB of {} MB are left", left >> 20, most >> 20);
    });
}

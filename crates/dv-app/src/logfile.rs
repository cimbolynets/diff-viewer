//! Where the app's error output goes when nobody would see it (started from the Dock, the Finder
//! or by `dv`): `dv.log` in its folder, begun again past [`KEPT`] bytes, the one before kept as
//! `dv.log.1`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub const NAME: &str = "dv.log";
/// How big it grows before it is begun again.
const KEPT: u64 = 1 << 20;

/// Sends the error output to the log in `dir` when it goes nowhere, after a line that says
/// when this run began.
pub fn to_file(dir: &Path) {
    if !goes_nowhere() {
        return;
    }
    let path = dir.join(NAME);
    if fs::metadata(&path).is_ok_and(|m| m.len() > KEPT) {
        let _ = fs::rename(&path, dir.join(format!("{NAME}.1")));
    }
    let _ = fs::create_dir_all(dir);
    let Ok(mut log) = OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(log, "--- {} Diff Viewer {} (pid {})", local_time(), env!("CARGO_PKG_VERSION"), std::process::id());
    // SAFETY: both descriptors are open; the error output becomes another of the log's.
    unsafe { libc::dup2(log.as_raw_fd(), libc::STDERR_FILENO) };
}

/// Has the errors the libraries under the app give through `log` (GPUI of a window it can't
/// open, say) go with the app's own, to the error output. Not their warnings: GPUI Kit's of a
/// font it only looks for would be there at each start.
pub fn log_to_stderr() {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::Level::Error
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!("dv: {} {}: {}", r.level(), r.target(), r.args());
            }
        }
        fn flush(&self) {}
    }
    if log::set_logger(&Stderr).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
}

/// Whether the error output goes to /dev/null, or is closed.
fn goes_nowhere() -> bool {
    let Ok(null) = fs::metadata("/dev/null") else { return false };
    // SAFETY: fstat only writes into `st`.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(libc::STDERR_FILENO, &mut st) } != 0 {
        return true;
    }
    (st.st_dev as u64, st.st_ino) == (null.dev(), null.ino())
}

/// Now, as the clock here shows it: `2026-12-21 14:03:22`.
fn local_time() -> String {
    // SAFETY: time and localtime_r only write into what they are given.
    let tm = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

#[cfg(test)]
mod tests {
    /// The errors of the libraries under the app (GPUI of a window it can't open, say) go where
    /// its own do: `log` drops them unless told where.
    #[test]
    fn the_libraries_errors_go_with_the_apps_own() {
        super::log_to_stderr();
        assert!(log::log_enabled!(log::Level::Error));
        assert!(!log::log_enabled!(log::Level::Warn));
    }
}

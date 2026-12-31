//! Where the app's error output goes when nobody would see it (started by the desktop
//! or by `dv`): `dv.log` in its folder, begun again past [`KEPT`] bytes, the one before kept as
//! `dv.log.1`.

use dv_platform::this_process;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

pub const NAME: &str = "dv.log";
/// How big it grows before it is begun again.
const KEPT: u64 = 1 << 20;

/// Sends the error output to the log in `dir` when it goes nowhere, after a line that says
/// when this run began.
pub fn to_file(dir: &Path) {
    if !this_process().errors_go_nowhere() {
        return;
    }
    let path = dir.join(NAME);
    if fs::metadata(&path).is_ok_and(|m| m.len() > KEPT) {
        let _ = fs::rename(&path, dir.join(format!("{NAME}.1")));
    }
    let _ = dv_platform::files().create_private_folders(dir);
    let Ok(mut log) = OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(log, "--- {} {} {} (pid {})", local_time(), dv_platform::app().title, env!("CARGO_PKG_VERSION"), std::process::id());
    this_process().send_errors_to(&log);
}

/// Has the errors the libraries under the app give through `log` (GPUI of a window it can't
/// open, say) go with the app's own, to the error output. Not their warnings: GPUI Kit's of a
/// font it only looks for would be there at each start.
pub fn log_to_stderr() {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::max_level()
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!("dv: {} {}: {}", r.level(), r.target(), r.args());
            }
        }
        fn flush(&self) {}
    }
    if log::set_logger(&Stderr).is_ok() {
        #[cfg(feature = "dev-tools")]
        let level = crate::dev::log_level().unwrap_or(log::LevelFilter::Error);
        #[cfg(not(feature = "dev-tools"))]
        let level = log::LevelFilter::Error;
        log::set_max_level(level);
    }
}

/// Now, as the clock here shows it: `2026-12-21 14:03:22`.
fn local_time() -> String {
    let [year, month, day, hour, minute, second] = this_process().local_time();
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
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

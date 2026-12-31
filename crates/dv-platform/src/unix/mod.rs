//! What macOS and Linux have in common. Where they differ, each says so in [`Differs`].

mod channel;
mod files;
mod processes;
mod programs;
pub mod testing;

#[cfg_attr(target_os = "macos", allow(unused_imports))]
pub(crate) use files::{link_id, open_step_by_step};
pub(crate) use programs::{become_installer, in_shell};

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// The parts of the interfaces that the Unix systems do each in their own way.
pub(crate) trait Differs: Sync + 'static {
    /// [`Files::open`](crate::Files::open).
    fn open(&self, path: &Path) -> io::Result<File>;

    /// [`Files::by_number`](crate::Files::by_number).
    fn by_number(&self, was: &Path, number: u64) -> Option<PathBuf>;

    /// How a folder is opened that is only gone through: one may be allowed to do that, but not to
    /// list it.
    const GO_THROUGH: libc::c_int;

    /// [`Files::watches_all_below`](crate::Files::watches_all_below).
    const WATCHES_ALL_BELOW: bool;

    /// Whether others may write to `disk` too: see [`Files::tells_of_all_changes`](crate::Files::tells_of_all_changes).
    fn is_shared(disk: &libc::statfs) -> bool;

    /// [`ThisProcess::started_by_desktop`](crate::ThisProcess::started_by_desktop).
    fn started_by_desktop(&self) -> bool;

    /// [`ThisProcess::check_display`](crate::ThisProcess::check_display).
    fn check_display(&self) -> Result<(), String>;

    /// [`ThisProcess::window_may_fail`](crate::ThisProcess::window_may_fail).
    const WINDOW_MAY_FAIL: bool;

    /// [`ThisProcess::program`](crate::ThisProcess::program).
    fn program(&self) -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    /// Has all but the standard streams closed when this process runs another program. False where
    /// the system has no call for that. Only what is async-signal-safe may be done in it.
    fn close_all_on_exec() -> bool {
        false
    }

    /// [`Tree::memory`](crate::Tree::memory) of the process group that `leader` leads.
    fn memory_of_group(leader: u32) -> Option<u64>;

    /// What `rusage` counts memory in, in bytes.
    const MEMORY_UNIT: u64;
}

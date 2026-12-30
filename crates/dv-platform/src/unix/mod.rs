//! What macOS and Linux have in common. Where they differ, each says so in [`Differs`].

mod channel;
mod files;
mod processes;
mod programs;
pub mod testing;

#[cfg_attr(target_os = "macos", allow(unused_imports))]
pub(crate) use files::open_step_by_step;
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

    /// [`Files::watches_all_below`](crate::Files::watches_all_below).
    const WATCHES_ALL_BELOW: bool;

    /// [`ThisProcess::started_by_desktop`](crate::ThisProcess::started_by_desktop).
    fn started_by_desktop(&self) -> bool;

    /// [`ThisProcess::check_display`](crate::ThisProcess::check_display).
    fn check_display(&self) -> Result<(), &'static str>;

    /// [`Tree::memory`](crate::Tree::memory) of the process group that `leader` leads.
    fn memory_of_group(leader: u32) -> Option<u64>;

    /// What `rusage` counts memory in, in bytes.
    const MEMORY_UNIT: u64;
}

//! What the app needs of the operating system beyond what `std` has: an interface for each purpose,
//! and an implementation of each for every system. The rest of the app asks for an interface
//! ([`files`], [`processes`], ...) and never names a system. What needs GPUI as well (the window,
//! editors, keys) is in the app's own `system` module.
//!
//! What every implementation has to do is tested in `tests/`, on the system the tests run on.

mod folders;
mod names;
#[cfg(any(not(target_os = "macos"), test))]
mod svg;
#[cfg(unix)]
mod unix;

// The one place that picks the system.
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod system;

#[cfg(unix)]
pub use unix::testing;

pub use names::{App, app};
/// The allocator for a program with many threads that allocate much, which gives back what they free.
pub use system::Allocator;

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::Duration;
use system::System;

pub fn files() -> &'static dyn Files {
    &System
}

pub fn processes() -> &'static dyn Processes {
    &System
}

pub fn this_process() -> &'static dyn ThisProcess {
    &System
}

pub fn folders() -> &'static dyn Folders {
    &system::FOLDERS
}

pub fn channel() -> &'static dyn Channel {
    &System
}

pub fn tools() -> &'static dyn Tools {
    &System
}

pub fn updates() -> &'static dyn Updates {
    &System
}

/// Files, and what the system says of them.
pub trait Files: Sync {
    /// The file at the absolute `path`, to read, without following a link anywhere in it: what is
    /// there may have been replaced since it was looked at. Nor is a pipe waited for that has no
    /// writer.
    fn open(&self, path: &Path) -> io::Result<File>;

    /// The folder at `path`, for [`Files::open_beneath`]. Not a link to one.
    fn open_folder(&self, path: &Path) -> io::Result<File>;

    /// The file at `relative` in the open `folder`, wherever that is by now: as [`Files::open`].
    fn open_beneath(&self, folder: &File, relative: &Path) -> io::Result<File>;

    /// What tells the file at `path` from any other there is.
    fn id(&self, path: &Path) -> Option<FileId>;

    /// The same of a link itself, not of what it leads to.
    fn link_id(&self, path: &Path) -> Option<FileId>;

    /// A path that leads to the file with `number`, which was at `was`, wherever on that disk it is by
    /// now. A system that finds none by its number looks around where it was, so not everywhere.
    fn by_number(&self, was: &Path, number: u64) -> Option<PathBuf>;

    /// Whether the system watches a folder for changes with all that is in it, or only each folder by
    /// itself.
    fn watches_all_below(&self) -> bool;

    /// Whether the system tells of every change at `path`. On a disk that others write to as well, as over
    /// the network, it knows only of those made here.
    fn tells_of_all_changes(&self, path: &Path) -> bool;

    /// What changes in a file's metadata when the file does.
    fn facts(&self, meta: &Metadata) -> Facts;

    /// The bytes that a file takes on the disk.
    fn room(&self, meta: &Metadata) -> u64;

    /// Whether its owner may run it, as git records it.
    fn owner_can_run(&self, meta: &Metadata) -> bool;

    /// The program `name` in `folder`, if there is one that can be run.
    fn program(&self, folder: &Path, name: &str) -> Option<PathBuf>;

    /// Lets everyone run the file at `path`.
    fn make_runnable(&self, path: &Path) -> io::Result<()>;

    /// Makes a folder that only the user can open.
    fn create_private_folder(&self, path: &Path) -> io::Result<()>;

    /// The same with those above it, as far as they aren't there yet. No error if all are.
    fn create_private_folders(&self, path: &Path) -> io::Result<()>;

    /// A path or an argument as git and the command line have it: in bytes.
    fn os_string(&self, bytes: &[u8]) -> OsString;
}

/// See [`Files::id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    pub disk: u64,
    pub number: u64,
}

/// See [`Files::facts`]. Times are in seconds, and the nanoseconds past them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    /// Zero where the metadata doesn't have it.
    pub number: u64,
    pub modified: (i64, i64),
    /// When anything of it changed, its metadata too; where the system doesn't say, when it was
    /// made.
    pub changed: (i64, i64),
}

/// Other processes.
pub trait Processes: Sync {
    /// Makes `cmd`'s process keep nothing open but what it is given. One that runs until it is let
    /// go (a reader of objects, a language server, an editor) could keep another's pipe for good:
    /// whoever reads that to its end would wait for as long as the process runs.
    fn own_descriptors_only<'a>(&self, cmd: &'a mut Command) -> &'a mut Command;

    /// Starts `cmd`, with a way to end it together with all that it starts.
    fn start_tree(&self, cmd: &mut Command) -> io::Result<(Child, Arc<dyn Tree>)>;

    /// Makes `cmd`'s process go on when this one, or the terminal, ends.
    fn detach<'a>(&self, cmd: &'a mut Command) -> &'a mut Command;
}

/// A process and all that it started.
pub trait Tree: Send + Sync {
    /// Ends them at once. Only until the process itself was waited for.
    fn end(&self);

    /// The memory they take, in bytes, as the system tells the user; none once they have ended.
    fn memory(&self) -> Option<u64>;
}

/// The process this is.
pub trait ThisProcess: Sync {
    /// Whether the desktop started it (an icon was clicked), not a shell.
    fn started_by_desktop(&self) -> bool;

    /// Why it couldn't open a window, if so.
    fn check_display(&self) -> Result<(), String>;

    /// Whether it may still get none, as graphics drivers are the user's to install.
    fn window_may_fail(&self) -> bool;

    /// Its program, to start another process of it. Where the system can tell, that is the one that
    /// runs, also if there is another in its place by now: an update puts one there.
    fn program(&self) -> io::Result<PathBuf>;

    /// Calls `then`, on a thread of its own, once the system asks this process to end (it is shutting
    /// down, or the user logs out). Asked again, the process ends at once. To be called once.
    fn when_asked_to_end(&self, then: Box<dyn FnOnce() + Send>) -> io::Result<()>;

    /// Whether nobody would see its error output.
    fn errors_go_nowhere(&self) -> bool;

    /// Sends its error output to `file` from now on.
    fn send_errors_to(&self, file: &File);

    /// Ends its standard output: nothing written there from now on is seen.
    fn close_output(&self);

    /// Now, as the clock here shows it: year, month, day, hour, minute, second.
    fn local_time(&self) -> [i32; 6];

    fn usage(&self) -> Usage;
}

/// What a process has used so far.
#[derive(Clone, Copy, Debug)]
pub struct Usage {
    /// The most memory it had at once, in bytes.
    pub peak_memory: u64,
    /// Time on a processor, in seconds: its own, and the system's for it.
    pub user: f64,
    pub system: f64,
}

/// Where the system has the folders of apps.
pub trait Folders: Sync {
    /// What the app keeps: settings, tabs, comments.
    fn state(&self, env: &Environment) -> PathBuf;

    /// What it can make again.
    fn caches(&self, env: &Environment) -> PathBuf;
}

/// What says where a user's folders are.
pub struct Environment<'a> {
    pub home: Option<PathBuf>,
    pub var: &'a dyn Fn(&str) -> Option<OsString>,
}

impl Environment<'static> {
    pub fn current() -> Self {
        Environment { home: std::env::home_dir(), var: &|name| std::env::var_os(name) }
    }
}

impl Environment<'_> {
    /// The path in the variable `name`, if it is absolute.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn path(&self, name: &str) -> Option<PathBuf> {
        (self.var)(name).map(PathBuf::from).filter(|p| p.is_absolute())
    }

    /// The home folder; without one, where files are kept for a while.
    fn home(&self) -> PathBuf {
        self.home.clone().filter(|h| !h.as_os_str().is_empty()).unwrap_or_else(std::env::temp_dir)
    }
}

/// The connection between `dv` and the running app: a place both know, on this computer and for this
/// user only.
pub trait Channel: Sync {
    /// The most bytes that the path of one can have.
    fn longest_path(&self) -> usize;

    /// Connects to what listens at `path`. `NotFound` or `ConnectionRefused` if nothing does.
    fn connect(&self, path: &Path) -> io::Result<Box<dyn Connection>>;

    /// Listens at `path`, whose folder is there: in place of one that ended without cleaning up, but
    /// `AddrInUse` if another process does. Goes on until the second part is dropped.
    fn listen(&self, path: &Path) -> io::Result<(Box<dyn Listener>, Box<dyn Send + Sync>)>;
}

/// Dropped, it leaves nothing at its path.
pub trait Listener: Send {
    /// Waits for the next connection; none once it is to stop.
    fn accept(&self) -> Option<Box<dyn Connection>>;
}

/// Dropped, it is closed.
pub trait Connection: Read + Write + Send {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()>;
    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()>;
}

/// Programs the app runs that come with the system, or that the user has.
pub trait Tools: Sync {
    /// The git to run.
    fn git(&self) -> &OsStr;

    /// Downloads.
    fn curl(&self) -> Command;

    /// Unpacks `.tar` files.
    fn tar(&self) -> Command;

    /// Runs `args` as the user's shell would, which knows of more programs than an app that the
    /// desktop started.
    fn in_shell(&self, args: &[String]) -> Command;

    /// Writes `picture` to `png`, no side of it over `size` or, if it has no size of its own, as large
    /// as that. False if the system can't read it.
    fn convert_picture(&self, picture: &Path, size: Option<u32>, png: &Path) -> bool;

    /// Folders that programs are installed in, those of the user first.
    fn folders(&self, home: Option<&Path>) -> Vec<PathBuf>;

    /// Whether `folder`, although under version control, holds installed programs.
    fn is_package_manager(&self, folder: &Path) -> bool;

    /// How published builds for this system are named, after the processor: `apple-darwin`.
    fn builds(&self) -> &'static str;

    /// What to tell `go install` when the program it built doesn't start here, if anything helps.
    fn go_flags(&self) -> Option<&'static str>;
}

/// Replacing the installed app by the latest release.
pub trait Updates: Sync {
    /// Why the app with the program `exe` can't be replaced, if so.
    fn check(&self, exe: &Path) -> Result<(), String>;

    /// Replaces it, in place of this process; returns why it couldn't.
    fn run(&self) -> String;
}

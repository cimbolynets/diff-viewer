//! macOS: what isn't as on every Unix system, its programs, and how the app is updated.

use crate::folders::Library;
use crate::unix::{Differs, become_installer, in_shell};
use crate::{Tools, Updates, app};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub use std::alloc::System as Allocator;

pub(crate) struct System;

pub(crate) static FOLDERS: Library = Library(app());

impl Differs for System {
    fn open(&self, path: &Path) -> io::Result<File> {
        // `O_NOFOLLOW_ANY`, which is taken only without `O_NOFOLLOW`.
        const NOFOLLOW_ANY: i32 = 0x2000_0000;
        File::options().read(true).custom_flags(NOFOLLOW_ANY | libc::O_NONBLOCK).open(path)
    }

    fn by_number(&self, was: &Path, number: u64) -> Option<PathBuf> {
        let disk = was.ancestors().find_map(|a| a.metadata().ok())?.dev();
        Some(PathBuf::from(format!("/.vol/{disk}/{number}"))).filter(|p| p.exists())
    }

    /// By launchd: from the Finder, the Dock or with `open`.
    fn started_by_desktop(&self) -> bool {
        std::os::unix::process::parent_id() == 1
    }

    fn check_display(&self) -> Result<(), String> {
        Ok(())
    }

    /// `O_SEARCH`.
    const GO_THROUGH: libc::c_int = 0x4000_0000 | libc::O_DIRECTORY;

    const WINDOW_MAY_FAIL: bool = false;

    const WATCHES_ALL_BELOW: bool = true;

    fn is_shared(disk: &libc::statfs) -> bool {
        disk.f_flags & libc::MNT_LOCAL as u32 == 0
    }

    /// As Activity Monitor counts it.
    fn memory_of_group(leader: u32) -> Option<u64> {
        let mut pids = [0i32; 256];
        // SAFETY: it writes at most the size it is given.
        let n = unsafe { libc::proc_listpgrppids(leader as i32, pids.as_mut_ptr().cast(), size_of_val(&pids) as i32) };
        let of = |&pid: &i32| {
            // SAFETY: it only fills the struct it is given, which is that of this version.
            unsafe {
                let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
                let to = (&raw mut usage).cast();
                (libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, to) == 0).then_some(usage.ri_phys_footprint)
            }
        };
        pids[..usize::try_from(n).unwrap_or(0).min(pids.len())].iter().filter_map(of).reduce(|a, b| a + b)
    }

    const MEMORY_UNIT: u64 = 1;
}

impl Tools for System {
    /// The one on the path. The one that macOS has there only looks for Xcode's, each time anew,
    /// which takes longer than most commands do: that is asked for once.
    fn git(&self) -> &OsStr {
        static XCODES: OnceLock<Option<PathBuf>> = OnceLock::new();
        let found = XCODES.get_or_init(|| {
            let shim = Path::new("/usr/bin/git");
            let first = std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join("git")).find(|p| p.is_file())?;
            if first != shim {
                return None;
            }
            let out = Command::new("/usr/bin/xcrun").args(["--find", "git"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
            let path = PathBuf::from(OsStr::from_bytes(out.stdout.strip_suffix(b"\n")?));
            (out.status.success() && path != shim).then_some(path)
        });
        // Xcode can be moved or replaced while the app runs.
        found.as_ref().filter(|p| p.is_file()).map_or(OsStr::new("git"), |p| p.as_os_str())
    }

    fn curl(&self) -> Command {
        Command::new("/usr/bin/curl")
    }

    fn tar(&self) -> Command {
        Command::new("/usr/bin/tar")
    }

    fn in_shell(&self, args: &[String]) -> Command {
        in_shell(std::env::var_os("SHELL"), "/bin/zsh", args)
    }

    /// Anything macOS can read: HEIC, above all.
    fn convert_picture(&self, picture: &Path, size: Option<u32>, png: &Path) -> bool {
        let mut sips = Command::new("/usr/bin/sips");
        sips.args(["-s", "format", "png"]);
        if let Some(size) = size {
            sips.args(["-Z", &size.to_string()]);
        }
        sips.arg(picture).arg("--out").arg(png).output().is_ok_and(|o| o.status.success())
    }

    fn folders(&self, home: Option<&Path>) -> Vec<PathBuf> {
        let own = [".cargo/bin", ".local/bin", "go/bin", ".local/share/mise/shims", ".asdf/shims", ".pyenv/shims", ".nix-profile/bin"];
        let shared = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/local/go/bin", "/opt/local/bin", "/run/current-system/sw/bin", "/usr/bin", "/bin"];
        home.into_iter().flat_map(|home| own.map(|dir| home.join(dir))).chain(shared.map(PathBuf::from)).collect()
    }

    /// Homebrew is a clone.
    fn is_package_manager(&self, folder: &Path) -> bool {
        folder == Path::new("/opt/homebrew") || folder == Path::new("/usr/local")
    }

    fn builds(&self) -> &'static str {
        "apple-darwin"
    }

    /// What older versions of Go link themselves doesn't start on newer versions of macOS. Linked by
    /// the system it does, without symbols: Go breaks the signature when it moves those.
    fn go_flags(&self) -> Option<&'static str> {
        Some("-ldflags=-linkmode=external -s -w")
    }
}

impl Updates for System {
    /// Beside one elsewhere, the script would put another.
    fn check(&self, exe: &Path) -> Result<(), String> {
        if exe.starts_with(format!("/Applications/{}.app", app().title)) {
            return Ok(());
        }
        Err(format!("only the app in /Applications can be updated, not {}", exe.display()))
    }

    fn run(&self) -> String {
        become_installer(self.curl())
    }
}

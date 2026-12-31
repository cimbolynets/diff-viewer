//! Linux: what isn't as on every Unix system, its programs, and how the app is updated.

use crate::folders::Xdg;
use crate::unix::{Differs, become_installer, in_shell, link_id, open_step_by_step};
use crate::{FileId, Tools, Updates, app};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirEntryExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;

/// glibc has a pool of memory for every thread, and gives back little of what is freed in one while
/// anything around it is in use: with many processors, some large diffs leave several hundred megabytes.
/// How this one gives it back is set in `.cargo/config.toml`.
pub use tikv_jemallocator::Jemalloc as Allocator;

pub(crate) struct System;

pub(crate) static FOLDERS: Xdg = Xdg(app());

/// The file systems of other computers, and of those that a virtual machine or a container runs on, as
/// the kernel numbers them: NFS, the three of Windows shares, AFS, Ceph, Coda, 9P, those of VMware and
/// VirtualBox, Lustre, and FUSE, which has many of them (and some that are only here).
const SHARED: [u32; 12] = [0x6969, 0x517b, 0xff53_4d42, 0xfe53_4d42, 0x5346_414f, 0x00c3_6400, 0x7375_7245, 0x0102_1997, 0xbacb_acbc, 0x786f_4256, 0x0bd0_0bd0, 0x6573_5546];

/// How many files are looked at for a folder that was moved.
const LOOKED_AT: usize = 50_000;

impl Differs for System {
    fn open(&self, path: &Path) -> io::Result<File> {
        open_step_by_step::<System>(path)
    }

    fn by_number(&self, was: &Path, number: u64) -> Option<PathBuf> {
        let disk = was.ancestors().find_map(|a| a.metadata().ok())?.dev();
        look_around(was, FileId { disk, number }, LOOKED_AT)
    }

    /// The desktop's entry for the app has the program's own name. In a shell it is that of the command.
    fn started_by_desktop(&self) -> bool {
        std::env::args_os().next().is_some_and(|name| Path::new(&name).file_name() == Some(OsStr::new(app().name)))
    }

    fn check_display(&self) -> Result<(), String> {
        display(["WAYLAND_DISPLAY", "DISPLAY", "XDG_RUNTIME_DIR"].map(|name| std::env::var_os(name).filter(|v| !v.is_empty())))
    }

    const GO_THROUGH: libc::c_int = libc::O_PATH;

    const WINDOW_MAY_FAIL: bool = true;

    const WATCHES_ALL_BELOW: bool = false;

    fn is_shared(disk: &libc::statfs) -> bool {
        SHARED.contains(&(disk.f_type as u32))
    }

    /// Its path is no more than what the program was called when it was replaced. The link to it
    /// that every process has still leads to it.
    fn program(&self) -> io::Result<PathBuf> {
        Ok(std::env::current_exe().ok().filter(|exe| exe.exists()).unwrap_or_else(|| "/proc/self/exe".into()))
    }

    fn close_all_on_exec() -> bool {
        // SAFETY: it takes numbers, and only marks descriptors.
        unsafe { libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC) == 0 }
    }

    /// Without what they share with others (program files, above all), as system monitors count it.
    fn memory_of_group(leader: u32) -> Option<u64> {
        // SAFETY: it only returns a number.
        let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        let of = |dir: PathBuf| {
            let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
            // The program's name, in parentheses, can have anything in it. Then: state, parent, group.
            let group = stat.rsplit_once(')')?.1.split_whitespace().nth(2)?;
            if group.parse() != Ok(leader) {
                return None;
            }
            let pages = std::fs::read_to_string(dir.join("statm")).ok()?;
            let mut pages = pages.split_whitespace().skip(1).map_while(|n| n.parse::<u64>().ok());
            let (all, shared) = (pages.next()?, pages.next()?);
            // One that has ended but wasn't waited for has none.
            (all > 0).then_some(all.saturating_sub(shared) * page)
        };
        std::fs::read_dir("/proc").ok()?.flatten().filter_map(|e| of(e.path())).reduce(|a, b| a + b)
    }

    const MEMORY_UNIT: u64 = 1024;
}

impl Tools for System {
    fn git(&self) -> &OsStr {
        OsStr::new("git")
    }

    fn curl(&self) -> Command {
        Command::new("curl")
    }

    fn tar(&self) -> Command {
        Command::new("tar")
    }

    fn in_shell(&self, args: &[String]) -> Command {
        in_shell(std::env::var_os("SHELL"), "/bin/sh", args)
    }

    fn convert_picture(&self, picture: &Path, size: Option<u32>, png: &Path) -> bool {
        crate::svg::convert(picture, size, png).is_some()
    }

    fn folders(&self, home: Option<&Path>) -> Vec<PathBuf> {
        let own = [".cargo/bin", ".local/bin", "go/bin", ".local/share/mise/shims", ".asdf/shims", ".pyenv/shims", ".nix-profile/bin"];
        let shared = ["/home/linuxbrew/.linuxbrew/bin", "/usr/local/bin", "/usr/local/go/bin", "/run/current-system/sw/bin", "/usr/bin", "/bin", "/snap/bin"];
        home.into_iter().flat_map(|home| own.map(|dir| home.join(dir))).chain(shared.map(PathBuf::from)).collect()
    }

    /// Homebrew is a clone.
    fn is_package_manager(&self, folder: &Path) -> bool {
        folder == Path::new("/home/linuxbrew/.linuxbrew") || folder == Path::new("/home/linuxbrew/.linuxbrew/Homebrew")
    }

    fn builds(&self) -> &'static str {
        "unknown-linux-gnu"
    }

    fn go_flags(&self) -> Option<&'static str> {
        None
    }
}

/// Looks for the file in the folders above where it `was`, the nearest first, and in those in them: at
/// `left` files at most. What is in repositories and hidden folders is most of a home, and the last
/// place for another repository: it comes after all else.
fn look_around(was: &Path, wanted: FileId, mut left: usize) -> Option<PathBuf> {
    let same_disk = |folder: &&Path| folder.metadata().is_ok_and(|m| m.dev() == wanted.disk);
    // All of the system is no place to look in.
    let above = was.ancestors().skip(1).filter(|a| a.is_dir() && a.parent().is_some()).take_while(same_disk);
    let mut looked: Option<&Path> = None;
    let mut unlikely = VecDeque::new();
    // One of the files in `folder`, and which folders to look in next, with whether that is unlikely.
    let mut look = |folder: &Path, looked: Option<&Path>| -> Result<(Vec<PathBuf>, bool), Option<PathBuf>> {
        let (mut folders, mut repository) = (Vec::new(), false);
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            left = left.checked_sub(1).ok_or(None)?;
            let path = e.path();
            if e.ino() == wanted.number && link_id(&path) == Some(wanted) {
                return Err(Some(path));
            }
            repository |= e.file_name() == ".git";
            if e.file_type().is_ok_and(|t| t.is_dir()) && looked != Some(&path) {
                folders.push(path);
            }
        }
        Ok((folders, repository))
    };
    for around in above {
        let mut next = VecDeque::from([around.to_owned()]);
        while let Some(folder) = next.pop_front() {
            let (folders, repository) = match look(&folder, looked) {
                Ok(more) => more,
                Err(end) => return end,
            };
            for path in folders {
                let hidden = path.file_name().is_some_and(|name| name.as_bytes().starts_with(b"."));
                if repository || hidden { unlikely.push_back(path) } else { next.push_back(path) }
            }
        }
        looked = Some(around);
    }
    while let Some(folder) = unlikely.pop_front() {
        match look(&folder, None) {
            Ok((folders, _)) => unlikely.extend(folders),
            Err(end) => return end,
        }
    }
    None
}

/// Whether the display answers that GPUI would use, of the one of Wayland, that of X11 and the folder
/// that Wayland's is in. It opens windows that nobody sees if none is named, and ends the app if the
/// one it uses is gone, as in a shell that outlived its session or its connection.
fn display([wayland, x11, folder]: [Option<OsString>; 3]) -> Result<(), String> {
    let gone = |kind: &str, name: &OsStr, why: &dyn std::fmt::Display| format!("the {kind} display {} doesn't answer ({why})", name.display());
    if let Some(name) = wayland {
        let socket = PathBuf::from(folder.unwrap_or_default()).join(&name);
        return UnixStream::connect(socket).map(drop).map_err(|e| gone("Wayland", &name, &e));
    }
    let name = x11.ok_or("there is no display (neither WAYLAND_DISPLAY nor DISPLAY is set)")?;
    x11rb::connect(name.to_str()).map(drop).map_err(|e| gone("X11", &name, &e))
}

/// Where the script puts the app, in the home folder, and where the package does.
const BY_SCRIPT: &str = ".local/lib";
const BY_PACKAGE: &str = "/usr/lib";
const RELEASES: &str = "https://github.com/cimbolynets/diff-viewer/releases";

impl Updates for System {
    fn check(&self, exe: &Path) -> Result<(), String> {
        let name = app().name;
        if std::env::home_dir().is_some_and(|home| exe.starts_with(home.join(BY_SCRIPT).join(name))) {
            return Ok(());
        }
        if exe.starts_with(Path::new(BY_PACKAGE).join(name)) {
            return Err(format!("this one was installed from a .deb file; a newer one is at {RELEASES}"));
        }
        Err(format!("only the app in ~/{BY_SCRIPT}/{name} can be updated, not {}", exe.display()))
    }

    fn run(&self) -> String {
        become_installer(self.curl())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_looked_for_in_other_repositories_last() {
        let dir = tempfile::tempdir().unwrap();
        let at = |path: &str| dir.path().join(path);
        for i in 0..50 {
            std::fs::create_dir_all(at(&format!("work/big/packages/{i}"))).unwrap();
            std::fs::create_dir_all(at(&format!("work/.hidden/{i}"))).unwrap();
        }
        std::fs::create_dir_all(at("work/big/.git")).unwrap();
        std::fs::create_dir_all(at("elsewhere/deep/moved/.git")).unwrap();
        let wanted = link_id(&at("elsewhere/deep/moved/.git")).unwrap();
        let was = at("work/project/.git");
        assert_eq!(look_around(&was, wanted, 20), Some(at("elsewhere/deep/moved/.git")));
        assert_eq!(look_around(&was, FileId { disk: wanted.disk + 1, ..wanted }, LOOKED_AT), None, "the same number on another disk");
        // There too, in the end.
        std::fs::rename(at("elsewhere/deep/moved"), at("work/big/packages/7/moved")).unwrap();
        assert_eq!(look_around(&was, wanted, LOOKED_AT), Some(at("work/big/packages/7/moved/.git")));
        assert_eq!(look_around(&was, wanted, 20), None);
    }

    /// The program of these tests, in another place, takes itself away and starts itself again.
    #[test]
    fn a_program_that_was_replaced_can_be_started_again() {
        const STEP: &str = "DV_TEST_REPLACED";
        let (_, module) = module_path!().split_once("::").unwrap();
        let me = format!("{module}::a_program_that_was_replaced_can_be_started_again");
        let run = |program: &Path, step: &str| {
            let ran = Command::new(program).args(["--exact", &me]).env(STEP, step).output().unwrap();
            let said = String::from_utf8_lossy(&ran.stdout).into_owned();
            assert!(ran.status.success() && said.contains("1 passed"), "{step}: {said}");
        };
        match std::env::var(STEP).as_deref() {
            Ok("again") => {}
            Ok(_) => {
                std::fs::remove_file(std::env::current_exe().unwrap()).unwrap();
                run(&crate::this_process().program().unwrap(), "again");
            }
            Err(_) => {
                let dir = tempfile::tempdir().unwrap();
                let copy = dir.path().join("copy");
                std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
                run(&copy, "first");
            }
        }
    }

    #[test]
    fn a_display_is_one_that_answers() {
        let dir = tempfile::tempdir().unwrap();
        let _listening = std::os::unix::net::UnixListener::bind(dir.path().join("wayland-7")).unwrap();
        let folder = dir.path().to_str().unwrap();
        let check = |names: [Option<&str>; 3]| display(names.map(|n| n.map(OsString::from)));
        assert_eq!(check([Some("wayland-7"), None, Some(folder)]), Ok(()));
        assert_eq!(check([Some(&format!("{folder}/wayland-7")), None, None]), Ok(()));
        // The other one isn't used in its place.
        let gone = check([Some("wayland-8"), Some(":0"), Some(folder)]).unwrap_err();
        assert_eq!(gone, "the Wayland display wayland-8 doesn't answer (No such file or directory (os error 2))");
        let gone = check([None, Some("localhost:7777.0"), Some(folder)]).unwrap_err();
        assert!(gone.starts_with("the X11 display localhost:7777.0 doesn't answer ("), "{gone}");
        assert_eq!(check([None, None, Some(folder)]).unwrap_err(), "there is no display (neither WAYLAND_DISPLAY nor DISPLAY is set)");
    }
}

//! Linux: what isn't as on every Unix system, its programs, and how the app is updated.

use crate::folders::Xdg;
use crate::unix::{Differs, become_installer, in_shell, open_step_by_step};
use crate::{Tools, Updates};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::fs::DirEntryExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) struct System;

pub(crate) static FOLDERS: Xdg = Xdg;

/// How many files are looked at for one that was moved.
const LOOKED_AT: usize = 50_000;
/// The program's name as the desktop's entry for the app has it. In a shell it is `dv`.
const DESKTOP_NAME: &str = "diff-viewer";

impl Differs for System {
    fn open(&self, path: &Path) -> io::Result<File> {
        open_step_by_step(path)
    }

    /// In the folders above where it was, the nearest first, as far as they are the user's.
    fn by_number(&self, was: &Path, number: u64) -> Option<PathBuf> {
        let home = std::env::home_dir();
        let (mut left, mut looked) = (LOOKED_AT, None);
        let above = was.ancestors().skip(1).filter(|a| a.is_dir()).enumerate();
        for (_, around) in above.take_while(|(i, a)| *i == 0 || home.as_ref().is_some_and(|h| a.starts_with(h))) {
            let mut next = VecDeque::from([around.to_owned()]);
            while let Some(folder) = next.pop_front() {
                for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                    left = left.checked_sub(1)?;
                    if e.ino() == number {
                        return Some(e.path());
                    }
                    if e.file_type().is_ok_and(|t| t.is_dir()) && looked != Some(e.path()) {
                        next.push_back(e.path());
                    }
                }
            }
            looked = Some(around.to_owned());
        }
        None
    }

    fn started_by_desktop(&self) -> bool {
        std::env::args_os().next().is_some_and(|name| Path::new(&name).file_name() == Some(OsStr::new(DESKTOP_NAME)))
    }

    fn check_display(&self) -> Result<(), &'static str> {
        display(["WAYLAND_DISPLAY", "DISPLAY"].map(std::env::var_os))
    }

    const WATCHES_ALL_BELOW: bool = false;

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

/// Whether one of the displays is named. GPUI opens windows that nobody sees otherwise.
fn display(named: [Option<OsString>; 2]) -> Result<(), &'static str> {
    let any = named.iter().flatten().any(|name| !name.is_empty());
    any.then_some(()).ok_or("there is no display (neither WAYLAND_DISPLAY nor DISPLAY is set)")
}

/// Where the script puts the app, in the home folder.
const APP: &str = ".local/lib/diff-viewer";
/// Where the package puts it.
const PACKAGED: &str = "/usr/lib/diff-viewer";

impl Updates for System {
    fn check(&self, exe: &Path) -> Result<(), String> {
        if std::env::home_dir().is_some_and(|home| exe.starts_with(home.join(APP))) {
            return Ok(());
        }
        if exe.starts_with(PACKAGED) {
            return Err("this one was installed from a .deb file and is updated with a newer one".into());
        }
        Err(format!("only the app in ~/{APP} can be updated, not {}", exe.display()))
    }

    fn run(&self) -> String {
        become_installer(self.curl())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_is_one_with_a_name() {
        let named = |names: [Option<&str>; 2]| display(names.map(|n| n.map(OsString::from))).is_ok();
        assert!(named([Some("wayland-0"), None]) && named([None, Some(":0")]) && named([Some(""), Some(":0")]));
        assert!(!named([None, None]) && !named([Some(""), Some("")]));
    }
}

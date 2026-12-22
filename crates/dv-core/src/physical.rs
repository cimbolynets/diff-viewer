//! Files opened without following a link anywhere in their path: what is there may have been
//! replaced since it was looked at. Nor is a pipe waited for that has no writer.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path};

/// The file at the absolute `path`.
pub(crate) fn open(path: &Path) -> io::Result<File> {
    // What macOS has for it, `O_NOFOLLOW_ANY`, which it takes only without `O_NOFOLLOW`.
    const NOFOLLOW_ANY: i32 = 0x2000_0000;
    if cfg!(target_os = "macos") {
        return File::options().read(true).custom_flags(NOFOLLOW_ANY | libc::O_NONBLOCK).open(path);
    }
    step_by_step(path)
}

fn step_by_step(path: &Path) -> io::Result<File> {
    let beneath = path.strip_prefix("/").map_err(io::Error::other)?;
    open_beneath(&File::open("/")?, beneath)
}

/// The file at `relative` in the open directory `root`, wherever that is by now.
pub fn open_beneath(root: &File, relative: &Path) -> io::Result<File> {
    let mut parts = relative.components().peekable();
    let mut parent = root.try_clone()?;
    while let Some(Component::Normal(part)) = parts.next() {
        let part = CString::new(part.as_bytes())?;
        let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK;
        if parts.peek().is_some() {
            flags |= libc::O_DIRECTORY;
        }
        // SAFETY: parent and part are live for the call, and no create flag needs a mode.
        let fd = unsafe { libc::openat(parent.as_raw_fd(), part.as_ptr(), flags) };
        if fd == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a successful openat returns a new descriptor owned by this function.
        parent = unsafe { File::from_raw_fd(fd) };
    }
    Ok(parent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn no_link_is_followed_on_any_system() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real/f"), "text").unwrap();
        std::os::unix::fs::symlink("real", root.join("dir")).unwrap();
        std::os::unix::fs::symlink("f", root.join("real/link")).unwrap();
        for open in [open, step_by_step] {
            let mut text = String::new();
            open(&root.join("real/f")).unwrap().read_to_string(&mut text).unwrap();
            assert_eq!(text, "text");
            assert!(open(&root.join("dir/f")).is_err());
            assert!(open(&root.join("real/link")).is_err());
            assert!(open(&root.join("real/none")).is_err());
        }
    }
}

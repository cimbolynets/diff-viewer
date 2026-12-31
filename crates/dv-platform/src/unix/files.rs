use super::Differs;
use crate::{Facts, FileId, Files};
use std::ffi::{CString, OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

impl<S: Differs> Files for S {
    fn open(&self, path: &Path) -> io::Result<File> {
        Differs::open(self, path)
    }

    fn open_folder(&self, path: &Path) -> io::Result<File> {
        File::options().read(true).custom_flags(S::GO_THROUGH | libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)
    }

    fn open_beneath(&self, folder: &File, relative: &Path) -> io::Result<File> {
        open_beneath::<S>(folder, relative)
    }

    fn id(&self, path: &Path) -> Option<FileId> {
        path.metadata().ok().map(|m| id(&m))
    }

    fn link_id(&self, path: &Path) -> Option<FileId> {
        link_id(path)
    }

    fn by_number(&self, was: &Path, number: u64) -> Option<PathBuf> {
        Differs::by_number(self, was, number)
    }

    fn watches_all_below(&self) -> bool {
        S::WATCHES_ALL_BELOW
    }

    fn tells_of_all_changes(&self, path: &Path) -> bool {
        !disk(path).is_some_and(|disk| S::is_shared(&disk))
    }

    fn facts(&self, m: &Metadata) -> Facts {
        Facts { number: m.ino(), modified: (m.mtime(), m.mtime_nsec()), changed: (m.ctime(), m.ctime_nsec()) }
    }

    fn room(&self, m: &Metadata) -> u64 {
        m.blocks() * 512
    }

    fn owner_can_run(&self, meta: &Metadata) -> bool {
        meta.permissions().mode() & 0o100 != 0
    }

    fn program(&self, folder: &Path, name: &str) -> Option<PathBuf> {
        let path = folder.join(name);
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).then_some(path)
    }

    fn make_runnable(&self, path: &Path) -> io::Result<()> {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
    }

    fn create_private_folder(&self, path: &Path) -> io::Result<()> {
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }

    fn create_private_folders(&self, path: &Path) -> io::Result<()> {
        std::fs::DirBuilder::new().mode(0o700).recursive(true).create(path)
    }

    fn os_string(&self, bytes: &[u8]) -> OsString {
        OsStr::from_bytes(bytes).to_owned()
    }
}

/// The disk that `path` is on.
fn disk(path: &Path) -> Option<libc::statfs> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut disk = std::mem::MaybeUninit::uninit();
    // SAFETY: the path ends with a zero, and the struct is read only once it is filled in.
    unsafe { (libc::statfs(path.as_ptr(), disk.as_mut_ptr()) == 0).then(|| disk.assume_init()) }
}

pub(crate) fn link_id(path: &Path) -> Option<FileId> {
    path.symlink_metadata().ok().map(|m| id(&m))
}

fn id(m: &Metadata) -> FileId {
    FileId { disk: m.dev(), number: m.ino() }
}

/// [`Files::open`], a folder after the other, for a system that has no way to ask for it at once.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn open_step_by_step<S: Differs>(path: &Path) -> io::Result<File> {
    let beneath = path.strip_prefix("/").map_err(io::Error::other)?;
    open_beneath::<S>(&File::open("/")?, beneath)
}

fn open_beneath<S: Differs>(folder: &File, relative: &Path) -> io::Result<File> {
    let mut parts = relative.components().peekable();
    let mut parent = folder.try_clone()?;
    while let Some(Component::Normal(part)) = parts.next() {
        let part = CString::new(part.as_bytes())?;
        let how = if parts.peek().is_some() { S::GO_THROUGH | libc::O_DIRECTORY } else { libc::O_RDONLY | libc::O_NONBLOCK };
        let flags = how | libc::O_CLOEXEC | libc::O_NOFOLLOW;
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
    fn a_step_at_a_time_follows_no_link_either() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real/f"), "text").unwrap();
        std::os::unix::fs::symlink("real", root.join("folder")).unwrap();
        std::os::unix::fs::symlink("f", root.join("real/link")).unwrap();
        let mut text = String::new();
        let open_step_by_step = open_step_by_step::<crate::System>;
        open_step_by_step(&root.join("real/f")).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "text");
        for path in ["folder/f", "real/link", "real/none"] {
            assert!(open_step_by_step(&root.join(path)).is_err(), "{path}");
        }
    }
}

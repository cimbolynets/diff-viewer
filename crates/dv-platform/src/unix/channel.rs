//! The connection between `dv` and the app: a Unix socket.

use super::Differs;
use super::files::link_id;
use crate::{Channel, Connection, FileId, Listener};
use std::fs;
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

impl<S: Differs> Channel for S {
    fn longest_path(&self) -> usize {
        // SAFETY: zeroes are a valid address without a path. One more byte is the NUL's.
        let address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        address.sun_path.len() - 1
    }

    fn connect(&self, path: &Path) -> io::Result<Box<dyn Connection>> {
        Ok(Box::new(UnixStream::connect(path)?))
    }

    fn listen(&self, path: &Path) -> io::Result<(Box<dyn Listener>, Box<dyn Send + Sync>)> {
        // Two apps starting at once must not both decide the socket is stale and replace each
        // other's: the check and the bind happen under a lock.
        let mut lock_name = path.file_name().unwrap_or_default().to_owned();
        lock_name.push(".lock");
        let lock = fs::File::options().create(true).truncate(false).write(true).open(path.with_file_name(lock_name))?;
        lock.lock()?;
        let socket = match UnixListener::bind(path) {
            Ok(l) => l,
            Err(e) if e.kind() == ErrorKind::AddrInUse => {
                if UnixStream::connect(path).is_ok() {
                    return Err(io::Error::new(ErrorKind::AddrInUse, format!("another app is listening on {}", path.display())));
                }
                if !fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
                    return Err(io::Error::new(ErrorKind::AlreadyExists, format!("{} exists and is not a socket", path.display())));
                }
                fs::remove_file(path)?;
                UnixListener::bind(path)?
            }
            Err(e) => return Err(e),
        };
        let id = link_id(path).ok_or_else(|| io::Error::other(format!("{} vanished after binding", path.display())))?;
        drop(lock);

        // Accept only after poll says a connection is waiting, and never block in accept.
        socket.set_nonblocking(true)?;
        let (wake, stop) = UnixStream::pair()?;
        Ok((Box::new(Socket { socket, path: path.to_owned(), id, wake }), Box::new(stop)))
    }
}

struct Socket {
    socket: UnixListener,
    path: PathBuf,
    /// Of the socket file we bound, so we only ever remove our own.
    id: FileId,
    /// Readable once its other end was dropped.
    wake: UnixStream,
}

impl Listener for Socket {
    fn accept(&self) -> Option<Box<dyn Connection>> {
        loop {
            let mut fds = [
                libc::pollfd { fd: self.socket.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: self.wake.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: `fds` is a valid array of two pollfd structs for the duration of the call.
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
            if n < 0 {
                if io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                    continue;
                }
                return None;
            }
            if fds[1].revents != 0 || fds[0].revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
                return None;
            }
            if fds[0].revents & libc::POLLIN == 0 {
                continue;
            }
            match self.socket.accept() {
                // On macOS the accepted socket inherits the listener's O_NONBLOCK.
                Ok((stream, _)) if stream.set_nonblocking(false).is_ok() => return Some(Box::new(stream)),
                Ok(_) => {}
                // The client gave up between poll and accept.
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => {}
                // E.g. out of file descriptors: don't spin.
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if link_id(&self.path) == Some(self.id) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Connection for UnixStream {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match UnixStream::set_read_timeout(self, timeout) {
            // macOS has no timeout for a connection that the other end has closed. What came before that
            // is read all the same, and nothing is waited for.
            Err(e) if cfg!(target_os = "macos") && e.kind() == io::ErrorKind::InvalidInput && timeout != Some(Duration::ZERO) => Ok(()),
            set => set,
        }
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        UnixStream::set_write_timeout(self, timeout)
    }
}

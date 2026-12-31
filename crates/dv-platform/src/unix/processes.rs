use super::Differs;
use crate::{Processes, ThisProcess, Tree, Usage};
use std::fs::File;
use std::io::{self, Read};
use std::marker::PhantomData;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

impl<S: Differs> Processes for S {
    /// On macOS std makes a pipe and only then marks it close-on-exec: a process started from
    /// another thread meanwhile gets the pipe's ends.
    fn own_descriptors_only<'a>(&self, cmd: &'a mut Command) -> &'a mut Command {
        // Counted before the fork: after it only async-signal-safe calls may run.
        let max = unsafe { libc::getdtablesize() }.clamp(3, 1 << 16);
        // SAFETY: `fcntl` is async-signal-safe, and nothing is allocated. Its standard streams are
        // in place by then; std's own pipe for an exec error is close-on-exec already.
        unsafe {
            cmd.pre_exec(move || {
                if S::close_all_on_exec() {
                    return Ok(());
                }
                for fd in 3..max {
                    let flags = libc::fcntl(fd, libc::F_GETFD);
                    if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
                        libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
                    }
                }
                Ok(())
            })
        }
    }

    fn start_tree(&self, cmd: &mut Command) -> io::Result<(Child, Arc<dyn Tree>)> {
        let child = cmd.process_group(0).spawn()?;
        let group = Group::<S> { leader: child.id(), system: PhantomData };
        Ok((child, Arc::new(group)))
    }

    fn detach<'a>(&self, cmd: &'a mut Command) -> &'a mut Command {
        cmd.process_group(0)
    }
}

/// A process group, by the process that leads it.
struct Group<S> {
    leader: u32,
    system: PhantomData<fn() -> S>,
}

impl<S: Differs> Tree for Group<S> {
    fn end(&self) {
        // SAFETY: the leader wasn't waited for yet, so the number is still its group's.
        unsafe { libc::kill(-(self.leader as i32), libc::SIGKILL) };
    }

    fn memory(&self) -> Option<u64> {
        S::memory_of_group(self.leader)
    }
}

impl<S: Differs> ThisProcess for S {
    fn started_by_desktop(&self) -> bool {
        Differs::started_by_desktop(self)
    }

    fn check_display(&self) -> Result<(), String> {
        Differs::check_display(self)
    }

    fn window_may_fail(&self) -> bool {
        S::WINDOW_MAY_FAIL
    }

    fn program(&self) -> io::Result<std::path::PathBuf> {
        Differs::program(self)
    }

    /// Told by a signal, whose handler may do next to nothing: it writes to a socket.
    fn when_asked_to_end(&self, then: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        static TELL: AtomicI32 = AtomicI32::new(-1);
        extern "C" fn asked(_: libc::c_int) {
            // SAFETY: `write` is async-signal-safe, and the socket stays open.
            unsafe { libc::write(TELL.load(Relaxed), [0u8].as_ptr().cast(), 1) };
        }
        let (mut told, tell) = UnixStream::pair()?;
        TELL.store(tell.into_raw_fd(), Relaxed);
        std::thread::Builder::new().name("dv-end".into()).spawn(move || {
            if told.read_exact(&mut [0]).is_ok() {
                then();
            }
        })?;
        // SAFETY: the action is filled in whole, and `asked` lives as long as the program.
        let set = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = asked as *const () as usize;
            action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut())
        };
        if set == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    /// It goes to /dev/null, or is closed.
    fn errors_go_nowhere(&self) -> bool {
        let Ok(null) = std::fs::metadata("/dev/null") else { return false };
        // SAFETY: fstat only writes into `st`.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(libc::STDERR_FILENO, &mut st) } != 0 {
            return true;
        }
        (st.st_dev as u64, st.st_ino) == (null.dev(), null.ino())
    }

    fn send_errors_to(&self, file: &File) {
        // SAFETY: both descriptors are open; the error output becomes another of the file's.
        unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) };
    }

    fn close_output(&self) {
        let Ok(null) = File::options().write(true).open("/dev/null") else { return };
        // SAFETY: both descriptors are open; the output becomes another of the file's.
        unsafe { libc::dup2(null.as_raw_fd(), libc::STDOUT_FILENO) };
    }

    fn local_time(&self) -> [i32; 6] {
        // SAFETY: time and localtime_r only write into what they are given.
        let tm = unsafe {
            let t = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&t, &mut tm);
            tm
        };
        [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec]
    }

    fn usage(&self) -> Usage {
        // SAFETY: getrusage only writes into `ru`.
        let ru = unsafe {
            let mut ru: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut ru);
            ru
        };
        let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
        Usage { peak_memory: ru.ru_maxrss as u64 * S::MEMORY_UNIT, user: seconds(ru.ru_utime), system: seconds(ru.ru_stime) }
    }
}

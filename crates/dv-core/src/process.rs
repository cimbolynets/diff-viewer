//! Starting a process that runs for as long as something else wants.

use std::process::Command;

/// Makes `cmd`'s process keep no descriptor but those it is given. On macOS std makes a pipe and
/// only then marks it close-on-exec: a process started from another thread meanwhile gets the
/// pipe's ends, and whoever reads that pipe to its end waits for as long as the process runs.
/// One that runs until it is let go (a reader of objects, a language server, an editor) would
/// keep them for good.
pub fn own_descriptors_only(cmd: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    // Counted before the fork: after it only async-signal-safe calls may run.
    let max = unsafe { libc::getdtablesize() }.clamp(3, 1 << 16);
    // SAFETY: `fcntl` is async-signal-safe, and nothing is allocated. Its standard streams are
    // in place by then; std's own pipe for an exec error is close-on-exec already.
    unsafe {
        cmd.pre_exec(move || {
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

/// Whether what `start` starts keeps no pipe that was open as it started. A pipe without
/// close-on-exec (as another thread's is a moment after it was made) is open while `start` runs;
/// the pipe's end must come within a few seconds after, while what was started runs on (other
/// threads' processes can hold it that long). For tests.
pub fn leaves_pipes_alone(start: impl FnOnce()) -> bool {
    use std::time::{Duration, Instant};
    let mut fds = [0; 2];
    // SAFETY: plain calls on the descriptors made, read and closed here.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    start();
    unsafe {
        libc::close(fds[1]);
        libc::fcntl(fds[0], libc::F_SETFL, libc::O_NONBLOCK);
    }
    let until = Instant::now() + Duration::from_secs(3);
    let end = loop {
        let mut byte = 0u8;
        let n = unsafe { libc::read(fds[0], (&mut byte as *mut u8).cast(), 1) };
        if n == 0 || Instant::now() > until {
            break n == 0;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    unsafe { libc::close(fds[0]) };
    end
}

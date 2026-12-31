//! For the tests of what starts processes.

use std::time::{Duration, Instant};

/// Whether what `start` starts keeps no pipe that was open as it started. A pipe without
/// close-on-exec (as another thread's is a moment after it was made) is open while `start` runs;
/// the pipe's end must come within a few seconds after, while what was started runs on (other
/// threads' processes can hold it that long).
pub fn leaves_pipes_alone(start: impl FnOnce()) -> bool {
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

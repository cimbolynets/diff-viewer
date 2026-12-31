//! What [`dv_platform::Allocator`] promises, where it isn't the system's own.
#![cfg(target_os = "linux")]

#[global_allocator]
static ALLOCATOR: dv_platform::Allocator = dv_platform::Allocator;

/// Each thread that reads a diff allocates much for it, and a small part of that stays.
#[test]
fn what_many_threads_free_goes_back_to_the_system() {
    const PIECES: usize = 1 << 14;
    let memory = || {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find_map(|l| l.strip_prefix("RssAnon:")).unwrap();
        line.trim().trim_end_matches(" kB").parse::<usize>().unwrap() << 10
    };
    let all = std::sync::Barrier::new(33);
    std::thread::scope(|s| {
        for _ in 0..32 {
            s.spawn(|| {
                let pieces: Vec<Box<[u8; 512]>> = (0..PIECES).map(|i| Box::new([i as u8; 512])).collect();
                all.wait();
                all.wait();
                let kept: Vec<_> = pieces.into_iter().step_by(1024).collect();
                all.wait();
                all.wait();
                drop(kept);
            });
        }
        all.wait();
        let most = memory();
        all.wait();
        all.wait();
        let begun = std::time::Instant::now();
        while memory() > most / 2 && begun.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let left = memory();
        all.wait();
        assert!(most > 32 * PIECES * 512 && left <= most / 2, "{} MB of {} MB are left", left >> 20, most >> 20);
    });
}

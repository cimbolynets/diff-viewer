//! What a search holds while it runs. Alone in its binary: the allocator counts every thread.

use dv_core::search::{SearchOptions, matcher, search_diff};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            PEAK.fetch_max(NOW.fetch_add(layout.size(), Relaxed) + layout.size(), Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        NOW.fetch_sub(layout.size(), Relaxed);
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn a_search_holds_about_its_limit_however_much_it_finds() {
    // 128 minified files, each a line of 100,000 matches.
    let line = "a".repeat(100_000);
    let mut patch = String::new();
    for i in 0..128 {
        write!(patch, "diff --git a/f{i}.js b/f{i}.js\nnew file mode 100644\n--- /dev/null\n+++ b/f{i}.js\n@@ -0,0 +1 @@\n+{line}\n").unwrap();
    }
    let diff = dv_core::parse::parse(patch.as_bytes()).unwrap();
    let order: Vec<u32> = (0..128).collect();
    let opts = SearchOptions { limit: 100_000, ..Default::default() };
    let re = matcher("a", opts).unwrap().unwrap();
    // Its threads started.
    search_diff(&diff, &order, &re, SearchOptions { limit: 10, ..opts });

    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let r = search_diff(&diff, &order, &re, opts);
    let held = PEAK.load(Relaxed) - before;
    assert!(r.more && r.matches.len() == 100_000 && r.files.len() == 1);
    // The result is 2.4 MB (its matches in order and by line, 12 bytes each); a batch of files
    // holds up to eight times the limit.
    assert!(held < 16 << 20, "held {} MB", held >> 20);
}

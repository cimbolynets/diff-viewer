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

/// One test at a time: each counts what all threads hold.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What `search` holds at most while it runs, past what was held before.
fn held_by<T>(search: impl FnOnce() -> T) -> (T, usize) {
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let r = search();
    (r, PEAK.load(Relaxed) - before)
}

fn new_file(patch: &mut String, i: usize, line: &str) {
    write!(patch, "diff --git a/f{i}.js b/f{i}.js\nnew file mode 100644\n--- /dev/null\n+++ b/f{i}.js\n@@ -0,0 +1 @@\n+{line}\n").unwrap();
}

#[test]
fn a_search_holds_about_its_limit_however_much_it_finds() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    // 128 minified files, each a line of 100,000 matches.
    let line = "a".repeat(100_000);
    let mut patch = String::new();
    for i in 0..128 {
        new_file(&mut patch, i, &line);
    }
    let diff = dv_core::parse::parse(patch.as_bytes()).unwrap();
    let order: Vec<u32> = (0..128).collect();
    let opts = SearchOptions { limit: 100_000, ..Default::default() };
    let re = matcher("a", opts).unwrap().unwrap();
    // Its threads started.
    search_diff(&diff, &order, &re, SearchOptions { limit: 10, ..opts }, || true);

    let (r, held) = held_by(|| search_diff(&diff, &order, &re, opts, || true));
    assert!(r.more && r.matches.len() == 100_000 && r.files.len() == 1);
    // The result is 2.4 MB (its matches in order and by line, 12 bytes each); a batch of files
    // holds up to eight times the limit.
    assert!(held < 16 << 20, "held {} MB", held >> 20);
}

#[test]
fn a_batch_of_files_each_a_match_past_what_is_left_holds_about_the_limit() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    // The batches of 128 to 8,192 files: the first file has all but 255 of the limit. In the next
    // batch, of 16,384 files, each has 256.
    let mut patch = String::new();
    new_file(&mut patch, 0, &"a".repeat(100_000 - 255));
    for i in 1..16_256 {
        new_file(&mut patch, i, "b");
    }
    let dense = "a".repeat(256);
    for i in 16_256..32_640 {
        new_file(&mut patch, i, &dense);
    }
    let diff = dv_core::parse::parse(patch.as_bytes()).unwrap();
    let order: Vec<u32> = (0..32_640).collect();
    let opts = SearchOptions { limit: 100_000, ..Default::default() };
    let re = matcher("a", opts).unwrap().unwrap();
    search_diff(&diff, &order, &re, SearchOptions { limit: 10, ..opts }, || true);

    let (r, held) = held_by(|| search_diff(&diff, &order, &re, opts, || true));
    assert!(r.more && r.matches.len() == 100_000);
    assert!(held < 16 << 20, "held {} MB", held >> 20);
}

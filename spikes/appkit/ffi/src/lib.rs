//! C ABI over `dv-core` and `dv-bench` for the AppKit spike (see `dv.h`).
//!
//! Pull-based: Swift asks for the rows it is about to draw. Every function must be called
//! from the thread that called `dv_open` (the main thread). Pointers handed out are either
//! owned by the document (valid until `dv_close`) or by per-call scratch buffers (valid
//! until the next call of the same function), as documented in `dv.h`.

use dv_bench::theme::{self, Run};
use dv_bench::{Bench, ROW_HEIGHT, WINDOW_SIZE};
use dv_core::model::FileStatus;
use dv_core::search::{SearchOptions, SearchResult, search};
use dv_core::tree::{FileTree, TreeRow, TreeRowKind};
use dv_core::{DiffDocument, RowKind};
use std::collections::HashSet;
use std::time::Instant;

pub struct DvApp {
    doc: DiffDocument,
    tree: Vec<TreeRow>,
    bench: Option<Bench>,
    query: String,
    search: SearchResult,
    /// Formatted text of the last `dv_row` call (hunk and card labels).
    text: String,
    /// Runs of the last `dv_row` call.
    runs: Vec<DvRun>,
    /// Start of the frame being built (bench mode), for `Bench::record_work`.
    work_start: Option<Instant>,
}

#[repr(C)]
pub struct DvTheme {
    pub row_height: f32,
    pub window_width: f32,
    pub window_height: f32,
    pub font_ui_size: f32,
    pub font_mono_size: f32,
    pub gutter_width: f32,
    pub sign_width: f32,
    pub side_panel_width: f32,
    pub top_bar_height: f32,
    pub tree_indent: f32,
    pub bg_window: u32,
    pub bg_panel: u32,
    pub bg_bar: u32,
    pub bg_file_header: u32,
    pub bg_hunk_header: u32,
    pub bg_input: u32,
    pub border: u32,
    pub fg_text: u32,
    pub fg_dim: u32,
    pub fg_line_no: u32,
    pub fg_hunk: u32,
    pub fg_add_count: u32,
    pub fg_del_count: u32,
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub enum DvRowKind {
    FileHeader = 0,
    HunkHeader = 1,
    Line = 2,
    Card = 3,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DvRun {
    /// Byte range into the row text.
    pub start: u32,
    pub end: u32,
    /// The same range in UTF-16 code units (for NSString / Core Text).
    pub start16: u32,
    pub end16: u32,
    pub fg: u32,
    pub bg: u32,
    pub has_bg: bool,
}

#[repr(C)]
pub struct DvRow {
    pub kind: DvRowKind,
    pub file: u32,
    pub old_no: u32,
    pub new_no: u32,
    pub row_bg: u32,
    pub gutter_bg: u32,
    pub has_row_bg: bool,
    pub has_gutter_bg: bool,
    pub sign: *const u8,
    pub sign_len: usize,
    pub text: *const u8,
    pub text_len: usize,
    pub runs: *const DvRun,
    pub run_count: usize,
}

#[repr(C)]
pub struct DvFile {
    pub path: *const u8,
    pub path_len: usize,
    pub dir_len: usize,
    pub status: u8,
    pub status_color: u32,
    pub additions: u32,
    pub deletions: u32,
}

#[repr(C)]
pub struct DvTreeRow {
    pub depth: u32,
    pub is_dir: bool,
    pub file: u32,
    pub label: *const u8,
    pub label_len: usize,
    pub additions: u64,
    pub deletions: u64,
    pub status: u8,
    pub status_color: u32,
}

#[repr(C)]
pub struct DvFrame {
    pub top_row: f64,
    pub query: *const u8,
    pub query_len: usize,
    pub done: bool,
}

unsafe fn app<'a>(p: *const DvApp) -> &'a DvApp {
    unsafe { &*p }
}

unsafe fn app_mut<'a>(p: *mut DvApp) -> &'a mut DvApp {
    unsafe { &mut *p }
}

/// Starts the benchmark clock (if `DV_BENCH_OUT` is set), loads the fixture diff and
/// builds the file tree. Returns NULL (after printing the error) if loading fails.
#[unsafe(no_mangle)]
pub extern "C" fn dv_open() -> *mut DvApp {
    let mut bench = Bench::from_env("appkit");
    let (repo, spec) = dv_bench::fixture();
    let (doc, timings) = match DiffDocument::load(&repo, &spec) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("spike-appkit: cannot load the fixture diff: {e}");
            return std::ptr::null_mut();
        }
    };
    if let Some(b) = bench.as_mut() {
        b.loaded(timings, doc.rows.len());
    }
    let tree = FileTree::build(&doc.diff).rows(&doc.diff, &HashSet::new());
    Box::into_raw(Box::new(DvApp {
        doc,
        tree,
        bench,
        query: String::new(),
        search: SearchResult::default(),
        text: String::new(),
        runs: Vec::new(),
        work_start: None,
    }))
}

/// # Safety
/// `p` must come from `dv_open` and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_close(p: *mut DvApp) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dv_theme() -> DvTheme {
    DvTheme {
        row_height: ROW_HEIGHT,
        window_width: WINDOW_SIZE.0,
        window_height: WINDOW_SIZE.1,
        font_ui_size: theme::FONT_UI_SIZE,
        font_mono_size: theme::FONT_MONO_SIZE,
        gutter_width: theme::GUTTER_WIDTH,
        sign_width: theme::SIGN_WIDTH,
        side_panel_width: theme::SIDE_PANEL_WIDTH,
        top_bar_height: theme::TOP_BAR_HEIGHT,
        tree_indent: theme::TREE_INDENT,
        bg_window: theme::BG_WINDOW,
        bg_panel: theme::BG_PANEL,
        bg_bar: theme::BG_BAR,
        bg_file_header: theme::BG_FILE_HEADER,
        bg_hunk_header: theme::BG_HUNK_HEADER,
        bg_input: theme::BG_INPUT,
        border: theme::BORDER,
        fg_text: theme::FG_TEXT,
        fg_dim: theme::FG_DIM,
        fg_line_no: theme::FG_LINE_NO,
        fg_hunk: theme::FG_HUNK,
        fg_add_count: theme::FG_ADD_COUNT,
        fg_del_count: theme::FG_DEL_COUNT,
    }
}

/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_is_bench(p: *const DvApp) -> bool {
    unsafe { app(p) }.bench.is_some()
}

/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_row_count(p: *const DvApp) -> u32 {
    unsafe { app(p) }.doc.rows.len() as u32
}

fn status_letter(s: FileStatus) -> u8 {
    s.letter() as u8
}

/// Converts the byte ranges of `runs` (sorted, non-overlapping) to UTF-16 offsets.
fn convert_runs(text: &str, runs: &[Run], out: &mut Vec<DvRun>) {
    out.clear();
    let ascii = text.is_ascii();
    let (mut byte, mut u16) = (0usize, 0u32);
    let mut to16 = |target: u32| -> u32 {
        if ascii {
            return target;
        }
        let t = target as usize;
        if t < byte {
            (byte, u16) = (0, 0);
        }
        u16 += text[byte..t].chars().map(|c| c.len_utf16() as u32).sum::<u32>();
        byte = t;
        u16
    };
    for r in runs {
        let (start16, end16) = (to16(r.start), to16(r.end));
        out.push(DvRun {
            start: r.start,
            end: r.end,
            start16,
            end16,
            fg: r.fg,
            bg: r.bg.unwrap_or(0),
            has_bg: r.bg.is_some(),
        });
    }
}

/// Fills `out` for diff row `row`. Line text and the sign point into the document; hunk
/// and card text and the runs point into scratch buffers valid until the next `dv_row`.
///
/// # Safety
/// `p` must come from `dv_open`; `out` must be valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_row(p: *mut DvApp, row: u32, out: *mut DvRow) -> bool {
    let a = unsafe { app_mut(p) };
    let out = unsafe { &mut *out };
    let Some(&r) = a.doc.rows.get(row as usize) else { return false };
    *out = DvRow {
        kind: DvRowKind::FileHeader,
        file: r.file,
        old_no: 0,
        new_no: 0,
        row_bg: 0,
        gutter_bg: 0,
        has_row_bg: false,
        has_gutter_bg: false,
        sign: std::ptr::null(),
        sign_len: 0,
        text: std::ptr::null(),
        text_len: 0,
        runs: std::ptr::null(),
        run_count: 0,
    };
    let DvApp { doc, search, text, runs, .. } = a;
    match r.kind {
        RowKind::FileHeader => {}
        RowKind::HunkHeader => {
            out.kind = DvRowKind::HunkHeader;
            text.clear();
            text.push_str(&doc.hunk_label(&r));
            text.push(' ');
            text.push_str(doc.row_text(&r));
            (out.text, out.text_len) = (text.as_ptr(), text.len());
        }
        RowKind::Card => {
            out.kind = DvRowKind::Card;
            *text = doc.card_label(r.file as usize);
            (out.text, out.text_len) = (text.as_ptr(), text.len());
        }
        RowKind::Line => {
            out.kind = DvRowKind::Line;
            let li = r.index as usize;
            let line = &doc.diff.lines[li];
            let t = doc.display_text(li);
            let (row_bg, gutter_bg, sign) = theme::line_colors(line.kind);
            let rs = theme::runs(t, doc.highlights.line(li), doc.emphasis[li], theme::emphasis_bg(line.kind), search.for_line(li as u32));
            convert_runs(t, &rs, runs);
            out.old_no = line.old_no;
            out.new_no = line.new_no;
            (out.row_bg, out.has_row_bg) = (row_bg.unwrap_or(0), row_bg.is_some());
            (out.gutter_bg, out.has_gutter_bg) = (gutter_bg.unwrap_or(0), gutter_bg.is_some());
            (out.sign, out.sign_len) = (sign.as_ptr(), sign.len());
            (out.text, out.text_len) = (t.as_ptr(), t.len());
            (out.runs, out.run_count) = (runs.as_ptr(), runs.len());
        }
    }
    true
}

/// # Safety
/// `p` must come from `dv_open`; `out` must be valid for writes. The path stays valid
/// until `dv_close`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_file(p: *const DvApp, file: u32, out: *mut DvFile) -> bool {
    let a = unsafe { app(p) };
    let Some(f) = a.doc.diff.files.get(file as usize) else { return false };
    let path = f.path();
    let dir_len = path.rfind('/').map(|i| i + 1).unwrap_or(0);
    unsafe {
        *out = DvFile {
            path: path.as_ptr(),
            path_len: path.len(),
            dir_len,
            status: status_letter(f.status),
            status_color: theme::status(f.status),
            additions: f.additions,
            deletions: f.deletions,
        };
    }
    true
}

/// Row index of `file`'s header.
///
/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_file_row(p: *const DvApp, file: u32) -> u32 {
    unsafe { app(p) }.doc.file_rows.get(file as usize).copied().unwrap_or(0)
}

/// File whose section contains `row` (for the sticky header).
///
/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_file_at_row(p: *const DvApp, row: u32) -> u32 {
    unsafe { app(p) }.doc.file_at_row(row as usize) as u32
}

/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_tree_count(p: *const DvApp) -> u32 {
    unsafe { app(p) }.tree.len() as u32
}

/// # Safety
/// `p` must come from `dv_open`; `out` must be valid for writes. The label stays valid
/// until `dv_close`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_tree_row(p: *const DvApp, index: u32, out: *mut DvTreeRow) -> bool {
    let a = unsafe { app(p) };
    let Some(r) = a.tree.get(index as usize) else { return false };
    let (is_dir, file, status, status_color) = match r.kind {
        TreeRowKind::Dir { .. } => (true, 0, 0, 0),
        TreeRowKind::File { file } => {
            let s = a.doc.diff.files[file].status;
            (false, file as u32, status_letter(s), theme::status(s))
        }
    };
    unsafe {
        *out = DvTreeRow {
            depth: r.depth,
            is_dir,
            file,
            label: r.label.as_ptr(),
            label_len: r.label.len(),
            additions: r.additions,
            deletions: r.deletions,
            status,
            status_color,
        };
    }
    true
}

/// Sets the search query; runs the search only when it changed. Returns whether it changed.
///
/// # Safety
/// `p` must come from `dv_open`; `query` must point to `len` bytes of UTF-8 (or be NULL
/// with `len == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_set_query(p: *mut DvApp, query: *const u8, len: usize) -> bool {
    let a = unsafe { app_mut(p) };
    let bytes = if len == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(query, len) } };
    let Ok(q) = std::str::from_utf8(bytes) else { return false };
    if q == a.query {
        return false;
    }
    a.query.clear();
    a.query.push_str(q);
    a.search = search(&a.doc, q, SearchOptions::default()).unwrap_or_default();
    true
}

/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_match_count(p: *const DvApp) -> u64 {
    unsafe { app(p) }.search.matches.len() as u64
}

/// Benchmark frame: call once per display frame before updating the view. Returns false
/// when not benchmarking. When `out->done` is set the report is written: exit.
///
/// # Safety
/// `p` must come from `dv_open`; `out` must be valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_bench_frame(p: *mut DvApp, out: *mut DvFrame) -> bool {
    let a = unsafe { app_mut(p) };
    let Some(b) = a.bench.as_mut() else { return false };
    let s = b.frame();
    a.work_start = Some(Instant::now());
    unsafe {
        *out = DvFrame { top_row: s.top_row, query: s.query.as_ptr(), query_len: s.query.len(), done: s.done };
    }
    true
}

/// Benchmark: the frame started by the last `dv_bench_frame` is laid out and painted
/// (records the work time once per frame; later calls are ignored).
///
/// # Safety
/// `p` must come from `dv_open`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_bench_frame_end(p: *mut DvApp) {
    let a = unsafe { app_mut(p) };
    if let (Some(b), Some(t)) = (a.bench.as_mut(), a.work_start.take()) {
        b.record_work(t.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets() {
        let text = "é = \"😀\";";
        let runs = theme::runs(text, &[], [0, 0], 0, &[dv_core::Match { row: 0, start: 5, end: 10 }]);
        let mut out = Vec::new();
        convert_runs(text, &runs, &mut out);
        let r: Vec<_> = out.iter().map(|r| (r.start16, r.end16, r.has_bg)).collect();
        // é is 2 bytes / 1 unit, 😀 is 4 bytes / 2 units: bytes 5..10 are units 4..7.
        assert_eq!(r, vec![(0, 4, false), (4, 7, true), (7, 9, false)]);
    }
}

//! Process-wide state the QML-instantiated QObjects read: the document is loaded before
//! the engine starts and never changes; the bench harness lives on the GUI thread.

use dv_bench::{Bench, FrameState};
use dv_core::DiffDocument;
use dv_core::tree::{FileTree, TreeRow};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::OnceLock;

pub struct Data {
    pub doc: DiffDocument,
    pub tree: Vec<TreeRow>,
}

static DATA: OnceLock<Data> = OnceLock::new();

thread_local! {
    static BENCH: RefCell<Option<Bench>> = const { RefCell::new(None) };
    static BENCHMARKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn init(doc: DiffDocument, bench: Option<Bench>) {
    let tree = FileTree::build(&doc.diff).rows(&doc.diff, &HashSet::new());
    if DATA.set(Data { doc, tree }).is_err() {
        panic!("app::init called twice");
    }
    BENCHMARKING.with(|b| b.set(bench.is_some()));
    BENCH.with(|b| *b.borrow_mut() = bench);
}

pub fn data() -> &'static Data {
    DATA.get().expect("document is loaded before the QML engine starts")
}

pub fn benchmarking() -> bool {
    BENCHMARKING.with(|b| b.get())
}

/// Advances the benchmark by one frame (`None` in interactive mode).
pub fn bench_frame() -> Option<FrameState> {
    BENCH.with(|b| b.borrow_mut().as_mut().map(Bench::frame))
}

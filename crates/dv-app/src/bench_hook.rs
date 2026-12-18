//! `--features bench`: lets `bench-run` drive the app through the same scripted scenario
//! as the UI prototypes (scroll, fling, jumps, search) and record frame timings.

use dv_bench::{Bench, FrameState};
use dv_core::doc::LoadTimings;
use std::cell::RefCell;

thread_local! {
    static BENCH: RefCell<Option<Bench>> = const { RefCell::new(None) };
}

/// Starts a run when `DV_BENCH_OUT` is set; returns whether one is active.
pub fn install() -> bool {
    let bench = Bench::from_env("dv");
    let active = bench.is_some();
    BENCH.with(|b| *b.borrow_mut() = bench);
    active
}

pub fn active() -> bool {
    BENCH.with(|b| b.borrow().is_some())
}

pub fn loaded(timings: LoadTimings, rows: usize) {
    BENCH.with(|b| {
        if let Some(b) = b.borrow_mut().as_mut() {
            b.loaded(timings, rows);
        }
    });
}

/// The scenario's state for this frame (call once per frame).
pub fn frame() -> Option<FrameState> {
    BENCH.with(|b| b.borrow_mut().as_mut().map(|b| b.frame()))
}

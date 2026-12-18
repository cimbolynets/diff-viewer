//! Framework-independent benchmark harness for UI prototypes.
//!
//! A prototype calls [`Bench::frame`] once per rendered frame and applies the returned
//! [`FrameState`] (scroll position in rows, search query). When the scenario ends the
//! harness writes a JSON report and the prototype exits.
//!
//! Environment:
//! - `DV_BENCH_OUT`: report path. Without it there is no benchmark (normal interactive run).
//! - `DV_BENCH_T0`: spawn time in ns since the Unix epoch (set by `bench-run`).
//! - `DV_BENCH_LABEL`: free-form label copied into the report (e.g. the throttle tier).
//! - `DV_REPO`, `DV_BASE`, `DV_TARGET`: the diff to load (see [`fixture`]).

pub mod theme;

use dv_core::{DiffSpec, LoadTimings, Repo};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Uniform row height every prototype uses, in logical pixels.
pub const ROW_HEIGHT: f32 = 20.0;
/// Window size every prototype opens with, in logical pixels.
pub const WINDOW_SIZE: (f32, f32) = (1440.0, 900.0);
/// Query used during the search phase.
pub const SEARCH_QUERY: &str = "const";

/// The diff to load: `DV_REPO` (default: the vite clone in `bench/repos`),
/// `DV_BASE`/`DV_TARGET` (default `v5.0.0...v6.0.0`).
pub fn fixture() -> (Repo, DiffSpec) {
    let repo = std::env::var("DV_REPO").unwrap_or_else(|_| {
        let manifest = env!("CARGO_MANIFEST_DIR");
        format!("{manifest}/../../bench/repos/vite")
    });
    let base = std::env::var("DV_BASE").unwrap_or_else(|_| "v5.0.0".into());
    let target = std::env::var("DV_TARGET").unwrap_or_else(|_| "v6.0.0".into());
    (Repo::new(repo), DiffSpec::merge_base(&base, &target))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Scroll,
    Fling,
    Jumps,
    Search,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Scroll => "scroll",
            Phase::Fling => "fling",
            Phase::Jumps => "jumps",
            Phase::Search => "search",
        }
    }
}

/// (phase, duration in seconds). Scroll speeds are in rows per second.
const SCENARIO: &[(Phase, f64)] = &[
    (Phase::Idle, 1.0),
    (Phase::Scroll, 5.0),
    (Phase::Fling, 3.0),
    (Phase::Jumps, 2.0),
    (Phase::Search, 4.0),
];
/// 3,000 px/s: a fast trackpad scroll.
const SCROLL_ROWS_PER_S: f64 = 150.0;
/// 30,000 px/s: dragging the scrollbar / a hard fling; mostly new rows every frame.
const FLING_ROWS_PER_S: f64 = 1500.0;

#[derive(Clone, Debug, PartialEq)]
pub struct FrameState {
    /// Fractional index of the row at the top of the viewport.
    pub top_row: f64,
    /// Search query to show highlights for (empty = none).
    pub query: &'static str,
    /// The scenario finished and the report was written: exit now.
    pub done: bool,
}

pub struct Bench {
    out: PathBuf,
    label: String,
    framework: String,
    t0_ns: Option<u128>,
    main_start: Instant,
    start: Option<Instant>,
    last: Option<Instant>,
    total_rows: usize,
    load: Option<LoadTimings>,
    ttff: Option<Duration>,
    rng: u64,
    jump_row: f64,
    intervals: Vec<(Phase, f64)>,
    work: Vec<(Phase, f64)>,
    phase_now: Phase,
    finished: bool,
}

impl Bench {
    /// `None` unless `DV_BENCH_OUT` is set. Call as early as possible in `main`.
    pub fn from_env(framework: &str) -> Option<Bench> {
        let out = std::env::var_os("DV_BENCH_OUT")?;
        Some(Bench {
            out: out.into(),
            label: std::env::var("DV_BENCH_LABEL").unwrap_or_default(),
            framework: framework.to_owned(),
            t0_ns: std::env::var("DV_BENCH_T0").ok().and_then(|v| v.parse().ok()),
            main_start: Instant::now(),
            start: None,
            last: None,
            total_rows: 0,
            load: None,
            ttff: None,
            rng: 0x9E37_79B9_7F4A_7C15,
            jump_row: 0.0,
            intervals: Vec::new(),
            work: Vec::new(),
            phase_now: Phase::Idle,
            finished: false,
        })
    }

    /// Record how long loading the document took and how many rows it has.
    pub fn loaded(&mut self, timings: LoadTimings, total_rows: usize) {
        self.load = Some(timings);
        self.total_rows = total_rows;
    }

    /// Call once per rendered frame, before laying out the diff view.
    pub fn frame(&mut self) -> FrameState {
        let now = Instant::now();
        if self.ttff.is_none() {
            self.ttff = Some(self.since_spawn(now));
        }
        let start = *self.start.get_or_insert(now);
        if let Some(last) = self.last {
            self.intervals.push((self.phase_now, (now - last).as_secs_f64() * 1000.0));
        }
        self.last = Some(now);

        let t = (now - start).as_secs_f64();
        let mut acc = 0.0;
        let mut found = None;
        for &(p, d) in SCENARIO {
            if t < acc + d {
                found = Some((p, t - acc));
                break;
            }
            acc += d;
        }
        let max_top = self.total_rows.saturating_sub(40) as f64;
        let Some((phase, pt)) = found else {
            if !self.finished {
                self.finished = true;
                self.write_report();
            }
            return FrameState { top_row: 0.0, query: "", done: true };
        };
        self.phase_now = phase;
        let (top_row, query) = match phase {
            Phase::Idle => (0.0, ""),
            Phase::Scroll => (pt * SCROLL_ROWS_PER_S, ""),
            Phase::Fling => (5.0 * SCROLL_ROWS_PER_S + pt * FLING_ROWS_PER_S, ""),
            Phase::Jumps => {
                // xorshift: a new random position every frame.
                self.rng ^= self.rng << 13;
                self.rng ^= self.rng >> 7;
                self.rng ^= self.rng << 17;
                self.jump_row = (self.rng % (max_top.max(1.0) as u64)) as f64;
                (self.jump_row, "")
            }
            Phase::Search => (pt * SCROLL_ROWS_PER_S, SEARCH_QUERY),
        };
        FrameState { top_row: top_row.min(max_top).max(0.0), query, done: false }
    }

    /// Optional: time the prototype spent building/painting the last frame.
    pub fn record_work(&mut self, d: Duration) {
        self.work.push((self.phase_now, d.as_secs_f64() * 1000.0));
    }

    fn since_spawn(&self, now: Instant) -> Duration {
        match self.t0_ns {
            Some(t0) => {
                let now_ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
                Duration::from_nanos(now_ns.saturating_sub(t0) as u64)
            }
            None => now - self.main_start,
        }
    }

    fn write_report(&self) {
        let mut phases = Vec::new();
        let idle: Vec<f64> = self.intervals.iter().filter(|(p, _)| *p == Phase::Idle).map(|x| x.1).collect();
        let vsync = median(&idle).unwrap_or(1000.0 / 60.0);
        for &(p, _) in SCENARIO {
            let v: Vec<f64> = self.intervals.iter().filter(|(q, _)| *q == p).map(|x| x.1).collect();
            let w: Vec<f64> = self.work.iter().filter(|(q, _)| *q == p).map(|x| x.1).collect();
            phases.push(PhaseStats::new(p.name(), &v, &w, vsync));
        }
        let (rss, user, sys) = rusage();
        let report = Report {
            framework: self.framework.clone(),
            label: self.label.clone(),
            rows: self.total_rows,
            vsync_ms: vsync,
            ttff_ms: self.ttff.map(|d| d.as_secs_f64() * 1000.0),
            load_git_ms: self.load.map(|l| l.git.as_secs_f64() * 1000.0),
            load_parse_ms: self.load.map(|l| l.parse.as_secs_f64() * 1000.0),
            load_prepare_ms: self.load.map(|l| l.prepare.as_secs_f64() * 1000.0),
            rss_peak_mb: rss as f64 / (1024.0 * 1024.0),
            cpu_user_s: user,
            cpu_sys_s: sys,
            phases,
        };
        let json = serde_json::to_string_pretty(&report).expect("serialize report");
        std::fs::write(&self.out, json).expect("write bench report");
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub framework: String,
    pub label: String,
    pub rows: usize,
    pub vsync_ms: f64,
    pub ttff_ms: Option<f64>,
    pub load_git_ms: Option<f64>,
    pub load_parse_ms: Option<f64>,
    pub load_prepare_ms: Option<f64>,
    pub rss_peak_mb: f64,
    pub cpu_user_s: f64,
    pub cpu_sys_s: f64,
    pub phases: Vec<PhaseStats>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhaseStats {
    pub phase: String,
    pub frames: usize,
    pub fps: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    /// Share of frame intervals longer than 1.5 × vsync (visible hitches).
    pub janky_pct: f64,
    pub work_p50_ms: Option<f64>,
    pub work_p95_ms: Option<f64>,
}

impl PhaseStats {
    fn new(name: &str, v: &[f64], work: &[f64], vsync: f64) -> PhaseStats {
        let total: f64 = v.iter().sum();
        let janky = v.iter().filter(|&&x| x > vsync * 1.5).count();
        PhaseStats {
            phase: name.to_owned(),
            frames: v.len(),
            fps: if total > 0.0 { v.len() as f64 * 1000.0 / total } else { 0.0 },
            p50_ms: pct(v, 50.0),
            p95_ms: pct(v, 95.0),
            p99_ms: pct(v, 99.0),
            max_ms: v.iter().cloned().fold(0.0, f64::max),
            janky_pct: if v.is_empty() { 0.0 } else { janky as f64 * 100.0 / v.len() as f64 },
            work_p50_ms: (!work.is_empty()).then(|| pct(work, 50.0)),
            work_p95_ms: (!work.is_empty()).then(|| pct(work, 95.0)),
        }
    }
}

pub fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let k = ((p / 100.0) * (s.len() - 1) as f64).round() as usize;
    s[k.min(s.len() - 1)]
}

pub fn median(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| pct(v, 50.0))
}

/// (peak RSS in bytes, user CPU s, system CPU s) for this process.
fn rusage() -> (u64, f64, f64) {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    // ru_maxrss is bytes on macOS, kilobytes on Linux.
    let rss = if cfg!(target_os = "macos") { ru.ru_maxrss as u64 } else { ru.ru_maxrss as u64 * 1024 };
    (rss, tv(ru.ru_utime), tv(ru.ru_stime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles() {
        let v: Vec<f64> = (1..=100).map(|x| x as f64).collect();
        assert_eq!(pct(&v, 50.0), 51.0);
        assert_eq!(pct(&v, 99.0), 99.0);
        assert_eq!(pct(&[], 50.0), 0.0);
    }

    #[test]
    fn phase_stats_counts_hitches() {
        let s = PhaseStats::new("x", &[16.7, 16.7, 40.0, 16.7], &[], 16.7);
        assert_eq!(s.frames, 4);
        assert_eq!(s.janky_pct, 25.0);
    }
}

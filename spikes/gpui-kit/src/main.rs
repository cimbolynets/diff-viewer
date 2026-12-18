//! GPUI Kit spike: the whole fixture diff in GPUI Kit's ready-made read-only diff view
//! (`gpui_component::diff`), measured as-is with the shared benchmark protocol
//! (see spikes/README.md). There is no top bar or file tree: the Kit's `Diff` fills the
//! window, with the Kit's own header, gutter, colors, word diff and syntax highlighting.
//!
//! The Kit owns the diff's scroll state privately, so the benchmark scrolls it the way a
//! user does: one synthetic precise (pixel) scroll-wheel event per frame over the diff.
//! Search matches are painted with the Kit's span highlights; the Kit has no search of
//! its own, so the spike finds them in the Kit's parsed lines.
//!
//! Environment besides the harness's: `DV_KIT_QUERY` (interactive: a query to highlight),
//! `DV_KIT_TRACE=1` (log where the viewport is and the window state, to stderr).

use dv_bench::{Bench, ROW_HEIGHT, WINDOW_SIZE};
use dv_core::LoadTimings;
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Focusable as _, IntoElement, Modifiers, ParentElement as _,
    PlatformInput, Render, ScrollDelta, ScrollEvent, ScrollSource, Styled as _, TaskExt as _, TouchPhase, Window,
    WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};
use gpui_component::diff::{Diff, DiffEvent, DiffFile, DiffSide, DiffSpanHighlight, DiffState};
use gpui_component::{ActiveTheme as _, Root, Theme, ThemeMode};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

struct Spike {
    state: Entity<DiffState>,
    bench: Option<Bench>,
    /// The harness's row and the pixel offset of the frame the Kit was last asked to show.
    top_row: f64,
    target_px: f64,
    query: String,
    matches: Rc<Vec<DiffSpanHighlight>>,
    trace: Option<Trace>,
}

impl Spike {
    fn set_query(&mut self, query: &str, cx: &App) {
        if query == self.query {
            return;
        }
        let t = Instant::now();
        self.query = query.to_owned();
        self.matches = Rc::new(search(self.state.read(cx).files(), query));
        if self.trace.is_some() {
            eprintln!("[trace] search {query:?}: {} matches in {:?}", self.matches.len(), t.elapsed());
        }
    }
}

impl Render for Spike {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The Kit takes every highlight on each render and indexes them by line.
        let diff = Diff::new(&self.state).span_highlights(self.matches.iter().cloned()).size_full();
        div().size_full().bg(cx.theme().background).child(diff)
    }
}

/// Case-insensitive literal search over every line of the patch, like
/// `dv_core::search` with default options.
fn search(files: &[DiffFile], query: &str) -> Vec<DiffSpanHighlight> {
    if query.is_empty() {
        return Vec::new();
    }
    let re = regex::RegexBuilder::new(&regex::escape(query)).case_insensitive(true).build().expect("literal");
    let mut out = Vec::new();
    for file in files {
        for (position, text) in file.source_lines() {
            for m in re.find_iter(text) {
                out.push(DiffSpanHighlight::new(position.clone(), m.range()));
            }
        }
    }
    out
}

/// Benchmark driver: runs at the start of every frame, before it is laid out.
fn drive(window: &Window, spike: Entity<Spike>) {
    window.on_next_frame(move |window, cx| {
        let delta = spike.update(cx, |this, cx| {
            let s = this.bench.as_mut().expect("bench mode").frame();
            if s.done {
                std::process::exit(0);
            }
            if let Some(trace) = this.trace.as_mut() {
                trace.log(Some((this.top_row, this.target_px)), &this.state, cx);
            }
            this.set_query(s.query, cx);
            // The harness's row positions at the shared ROW_HEIGHT, so the pixel speeds
            // match the other spikes whatever the Kit's own row height is.
            let target = s.top_row * ROW_HEIGHT as f64;
            let delta = target - this.target_px;
            this.top_row = s.top_row;
            this.target_px = target;
            // Re-render the view every frame, as the other spikes do.
            cx.notify();
            delta
        });
        if delta != 0.0 {
            // Scrolling down moves the content up: a negative wheel delta.
            let event = ScrollEvent {
                position: point(px(WINDOW_SIZE.0 / 2.), px(WINDOW_SIZE.1 / 2.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-delta as f32))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: ScrollSource::Pointer,
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        }
        drive(window, spike);
    });
}

/// Logs where the Kit's viewport is, at most twice a second, to check that the synthetic
/// wheel events (or, interactively, real ones) really move it.
struct Trace {
    start: Instant,
    next: f64,
    /// Index of each line among the unified code rows of the whole patch, keyed by
    /// (path, new side, line number) as `DiffFile::source_lines` reports it.
    rows: HashMap<(String, bool, usize), usize>,
}

impl Trace {
    fn new(files: &[DiffFile]) -> Trace {
        let mut rows = HashMap::new();
        for f in files {
            for (pos, _) in f.source_lines() {
                let ix = rows.len();
                rows.insert((pos.path().to_string(), pos.side() == DiffSide::Modified, pos.line()), ix);
            }
        }
        Trace { start: Instant::now(), next: 0.0, rows }
    }

    /// `shown`: the harness's row and pixel offset of the frame on screen.
    fn log(&mut self, shown: Option<(f64, f64)>, state: &Entity<DiffState>, cx: &App) {
        let t = self.start.elapsed().as_secs_f64();
        if t < self.next {
            return;
        }
        self.next = t + 0.5;
        // The Kit reports the top line per side; a side with no row on screen reports its
        // last line above the viewport instead, far above the other side's line.
        let state = state.read(cx);
        let mut tops: Vec<(usize, String)> = [DiffSide::Original, DiffSide::Modified]
            .into_iter()
            .filter_map(|side| state.top_visible_line(side))
            .filter_map(|p| {
                let row = self.rows.get(&(p.path().to_string(), p.side() == DiffSide::Modified, p.line()))?;
                Some((*row, format!("{}:{}", p.path(), p.line())))
            })
            .collect();
        tops.sort();
        let top = match tops.as_slice() {
            [a, b] if b.0 - a.0 > 60 => Some(b),
            [a, ..] => Some(a),
            [] => None,
        };
        let (row, at) = top.map_or(("-".into(), "-".into()), |(row, at)| (row.to_string(), at.clone()));
        let shown = shown.map_or(String::new(), |(row, px)| format!(" harness_row={row:8.1} target_px={px:10.0}"));
        eprintln!("[trace] t={t:5.2}s{shown} kit_code_row={row} ({at})");
    }
}

fn main() {
    let mut bench = Bench::from_env("gpui-kit");
    let (repo, spec) = dv_bench::fixture();
    let t0 = Instant::now();
    let raw = repo.diff(&spec).expect("git diff");
    let t1 = Instant::now();
    let patch = String::from_utf8(raw).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    let files = DiffFile::parse(&patch).expect("GPUI Kit parses the patch");
    let t2 = Instant::now();
    // The Kit's display rows: a header per file, a notice per file without lines, a
    // separator per hunk and one row per patch line (unified mode).
    let hunks = patch.lines().filter(|l| l.starts_with("@@ ")).count();
    let rows: usize = hunks
        + files
            .iter()
            .map(|f| {
                let lines = f.source_lines().count();
                1 + lines + usize::from(lines == 0)
            })
            .sum::<usize>();
    drop(patch);
    let trace = std::env::var_os("DV_KIT_TRACE").is_some().then(|| Trace::new(&files));
    let query = std::env::var("DV_KIT_QUERY").unwrap_or_default();
    if trace.is_some() {
        let registry = gpui_component::highlighter::LanguageRegistry::singleton();
        let grammars: Vec<_> =
            registry.languages().into_iter().filter(|l| registry.language(l).is_some_and(|c| c.has_grammar())).collect();
        eprintln!("[trace] syntax grammars: {grammars:?}");
    }

    gpui_platform::application().with_assets(gpui_kit_assets::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);

        let t3 = Instant::now();
        let state = cx.new(|cx| DiffState::new(files, cx));
        let timings = LoadTimings { git: t1 - t0, parse: t2 - t1, prepare: t3.elapsed() };
        if let Some(b) = bench.as_mut() {
            b.loaded(timings, rows);
        }

        let benchmarking = bench.is_some();
        let tracing = trace.is_some();
        let bounds = Bounds::centered(None, size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), cx);
        let mut options =
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: true, show: true, ..Default::default() };
        if benchmarking {
            // Stay above every other window: macOS stops rendering a covered window.
            options.kind = WindowKind::PopUp;
            // GPUI caps an inactive window at ~30 fps; another app taking the focus must
            // not change the measurement.
            options.inactive_frame_interval = None;
        }
        let mut bench = bench.take();
        let mut trace = Some(trace);
        cx.open_window(options, move |window, cx| {
            let spike = cx.new(|cx| {
                if tracing {
                    cx.observe_window_activation(window, |_, window, _| {
                        eprintln!("[trace] window active={}", window.is_window_active())
                    })
                    .detach();
                }
                if tracing && !benchmarking {
                    // Real wheel input moves the Kit's list without telling the owner.
                    cx.subscribe(&state, |this: &mut Spike, state, event, cx| {
                        if let (DiffEvent::Scrolled, Some(trace)) = (event, this.trace.as_mut()) {
                            trace.log(None, &state, cx);
                        }
                    })
                    .detach();
                }
                let mut spike = Spike {
                    state: state.clone(),
                    bench: bench.take(),
                    top_row: 0.0,
                    target_px: 0.0,
                    query: String::new(),
                    matches: Rc::default(),
                    trace: trace.take().flatten(),
                };
                spike.set_query(&query, cx);
                spike
            });
            // Keyboard scrolling (arrows, page up/down) works once the diff has focus.
            window.focus(&state.focus_handle(cx), cx);
            if benchmarking {
                drive(window, spike.clone());
            }
            if tracing {
                window.observe_window_visibility(|v, _, _| eprintln!("[trace] window {v:?}")).detach();
            }
            cx.new(|cx| Root::new(spike, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

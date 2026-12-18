//! GPUI spike: the shared diff view (see spikes/README.md).

use dv_bench::theme::{self, Run};
use dv_bench::{Bench, ROW_HEIGHT};
use dv_core::search::{SearchOptions, SearchResult, search};
use dv_core::tree::{FileTree, TreeRow, TreeRowKind};
use dv_core::{DiffDocument, RowKind};
use gpui::{
    App, Bounds, Context, FocusHandle, Font, FontStyle, FontWeight, Hsla, KeyDownEvent, ScrollStrategy, SharedString,
    StyledText, TextRun, UniformListScrollHandle, Window, WindowBounds, WindowKind, WindowOptions, div, font, point, prelude::*,
    px, rgb, size, uniform_list,
};
use std::collections::HashSet;
use std::rc::Rc;

const MONO: &str = "Menlo";
const UI: &str = ".SystemUIFont";

fn c(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

struct Spike {
    doc: Rc<DiffDocument>,
    tree: Rc<Vec<TreeRow>>,
    bench: Option<Bench>,
    query: String,
    search: Rc<SearchResult>,
    diff_scroll: UniformListScrollHandle,
    tree_scroll: UniformListScrollHandle,
    focus: FocusHandle,
    mono: Font,
}

impl Spike {
    fn set_query(&mut self, q: &str) {
        if q == self.query {
            return;
        }
        self.query = q.to_owned();
        self.search = Rc::new(search(&self.doc, q, SearchOptions::default()).unwrap_or_default());
    }

    fn top_row(&self) -> usize {
        let y = -self.diff_scroll.0.borrow().base_handle.offset().y;
        (f32::from(y) / ROW_HEIGHT).max(0.0) as usize
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.platform || k.modifiers.control {
            return;
        }
        let mut q = self.query.clone();
        if k.key == "backspace" {
            q.pop();
        } else if k.key == "escape" {
            q.clear();
        } else if let Some(ch) = &k.key_char {
            q.push_str(ch);
        } else {
            return;
        }
        self.set_query(&q);
        cx.notify();
    }
}

/// `DV_MAX_COLS=<n>`: shape only the first `n` bytes of a line (about what fits on screen)
/// instead of the spec's `MAX_DISPLAY_BYTES`. Measures the cost of off-screen glyphs.
fn clip(text: &str) -> &str {
    static MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let max = *MAX.get_or_init(|| std::env::var("DV_MAX_COLS").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX));
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Colored text for a set of runs over `text`.
fn styled(text: &str, runs: &[Run], font: &Font) -> StyledText {
    let text_runs: Vec<TextRun> = runs
        .iter()
        .map(|r| TextRun {
            len: (r.end - r.start) as usize,
            font: font.clone(),
            color: c(r.fg),
            background_color: r.bg.map(c),
            underline: None,
            strikethrough: None,
        })
        .collect();
    StyledText::new(SharedString::from(text.to_owned())).with_runs(text_runs)
}

fn counts(add: u64, del: u64) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .gap(px(6.))
        .font_family(MONO)
        .text_size(px(11.))
        .child(div().text_color(c(theme::FG_ADD_COUNT)).child(format!("+{add}")))
        .child(div().text_color(c(theme::FG_DEL_COUNT)).child(format!("−{del}")))
}

fn file_header(doc: &DiffDocument, file: usize) -> gpui::Div {
    let f = &doc.diff.files[file];
    let path = f.path();
    let (dir, name) = match path.rfind('/') {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    };
    div()
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .bg(c(theme::BG_FILE_HEADER))
        .text_size(px(theme::FONT_UI_SIZE))
        .child(
            div()
                .w(px(12.))
                .font_family(MONO)
                .font_weight(FontWeight::BOLD)
                .text_size(px(11.))
                .text_color(c(theme::status(f.status)))
                .child(f.status.letter().to_string()),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(div().text_color(c(theme::FG_DIM)).child(dir.to_owned()))
                .child(div().text_color(c(theme::FG_TEXT)).font_weight(FontWeight::SEMIBOLD).child(name.to_owned())),
        )
        .child(counts(f.additions as u64, f.deletions as u64))
}

fn diff_row(doc: &DiffDocument, search: &SearchResult, mono: &Font, ix: usize) -> gpui::AnyElement {
    let row = doc.rows[ix];
    match row.kind {
        RowKind::FileHeader => file_header(doc, row.file as usize).into_any_element(),
        RowKind::HunkHeader => {
            let label = format!("{} {}", doc.hunk_label(&row), doc.row_text(&row));
            div()
                .h(px(ROW_HEIGHT))
                .w_full()
                .flex()
                .items_center()
                .pl(px(theme::GUTTER_WIDTH * 2. + 8.))
                .bg(c(theme::BG_HUNK_HEADER))
                .text_color(c(theme::FG_HUNK))
                .font_family(MONO)
                .text_size(px(theme::FONT_MONO_SIZE))
                .whitespace_nowrap()
                .overflow_hidden()
                .child(label)
                .into_any_element()
        }
        RowKind::Card => div()
            .h(px(ROW_HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .pl(px(theme::GUTTER_WIDTH * 2. + 8.))
            .text_color(c(theme::FG_DIM))
            .italic()
            .text_size(px(theme::FONT_UI_SIZE))
            .child(doc.card_label(row.file as usize))
            .into_any_element(),
        RowKind::Line => {
            let li = row.index as usize;
            let line = &doc.diff.lines[li];
            let text = clip(doc.display_text(li));
            let (row_bg, gutter_bg, sign) = theme::line_colors(line.kind);
            let runs = theme::runs(
                text,
                doc.highlights.line(li),
                doc.emphasis[li],
                theme::emphasis_bg(line.kind),
                search.for_line(li as u32),
            );
            let num = |n: u32| {
                let mut d = div()
                    .w(px(theme::GUTTER_WIDTH))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(px(8.))
                    .text_color(c(theme::FG_LINE_NO));
                if let Some(bg) = gutter_bg {
                    d = d.bg(c(bg));
                }
                if n > 0 { d.child(n.to_string()) } else { d }
            };
            let mut el = div()
                .h(px(ROW_HEIGHT))
                .w_full()
                .flex()
                .items_center()
                .font_family(MONO)
                .text_size(px(theme::FONT_MONO_SIZE))
                .whitespace_nowrap()
                .overflow_hidden()
                .child(num(line.old_no))
                .child(num(line.new_no))
                .child(div().w(px(theme::SIGN_WIDTH)).flex_none().flex().justify_center().text_color(c(theme::FG_LINE_NO)).child(sign))
                .child(div().flex_1().min_w_0().overflow_hidden().child(styled(text, &runs, mono)));
            if let Some(bg) = row_bg {
                el = el.bg(c(bg));
            }
            el.into_any_element()
        }
    }
}

fn tree_row(tree: &[TreeRow], doc: &DiffDocument, ix: usize) -> gpui::Stateful<gpui::Div> {
    let r = &tree[ix];
    let mut el = div()
        .id(ix)
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(8. + r.depth as f32 * theme::TREE_INDENT))
        .pr(px(10.))
        .text_size(px(theme::FONT_UI_SIZE))
        .whitespace_nowrap()
        .overflow_hidden();
    match &r.kind {
        TreeRowKind::Dir { .. } => {
            el = el.text_color(c(theme::FG_DIM)).child(div().flex_1().min_w_0().overflow_hidden().child(r.label.clone()));
        }
        TreeRowKind::File { file } => {
            let f = &doc.diff.files[*file];
            el = el
                .text_color(c(theme::FG_TEXT))
                .child(
                    div()
                        .w(px(10.))
                        .flex_none()
                        .font_family(MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(10.5))
                        .text_color(c(theme::status(f.status)))
                        .child(f.status.letter().to_string()),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().child(r.label.clone()));
        }
    }
    el.child(counts(r.additions, r.deletions))
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(b) = self.bench.as_mut() {
            let s = b.frame();
            if s.done {
                std::process::exit(0);
            }
            let y = s.top_row as f32 * ROW_HEIGHT;
            self.diff_scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-y)));
            let q = s.query;
            self.set_query(q);
            window.request_animation_frame();
        }

        let top = self.top_row().min(self.doc.rows.len().saturating_sub(1));
        let sticky_file = self.doc.file_at_row(top);
        let status = if self.query.is_empty() {
            format!("{} rows", self.doc.rows.len())
        } else {
            format!("{} matches", self.search.matches.len())
        };

        let doc = self.doc.clone();
        let tree = self.tree.clone();
        let tree_doc = self.doc.clone();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(theme::BG_WINDOW))
            .text_color(c(theme::FG_TEXT))
            .font_family(UI)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            // Top bar with the search field.
            .child(
                div()
                    .h(px(theme::TOP_BAR_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .bg(c(theme::BG_BAR))
                    .border_b_1()
                    .border_color(c(theme::BORDER))
                    .child(
                        div()
                            .w(px(280.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .px(px(8.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(c(0x0a84ff))
                            .bg(c(theme::BG_INPUT))
                            .font_family(MONO)
                            .text_size(px(12.))
                            .child(if self.query.is_empty() {
                                div().text_color(c(theme::FG_DIM)).child("Search diff")
                            } else {
                                div().child(format!("{}▏", self.query))
                            }),
                    )
                    .child(div().text_size(px(12.)).text_color(c(theme::FG_DIM)).child(status)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    // Side panel: file tree.
                    .child(
                        div()
                            .w(px(theme::SIDE_PANEL_WIDTH))
                            .flex_none()
                            .h_full()
                            .bg(c(theme::BG_PANEL))
                            .border_r_1()
                            .border_color(c(theme::BORDER))
                            .child(
                                uniform_list(
                                    "tree",
                                    tree.len(),
                                    cx.processor(move |this, range: std::ops::Range<usize>, _w, _cx| {
                                        range
                                            .map(|ix| {
                                                let target = match &this.tree[ix].kind {
                                                    TreeRowKind::File { file } => Some(tree_doc.file_rows[*file] as usize),
                                                    TreeRowKind::Dir { .. } => None,
                                                };
                                                let scroll = this.diff_scroll.clone();
                                                tree_row(&this.tree, &this.doc, ix).on_click(move |_, _, _| {
                                                    if let Some(t) = target {
                                                        scroll.scroll_to_item(t, ScrollStrategy::Top);
                                                    }
                                                })
                                            })
                                            .collect()
                                    }),
                                )
                                .track_scroll(&self.tree_scroll)
                                .size_full(),
                            ),
                    )
                    // Diff pane with a sticky file header.
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                uniform_list(
                                    "diff",
                                    doc.rows.len(),
                                    cx.processor(move |this, range: std::ops::Range<usize>, _w, _cx| {
                                        range.map(|ix| diff_row(&this.doc, &this.search, &this.mono, ix)).collect()
                                    }),
                                )
                                .track_scroll(&self.diff_scroll)
                                .size_full(),
                            )
                            .child(div().absolute().top_0().left_0().right_0().child(file_header(&self.doc, sticky_file))),
                    ),
            )
    }
}

fn main() {
    let mut bench = Bench::from_env("gpui");
    let (repo, spec) = dv_bench::fixture();
    let (doc, timings) = DiffDocument::load(&repo, &spec).expect("load fixture");
    if let Some(b) = bench.as_mut() {
        b.loaded(timings, doc.rows.len());
    }
    let tree = FileTree::build(&doc.diff).rows(&doc.diff, &HashSet::new());
    let doc = Rc::new(doc);
    let tree = Rc::new(tree);
    // Benchmarks keep the window above everything: macOS throttles covered windows.
    let kind = if bench.is_some() { WindowKind::PopUp } else { WindowKind::Normal };
    let is_bench = bench.is_some();

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(dv_bench::WINDOW_SIZE.0), px(dv_bench::WINDOW_SIZE.1)), cx);
        let doc = doc.clone();
        let tree = tree.clone();
        let bench = std::cell::RefCell::new(bench);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: true, show: true, kind: kind.clone(),
                // Benchmarks measure capability: no frame caps for inactive windows or Low Power Mode.
                inactive_frame_interval: if is_bench { None } else { Some(std::time::Duration::from_micros(33_333)) },
                low_power_frame_interval: if is_bench { None } else { Some(std::time::Duration::from_micros(33_333)) },
                ..Default::default() },
            move |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let mut mono = font(MONO);
                    mono.style = FontStyle::Normal;
                    Spike {
                        doc: doc.clone(),
                        tree: tree.clone(),
                        bench: bench.borrow_mut().take(),
                        query: String::new(),
                        search: Rc::new(SearchResult::default()),
                        diff_scroll: UniformListScrollHandle::new(),
                        tree_scroll: UniformListScrollHandle::new(),
                        focus,
                        mono,
                    }
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

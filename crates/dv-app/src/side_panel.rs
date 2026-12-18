//! Side panel: the shared search field, the file tree and grouped search results.

use crate::diff_pane::{counts, eid, tag};
use crate::commits_view::Panel;
use crate::review::Review;
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::model::LineKind;
use dv_core::search::SearchResult;
use dv_core::tree::TreeRowKind;
use gpui::{
    AnyElement, ClickEvent, Focusable, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, StyledText, Styled, TextRun, Window, div, font, prelude::FluentBuilder, px,
};
use gpui_component::input::Input;
use gpui_component::scroll::ScrollableElement;
use gpui_component::{Icon, IconName};

const H_TREE: f32 = 24.;
const H_RESULT_FILE: f32 = 30.;
const H_RESULT_HIT: f32 = 22.;
/// Longest line excerpt shown in a result row.
const EXCERPT_BYTES: usize = 240;

/// A result row's text: the line without its indentation, cut to [`EXCERPT_BYTES`], with
/// `hits` (byte ranges in `text`) highlighted.
pub(crate) fn excerpt(text: &str, hits: &[dv_core::Match], mono: &gpui::Font) -> (String, Vec<TextRun>) {
    let lead = text.len() - text.trim_start().len();
    let mut end = (lead + EXCERPT_BYTES).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let shown = text[lead..end].replace('\t', " ");
    // Tabs only occur in the leading whitespace we cut, or are 1:1 replaced.
    let mut runs: Vec<TextRun> = Vec::new();
    let mut pos = 0usize;
    let plain = |len: usize, hit: bool| TextRun {
        len,
        font: mono.clone(),
        color: c(if hit { MATCH_CURRENT_FG } else { FG_CODE }),
        background_color: hit.then(|| c(RESULT_MATCH_BG)),
        underline: None,
        strikethrough: None,
    };
    for hm in hits {
        let s = (hm.start as usize).saturating_sub(lead).min(shown.len());
        let e = (hm.end as usize).saturating_sub(lead).min(shown.len());
        if s < pos || s >= e || !shown.is_char_boundary(s) || !shown.is_char_boundary(e) {
            continue;
        }
        if s > pos {
            runs.push(plain(s - pos, false));
        }
        runs.push(plain(e - s, true));
        pos = e;
    }
    if pos < shown.len() {
        runs.push(plain(shown.len() - pos, false));
    }
    (shown, runs)
}

pub fn tree_layout(n: usize) -> Layout {
    Layout::new(std::iter::repeat_n(H_TREE, n))
}

pub fn results_layout(r: &SearchResult) -> Layout {
    Layout::new(r.files.iter().flat_map(|f| std::iter::once(H_RESULT_FILE).chain(std::iter::repeat_n(H_RESULT_HIT, f.count as usize))))
}

fn toggle(id: &'static str, label: &'static str, on: bool, mono: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(26.))
        .h(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .when(mono, |d| d.font_family(MONO_FONT))
        .bg(if on { ca(0x0a84ff38) } else { ca(0) })
        .text_color(c(if on { 0xd6e8ff } else { FG_DIM }))
        .cursor_pointer()
        .hover(|s| s.bg(ca(0xffffff14)))
        .child(label)
}

fn nav_button(id: &'static str, icon: IconName) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(24.))
        .h(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(c(CHIP_BORDER))
        .bg(c(BUTTON_BG))
        .text_color(c(FG))
        .cursor_pointer()
        .hover(|s| s.bg(c(0x36363b)))
        .child(Icon::new(icon).size(px(13.)))
}

impl Review {
    pub fn render_side_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_query = !self.query.is_empty();
        let commits = self.panel == Panel::Commits;
        let list = match (has_query, commits) {
            (true, true) if self.searching_all_commits() => self.render_all_hits(cx),
            (true, _) => self.render_results(window, cx),
            (false, true) => self.render_commits(cx),
            (false, false) => self.render_tree(window, cx),
        };
        let totals = self.doc.as_ref().filter(|_| !has_query && !commits).map(|doc| {
            div()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .px(px(16.))
                .pt(px(2.))
                .pb(px(8.))
                .text_size(px(12.))
                .text_color(c(FG_FAINT))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(dv_core::doc::fmt_thousands(doc.diff.files.len() as u64)))
                        .child("files"),
                )
                .child(counts(doc.diff.additions(), doc.diff.deletions(), 11.5))
        });
        div()
            .w(px(SIDE_PANEL_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(c(PANEL_BG))
            .border_r_1()
            .border_color(c(BORDER))
            .child(self.render_panel_tabs(cx))
            .child(self.render_search_block(window, cx))
            .children(totals)
            .child(list)
    }

    fn render_search_block(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.search_input.read(cx).focus_handle(cx).is_focused(window);
        let has_query = !self.query.is_empty();
        let o = self.search_opts;
        let field = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(7.))
            .border_1()
            .border_color(c(if focused { 0x0a84ff } else { BORDER }))
            .bg(c(FIELD_BG))
            .child(Icon::new(IconName::Search).size(px(14.)).text_color(c(FG_DIM)))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.search_input).appearance(false).font_family(MONO_FONT).text_size(px(12.)),
                ),
            )
            .when(has_query, |d| {
                d.child(
                    div()
                        .id("clear-search")
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .text_color(c(FG_DIM))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(0xffffff14)))
                        .child(Icon::new(IconName::Close).size(px(12.)))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.search_input.update(cx, |s, cx| s.set_value("", window, cx));
                        })),
                )
            })
            .child(
                toggle("match-case", "Aa", o.case_sensitive, false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.case_sensitive = !o.case_sensitive, cx))),
            )
            .child(
                toggle("regex", ".*", o.regex, true)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.regex = !o.regex, cx))),
            );

        let all_commits = self.searching_all_commits();
        let summary: SharedString = if let Some(s) = self.all_hits_summary().filter(|_| all_commits && !self.search_error) {
            s
        } else if all_commits && !self.search_error {
            "…".into()
        } else if self.search_error {
            "Invalid regex".into()
        } else if self.search.matches.is_empty() {
            "0 matches".into()
        } else {
            let n = self.search.files.len();
            format!(
                "{} / {} · {} {}",
                dv_core::doc::fmt_thousands(self.current_match.map_or(0, |i| i + 1) as u64),
                dv_core::doc::fmt_thousands(self.search.matches.len() as u64),
                dv_core::doc::fmt_thousands(n as u64),
                if n == 1 { "file" } else { "files" }
            )
            .into()
        };
        let scope = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .h(px(22.))
                .min_w(px(30.))
                .px(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .border_1()
                .border_color(if on { ca(0x0a84ff99) } else { c(CHIP_BORDER) })
                .bg(if on { ca(0x0a84ff38) } else { ca(0) })
                .text_color(c(if on { 0xd6e8ff } else { FG_FAINT }))
                .font_family(MONO_FONT)
                .text_size(px(11.))
                .cursor_pointer()
                .child(label)
        };
        let controls = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(c(FG_FAINT))
            .child(scope("scope-add", "+", o.added).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.added = !o.added, cx))))
            .child(scope("scope-del", "−", o.removed).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.removed = !o.removed, cx))))
            .child(scope("scope-ctx", "·", o.context).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.context = !o.context, cx))))
            .child(div().flex_1().text_right().pr(px(4.)).whitespace_nowrap().child(summary))
            .child(nav_button("prev-match", IconName::ChevronUp).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_match(false, window, cx))))
            .child(nav_button("next-match", IconName::ChevronDown).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_match(true, window, cx))));
        let scope = self.render_commit_scope(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(10.))
            .pt(px(10.))
            .pb(px(8.))
            .child(field)
            .children(scope)
            .when(has_query, |d| d.child(controls))
    }

    /// Visible part of a side list.
    pub(crate) fn side_list(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement) -> impl IntoElement {
        let y = f32::from(-self.side_scroll.offset().y).max(0.);
        let h = f32::from(self.side_scroll.bounds().size.height).max(600.);
        let children: Vec<AnyElement> = layout
            .visible(y, h, 4)
            .map(|ix| div().absolute().top(px(layout.top(ix))).left_0().right_0().h(px(layout.height(ix))).child(rows(ix)).into_any_element())
            .collect();
        div()
            .id("side-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll)
            .px(px(6.))
            .child(div().relative().w_full().h(px(layout.total() + 10.)).children(children))
            .vertical_scrollbar(&self.side_scroll)
    }

    fn render_tree(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = &self.doc else { return div().into_any_element() };
        let current = self.current_file();
        let rows = |ix: usize| -> AnyElement {
            let r = &self.tree_rows[ix];
            let pad = 8. + r.depth as f32 * 14.;
            let base = div()
                .id(eid("tree", ix))
                .size_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(pad))
                .pr(px(8.))
                .rounded(px(5.))
                .text_size(px(12.5))
                .whitespace_nowrap()
                .cursor_pointer();
            match &r.kind {
                TreeRowKind::Dir { path, open } => {
                    let path = path.clone();
                    base.text_color(c(0xd6d6dc))
                        .hover(|s| s.bg(ca(0xffffff0f)))
                        .child(Icon::new(if *open { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(12.)).text_color(c(FG_DIM)))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(r.label.clone()))
                        .child(counts(r.additions, r.deletions, 10.5))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_dir(&path, cx)))
                        .into_any_element()
                }
                TreeRowKind::File { file } => {
                    let file = *file;
                    let f = &doc.diff.files[file];
                    let generated = doc.cards[file].is_some_and(|c| c.is_generated());
                    base.text_color(c(FG))
                        .when(current == Some(file), |d| d.bg(ca(SELECTION)))
                        .when(current != Some(file), |d| d.hover(|s| s.bg(ca(0xffffff0f))))
                        .child(
                            div()
                                .w(px(12.))
                                .flex_none()
                                .text_center()
                                .font_family(MONO_FONT)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(status_color(f.status)))
                                .child(f.status.letter().to_string()),
                        )
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(r.label.clone()))
                        .when(generated, |d| d.child(tag("generated", FG_FAINT, c(TAG_BORDER))))
                        .child(counts(r.additions, r.deletions, 10.5))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_file(file, cx)))
                        .into_any_element()
                }
            }
        };
        self.side_list(&self.tree_layout, rows).into_any_element()
    }

    fn render_results(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = &self.doc else { return div().into_any_element() };
        if self.search.matches.is_empty() {
            return div().p(px(10.)).text_size(px(12.5)).text_color(c(FG_FAINT)).child("No matches.").into_any_element();
        }
        let mono = font(MONO_FONT);
        let rows = |ix: usize| -> AnyElement {
            let slot = self.result_headers.partition_point(|&h| (h as usize) <= ix) - 1;
            let fm = self.search.files[slot];
            let header = self.result_headers[slot] as usize;
            let file = fm.file as usize;
            if ix == header {
                let f = &doc.diff.files[file];
                let path = f.path();
                let (dir, name) = match path.rfind('/') {
                    Some(i) => (&path[..i], &path[i + 1..]),
                    None => ("", path),
                };
                return div()
                    .pt(px(4.))
                    .size_full()
                    .child(
                        div()
                            .id(eid("result-file", ix))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .text_size(px(12.))
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(0xffffff0f)))
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(status_color(f.status)))
                                    .child(f.status.letter().to_string()),
                            )
                            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(px(11.)).text_color(c(FG_DIM)).child(dir.to_owned()))
                            .child(div().text_size(px(11.)).text_color(c(FG_HIT_COUNT)).child(fm.count.to_string()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_file(file, cx))),
                    )
                    .into_any_element();
            }
            let mi = fm.start as usize + (ix - header - 1);
            let m = self.search.matches[mi];
            let line = &doc.diff.lines[m.line as usize];
            let colors = line_colors(line.kind);
            let no = if line.kind == LineKind::Removed { line.old_no } else { line.new_no };
            let (shown, runs) = excerpt(doc.diff.line_text(line), self.search.for_line(m.line), &mono);
            let selected = self.current_match == Some(mi);
            div()
                .id(eid("result-hit", ix))
                .size_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(10.))
                .pr(px(8.))
                .rounded(px(5.))
                .font_family(MONO_FONT)
                .text_size(px(11.5))
                .whitespace_nowrap()
                .overflow_hidden()
                .cursor_pointer()
                .when(selected, |d| d.bg(ca(SELECTION)))
                .when(!selected, |d| d.hover(|s| s.bg(ca(0xffffff0f))))
                .child(div().w(px(26.)).flex_none().text_right().text_color(c(FG_LINE_NO)).child(no.to_string()))
                .child(div().w(px(10.)).flex_none().text_color(c(colors.sign_color)).child(colors.sign))
                .child(div().min_w_0().overflow_hidden().child(StyledText::new(SharedString::from(shown)).with_runs(runs)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_match(mi, cx)))
                .into_any_element()
        };
        self.side_list(&self.results_layout, rows).into_any_element()
    }
}

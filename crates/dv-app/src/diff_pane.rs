//! The diff: every file in one virtualized scroll, with a sticky file header.

use crate::actions::DIFF;
use crate::review::{LoadState, Review, app_icon};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::doc::{FileDisplay, Layout as DocLayout, NO_ROW};
use dv_core::model::LineKind;
use dv_core::{DiffDocument, RowKind};
use gpui::{
    AnyElement, ClickEvent, Context, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, StyledText, Styled, TextRun, Window, div, font,
    prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};

pub const H_FILE: f32 = 38.;
pub const H_HUNK: f32 = 26.;
pub const H_LINE: f32 = 20.;
pub const H_CARD: f32 = 50.;
/// The strip under a file's last line that shows the lines after its last hunk.
pub const H_EXPAND: f32 = 24.;
/// Empty space after the last file.
pub const BOTTOM_PAD: f32 = 160.;

pub fn row_height(kind: RowKind) -> f32 {
    match kind {
        RowKind::FileHeader => H_FILE,
        RowKind::HunkHeader => H_HUNK,
        RowKind::Line => H_LINE,
        RowKind::Card => H_CARD,
    }
}

/// Row positions; with `only`, rows of every other file take no space (one file at a time).
/// Rows in `trailing` (sorted) also hold the strip that shows lines after the last hunk.
pub fn layout(doc: &DiffDocument, only: Option<usize>, trailing: &[u32]) -> Layout {
    let mut next = trailing.iter().peekable();
    Layout::new(doc.rows.iter().enumerate().map(|(ix, r)| {
        let extra = if next.peek().is_some_and(|&&t| t as usize == ix) {
            next.next();
            H_EXPAND
        } else {
            0.
        };
        match only {
            Some(f) if r.file as usize != f => 0.,
            _ => row_height(r.kind) + extra,
        }
    }))
}

/// Rows of `file`: its header to the next file's header.
pub fn file_span(doc: &DiffDocument, file: usize) -> std::ops::Range<usize> {
    let start = doc.file_rows[file] as usize;
    let end = doc.order.get(doc.position[file] as usize + 1).map_or(doc.rows.len(), |&f| doc.file_rows[f as usize] as usize);
    start..end
}

/// Gutter-wide button that shows hidden lines (⌥-click: all of them).
fn expand_button(id: ElementId, on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(GUTTER_W * 2.))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(c(HUNK_GUTTER_BG))
        .text_color(c(HUNK_FG))
        .cursor_pointer()
        .hover(|s| s.bg(c(0x2c3a58)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(app_icon("unfold-vertical").size(px(14.)))
        .on_click(on_click)
}

/// Which line numbers a line cell shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// Unified: both.
    Both,
    Old,
    New,
}

pub fn eid(name: &'static str, i: usize) -> ElementId {
    ElementId::NamedInteger(name.into(), i as u64)
}

/// `+12` / `−3` counts in a fixed mono style; empty for zero.
pub fn counts(add: u64, del: u64, size: f32) -> impl IntoElement {
    let fmt = |sign: &str, n: u64| if n == 0 { String::new() } else { format!("{sign}{}", dv_core::doc::fmt_thousands(n)) };
    div()
        .flex()
        .flex_none()
        .gap(px(6.))
        .font_family(MONO_FONT)
        .text_size(px(size))
        .child(div().text_color(c(FG_ADD)).child(fmt("+", add)))
        .child(div().text_color(c(FG_DEL)).child(fmt("−", del)))
}

pub fn tag(label: &'static str, fg: u32, border: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(border)
        .text_size(px(10.5))
        .line_height(px(16.))
        .text_color(c(fg))
        .child(label)
}

use gpui::Hsla;

/// Replaces tabs with four spaces; returns the new text and, when tabs were found, the
/// new offset of every original byte offset (plus the end).
fn expand_tabs(text: &str) -> (std::borrow::Cow<'_, str>, Option<Vec<u32>>) {
    if !text.contains('\t') {
        return (text.into(), None);
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut map = Vec::with_capacity(text.len() + 1);
    for ch in text.chars() {
        let start = out.len() as u32;
        map.extend((0..ch.len_utf8() as u32).map(|k| start + k));
        if ch == '\t' {
            out.push_str("    ");
        } else {
            out.push(ch);
        }
    }
    map.push(out.len() as u32);
    (out.into(), Some(map))
}

impl Review {
    pub fn render_diff_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "bench")]
        if self.doc.is_some()
            && let Some(s) = crate::bench_hook::frame()
        {
            if s.done {
                std::process::exit(0);
            }
            let row = (s.top_row.floor() as usize).min(self.layout.len().saturating_sub(1));
            let y = self.layout.top(row) + (s.top_row.fract() as f32) * self.layout.height(row);
            self.diff_scroll.set_offset(gpui::point(px(0.), px(-y)));
            if s.query != self.query {
                self.set_query_text(s.query, window, cx);
            }
            window.request_animation_frame();
        }
        let pane = div()
            .id("diff-pane")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(c(WINDOW_BG))
            .key_context(DIFF)
            .track_focus(&self.diff_focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.diff_focus, cx)));
        let message = |text: SharedString| {
            div().size_full().flex().items_center().justify_center().text_color(c(FG_FAINT)).child(text)
        };
        let Some(doc) = &self.doc else {
            return pane.child(match &self.state {
                LoadState::Failed(e) => message(e.clone()),
                _ => message("Loading…".into()),
            });
        };
        if doc.diff.files.is_empty() {
            return pane.child(message("No changes".into()));
        }

        let y = self.scroll_y();
        let mut h = self.viewport_height();
        if h <= 1. {
            h = f32::from(window.viewport_size().height);
        }
        let mut range = self.layout.visible(y, h, 4);
        if self.one_file {
            let span = file_span(doc, self.view_file);
            range = range.start.max(span.start)..range.end.min(span.end).max(range.start.max(span.start));
        }
        let mono = font(MONO_FONT);
        let current = self.current();
        // Files whose "more lines below" strip is on screen: read them to learn whether
        // anything is hidden there.
        let to_read: Vec<usize> = range
            .clone()
            .filter(|&ix| self.trailing.binary_search(&(ix as u32)).is_ok())
            .map(|ix| doc.rows[ix].file as usize)
            .filter(|f| !self.file_texts.contains_key(f))
            .collect();
        let rows: Vec<AnyElement> = range
            .map(|ix| {
                let row = div().absolute().top(px(self.layout.top(ix))).left_0().right_0().h(px(self.layout.height(ix)));
                if self.trailing.binary_search(&(ix as u32)).is_ok() {
                    let file = doc.rows[ix].file as usize;
                    let gap = doc.diff.files[file].hunks.len();
                    row.flex()
                        .flex_col()
                        .child(div().h(px(row_height(RowKind::Line))).flex_none().child(self.render_row(doc, ix, &mono, current, cx)))
                        .child(
                            div()
                                .h(px(H_EXPAND))
                                .flex_none()
                                .flex()
                                .bg(c(HUNK_BG))
                                .border_t_1()
                                .border_color(c(HUNK_BORDER))
                                .child(expand_button(eid("expand-end", file), cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                    this.expand(file, gap, ev.modifiers().alt, cx)
                                }))),
                        )
                        .into_any_element()
                } else {
                    row.child(self.render_row(doc, ix, &mono, current, cx)).into_any_element()
                }
            })
            .collect();

        // The header of the file at the top stays pinned; the next file's header pushes it up.
        let first = self.layout.row_at(y);
        let sticky_file = if self.one_file { self.view_file } else { doc.file_at_row(first) };
        let next_pos = doc.position[sticky_file] as usize + 1;
        let push = doc
            .order
            .get(next_pos)
            .filter(|_| !self.one_file)
            .map(|&f| self.layout.top(doc.file_rows[f as usize] as usize) - y - H_FILE)
            .filter(|&d| d < 0.)
            .unwrap_or(0.);
        let sticky = div().absolute().top(px(push)).left_0().right_0().h(px(H_FILE)).child(self.file_header(doc, sticky_file, true, cx));

        let all_folded = doc.folded_count() == doc.diff.files.len();
        let none_folded = doc.folded_count() == 0;
        let tool = |id: &'static str, icon: &str, disabled: bool| {
            div()
                .id(id)
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_color(c(if disabled { 0x6a6a72 } else { FG_MUTED }))
                .when(!disabled, |d| d.cursor_pointer().hover(|s| s.bg(ca(0xffffff14))))
                .child(app_icon(icon).size(px(16.)))
        };
        let toolbar = div()
            .absolute()
            .bottom(px(16.))
            .right(px(30.))
            .flex()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(9.))
            .border_1()
            .border_color(c(CHIP_BORDER))
            .bg(c(TITLE_BG))
            .shadow_md()
            .child(
                tool("collapse-all", "list-chevrons-down-up", all_folded)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_all_folded(true, cx))),
            )
            .child(
                tool("expand-all", "list-chevrons-up-down", none_folded)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_all_folded(false, cx))),
            );

        let area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .id("diff-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.diff_scroll)
                    .child(div().relative().w_full().h(px(self.layout.total() + BOTTOM_PAD)).children(rows)),
            )
            .child(sticky)
            .child(toolbar);
        let ruler = self.render_ruler(cx);
        for f in to_read {
            self.ensure_text(f, cx);
        }
        pane.flex()
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| this.ruler_drag(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.ruler.dragging = false))
            .child(area)
            .child(ruler)
    }

    fn render_row(
        &self,
        doc: &DiffDocument,
        ix: usize,
        mono: &gpui::Font,
        current: Option<dv_core::Match>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = doc.rows[ix];
        let file = row.file as usize;
        match row.kind {
            RowKind::FileHeader => self.file_header(doc, file, false, cx).into_any_element(),
            RowKind::HunkHeader => {
                let section = doc.row_text(&row);
                let label = if section.is_empty() { doc.hunk_label(&row) } else { format!("{} {}", doc.hunk_label(&row), section) };
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .bg(c(HUNK_BG))
                    .border_t_1()
                    .border_b_1()
                    .border_color(c(HUNK_BORDER))
                    .font_family(MONO_FONT)
                    .text_size(px(11.5))
                    .text_color(c(HUNK_FG))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(if doc.hidden_lines(file, row.index as usize, None).is_some() {
                        let gap = row.index as usize;
                        expand_button(eid("expand", ix), cx.listener(move |this, ev: &ClickEvent, _, cx| this.expand(file, gap, ev.modifiers().alt, cx)))
                            .into_any_element()
                    } else {
                        div().w(px(GUTTER_W * 2.)).h_full().flex_none().bg(c(HUNK_GUTTER_BG)).into_any_element()
                    })
                    .child(div().pl(px(12.)).child(label))
                    .into_any_element()
            }
            RowKind::Card => {
                let card = doc.cards[file];
                let can_open = card.is_some_and(|c| c.has_lines());
                let open = doc.is_card_open(file);
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(46.))
                    .pr(px(16.))
                    .bg(c(CARD_BG))
                    .text_size(px(12.5))
                    .text_color(c(FG_FAINT))
                    .child(div().flex_1().child(doc.card_label(file)))
                    .when(can_open, |d| {
                        d.child(
                            div()
                                .id(eid("card", file))
                                .h(px(26.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(c(CHIP_BORDER))
                                .bg(c(TITLE_BG))
                                .text_size(px(12.))
                                .text_color(c(FG))
                                .cursor_pointer()
                                .hover(|s| s.bg(c(0x36363b)))
                                .child(if open { "Hide" } else { "Show" })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_card(file, cx))),
                        )
                    })
                    .into_any_element()
            }
            RowKind::Line if doc.layout() == DocLayout::Split => {
                let cell = |li: u32| (li != NO_ROW).then_some(li);
                div()
                    .size_full()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .border_r_1()
                            .border_color(c(SPLIT_DIVIDER))
                            .child(self.line_cell(doc, cell(row.index), Side::Old, mono, current)),
                    )
                    .child(div().flex_1().min_w_0().h_full().child(self.line_cell(doc, cell(row.right), Side::New, mono, current)))
                    .into_any_element()
            }
            RowKind::Line => self.line_cell(doc, Some(row.index), Side::Both, mono, current),
        }
    }

    /// One side of a line row (or the whole row, unified). `None`: the empty side of a
    /// split row.
    fn line_cell(&self, doc: &DiffDocument, line: Option<u32>, side: Side, mono: &gpui::Font, current: Option<dv_core::Match>) -> AnyElement {
        let Some(l) = line else {
            return div().size_full().bg(ca(SPLIT_EMPTY_BG)).into_any_element();
        };
        let li = l as usize;
        let line = &doc.diff.lines[li];
        let colors = line_colors(line.kind);
        let text = doc.display_text(li);
        let matches = self.search.for_line(l);
        let is_current = current.is_some_and(|m| m.line == l);
        let runs = runs(text, doc.highlights.line(li), doc.emphasis[li], colors.emphasis, matches, current);
        let (shown, map) = expand_tabs(text);
        let at = |o: u32| map.as_ref().map_or(o, |m| m[o as usize]);
        let text_runs: Vec<TextRun> = runs
            .iter()
            .map(|r| TextRun {
                len: (at(r.end) - at(r.start)) as usize,
                font: mono.clone(),
                color: ca(r.fg),
                background_color: r.bg.map(ca),
                underline: None,
                strikethrough: None,
            })
            .collect();
        let number = |n: u32| {
            div()
                .w(px(GUTTER_W))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_end()
                .pr(px(8.))
                .text_color(c(colors.number))
                .when_some(colors.gutter_bg, |d, bg| d.bg(ca(bg)))
                .when(n > 0, |d| d.child(n.to_string()))
        };
        let code: AnyElement = if line.kind == LineKind::NoNewline {
            div().text_color(c(FG_LINE_NO)).italic().child("No newline at end of file").into_any_element()
        } else {
            StyledText::new(SharedString::from(shown.into_owned())).with_runs(text_runs).into_any_element()
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .font_family(MONO_FONT)
            .text_size(px(12.))
            .whitespace_nowrap()
            .overflow_hidden()
            .when_some(colors.bg, |d, bg| d.bg(ca(bg)))
            .when(side != Side::New, |d| d.child(number(line.old_no)))
            .when(side != Side::Old, |d| d.child(number(line.new_no)))
            .child(div().w(px(SIGN_W)).flex_none().flex().justify_center().text_color(c(colors.sign_color)).child(colors.sign))
            .child(div().flex_1().min_w_0().overflow_hidden().pr(px(16.)).child(code))
            .when(is_current, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(c(0xff9f0a))))
            .into_any_element()
    }

    pub fn file_header(&self, doc: &DiffDocument, file: usize, sticky: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let f = &doc.diff.files[file];
        let path = f.path();
        let (dir, name) = match path.rfind('/') {
            Some(i) => (&path[..=i], &path[i + 1..]),
            None => ("", path),
        };
        let folded = doc.display(file) == FileDisplay::Folded;
        let generated = doc.cards[file].is_some_and(|c| c.is_generated());
        let renamed_from = f.old_path.as_deref().filter(|o| *o != path && f.new_path.is_some());
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(6.))
            .pr(px(12.))
            .bg(c(FILE_HEADER_BG))
            .border_t_1()
            .border_b_1()
            .border_color(c(BORDER))
            .text_size(px(12.5))
            .whitespace_nowrap()
            .child(
                div()
                    .id(eid(if sticky { "sticky-fold" } else { "fold" }, file))
                    .size(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .text_color(c(FG_DIM))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(0xffffff14)))
                    .child(Icon::new(if folded { IconName::ChevronRight } else { IconName::ChevronDown }).size(px(14.)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_fold(file, cx))),
            )
            .child(
                div()
                    .w(px(14.))
                    .flex_none()
                    .text_center()
                    .font_family(MONO_FONT)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(status_color(f.status)))
                    .child(f.status.letter().to_string()),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().flex_none().text_color(c(FG_DIM)).child(dir.to_owned()))
                    .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(name.to_owned())),
            )
            .when_some(renamed_from, |d, from| d.child(div().text_size(px(11.5)).text_color(c(FG_DIM)).child(format!("← {from}"))))
            .when(generated, |d| d.child(tag("generated", FG_FAINT, c(TAG_BORDER))))
            .child(div().flex_1())
            .child(counts(f.additions as u64, f.deletions as u64, 11.5))
            .when(self.editor_path(file).is_some(), |d| {
                d.child(
                    div()
                        .id(eid(if sticky { "editor-sticky" } else { "editor" }, file))
                        .size(px(26.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .text_color(c(FG_MUTED))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(0xffffff14)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(app_icon("square-arrow-out-up-right").size(px(14.)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_in_editor(file, None, cx))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_expand_with_an_offset_map() {
        let (s, map) = expand_tabs("\tif x {\té");
        assert_eq!(s, "    if x {    é");
        let map = map.unwrap();
        assert_eq!(map[0], 0);
        assert_eq!(map[1], 4);
        assert_eq!(map[7], 10);
        assert_eq!(map[8], 14);
        assert_eq!(*map.last().unwrap() as usize, s.len());
        assert!(expand_tabs("plain").1.is_none());
    }

    #[test]
    fn heights_follow_row_kinds() {
        assert_eq!(row_height(RowKind::FileHeader), H_FILE);
        assert_eq!(row_height(RowKind::Line), H_LINE);
    }
}

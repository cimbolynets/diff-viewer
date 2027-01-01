//! The diff: every file in one virtualized scroll, with a sticky file header.

use crate::actions::DIFF;
use crate::code_line::{CodeLine, LineCell, Piece, Place};
use crate::comments::{Slot, takes_comments};
use crate::review::{LoadState, Review, app_icon};
use crate::glass::{self, Glass};
use crate::no_file::{no_file, no_lines};
use crate::ruler::ruler_space;
use crate::theme::*;
use crate::ui::{TipExt, icon_button, icon_button_if, tag, text_button};
use crate::vlist::Layout;
use dv_core::doc::{FileDisplay, NO_ROW};
use dv_core::marks::View;
use dv_core::model::LineKind;
use dv_core::{DiffDocument, RowKind};
use gpui::{
    AnyElement, ClickEvent, Context, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, StyledText, Styled, TextRun, Window, div, font,
    prelude::FluentBuilder, px,
};
use gpui::AppContext;
use gpui_component::menu::ContextMenuExt;
use gpui_component::{Icon, IconName};
use std::cell::Cell;

pub const H_CARD: f32 = 50.;
/// The strip under a file's last line that shows the lines after its last hunk.
pub const H_EXPAND: f32 = 24.;
/// Empty space after the last file.
pub const BOTTOM_PAD: f32 = 160.;
/// The buttons over the diff's corner: from the bottom, and their bar's height.
pub const TOOLS_BOTTOM: f32 = 16.;
const TOOLS_H: f32 = 36.;
/// What isn't to be under them stays this far from the bottom.
pub const TOOLS_CLEAR: f32 = TOOLS_BOTTOM + TOOLS_H + 8.;

/// Each file is a solid card on the window's glass: inset from the sides, a gap above its
/// header, rounded corners, and a strip at its bottom that holds its horizontal scrollbar (and
/// keeps rows, which paint their own backgrounds, clear of the rounded corners).
pub const CARD_INSET: f32 = glass::GAP;
pub const CARD_GAP: f32 = glass::GAP;
pub const CARD_RADIUS: f32 = glass::SURFACE_RADIUS;
pub const CARD_FOOT: f32 = CARD_RADIUS;
/// Where a row's content starts: the inset and the card's border.
pub const ROW_X0: f32 = CARD_INSET + 1.;

/// Space above the first line of a file in its own tab.
const FILE_PAD: f32 = 14.;

/// The diff's width from which a file's header says "Viewed" beside its box.
const VIEWED_SAID_FROM: f32 = 600.;
/// A narrower diff keeps its room for a folded file's path: the comments of the file with new
/// answers are counted in its row of the tree, in the tab and on the ruler.
const NEW_COUNTED_FROM: f32 = 400.;

/// Height of a file header's row: the gap above the card, and the header.
pub fn head_h() -> f32 {
    metrics().file_h + snap(CARD_GAP)
}

/// Whether `row` is the last of its file's card (not the header of a folded file).
pub fn ends_card(doc: &DiffDocument, row: usize) -> bool {
    doc.rows[row].kind != RowKind::FileHeader && doc.rows.get(row + 1).is_none_or(|n| n.kind == RowKind::FileHeader)
}

pub fn row_height(kind: RowKind) -> f32 {
    let m = metrics();
    match kind {
        RowKind::FileHeader => head_h(),
        RowKind::HunkHeader => m.hunk_h,
        RowKind::Line => m.line_h,
        RowKind::Card => H_CARD,
        // Each has its own.
        RowKind::Read => 0.,
    }
}

/// Row positions; with `only`, rows of every other file take no space (one file at a time).
/// Rows in `trailing` (sorted) also hold the strip that shows lines after the last hunk.
/// With `wrap`, a long line's row is as tall as its wrapped text. `notes`: the comments under
/// rows (sorted). `whole`: a file in its own tab, which is only its lines. `read`: the height of
/// a row of a file shown as it reads.
pub fn layout(doc: &DiffDocument, only: Option<usize>, trailing: &[u32], notes: &[Slot], wrap: Option<Wrap<'_>>, whole: bool, read: impl Fn(usize, usize) -> f32) -> Layout {
    let mut next = trailing.iter().peekable();
    let mut note = notes.iter().peekable();
    let line_h = metrics().line_h;
    Layout::new(doc.rows.iter().enumerate().map(move |(ix, r)| {
        let mut extra = if next.peek().is_some_and(|&&t| t as usize == ix) {
            next.next();
            snap(H_EXPAND)
        } else {
            0.
        };
        if let Some(s) = note.next_if(|s| s.row as usize == ix) {
            extra += s.h;
        }
        if whole {
            match r.kind {
                RowKind::FileHeader => return 0.,
                RowKind::HunkHeader => return FILE_PAD,
                _ => {}
            }
        } else if ends_card(doc, ix) {
            extra += snap(CARD_FOOT);
        }
        match only {
            Some(f) if r.file as usize != f => 0.,
            _ => match wrap {
                _ if r.kind == RowKind::Read => read(r.file as usize, r.index as usize) + extra,
                Some(w) if r.kind == RowKind::Line => line_h * line_rows(doc, r, w) as f32 + extra,
                _ => row_height(r.kind) + extra,
            },
        }
    }))
}

/// Wrapping for [`layout`]: the columns of a side of a split row and of a one-column row, and what
/// is known of every line.
#[derive(Clone, Copy)]
pub struct Wrap<'a> {
    pub split: usize,
    pub full: usize,
    pub widths: &'a Widths,
}

/// How wide a document's lines are. Of a document with other lines nothing here holds.
#[derive(Default)]
pub struct Widths {
    /// Every line's width in columns, tabs expanded.
    cols: Vec<u32>,
    /// The rows a line last took when wrapped, and the columns it was wrapped at (0: it wasn't):
    /// a layout is made whenever a row changes, and wrapping is most of its work.
    rows: Vec<Cell<(u16, u16)>>,
}

impl Widths {
    /// Measures the lines added since the last time.
    pub fn measure(&mut self, doc: &DiffDocument) {
        let n = doc.diff.lines.len();
        if self.cols.len() > n {
            self.clear();
        }
        self.cols.extend((self.cols.len()..n).map(|l| crate::wrap::columns(&shown_text(doc, l)) as u32));
        self.rows.resize(n, Cell::default());
    }

    pub fn clear(&mut self) {
        self.cols.clear();
        self.rows.clear();
    }

    /// The width of line `l` in columns.
    fn of(&self, doc: &DiffDocument, l: usize) -> u32 {
        self.cols.get(l).copied().unwrap_or_else(|| crate::wrap::columns(&shown_text(doc, l)) as u32)
    }

    /// The rows line `l`, which is wider than `cols`, takes when wrapped at them.
    fn long_rows(&self, doc: &DiffDocument, l: usize, cols: usize) -> usize {
        let known = self.rows[l].get();
        if known.0 as usize == cols {
            return known.1 as usize;
        }
        let rows = crate::wrap::long_rows(&shown_text(doc, l), cols);
        if let (Ok(cols), Ok(rows)) = (cols.try_into(), rows.try_into()) {
            self.rows[l].set((cols, rows));
        }
        rows
    }
}

/// Rows a line row takes when wrapped: its longer side's.
pub fn line_rows(doc: &DiffDocument, r: &dv_core::doc::Row, w: Wrap<'_>) -> usize {
    let cols = if doc.split_file(r.file as usize) { w.split } else { w.full };
    [r.index, r.right]
        .into_iter()
        .filter(|&l| l != NO_ROW)
        .map(|l| match l as usize {
            l if w.widths.cols[l] as usize <= cols => 1,
            // Git's word on the last line is drawn in one.
            l if doc.diff.lines[l].kind == LineKind::NoNewline => 1,
            l => w.widths.long_rows(doc, l, cols),
        })
        .max()
        .unwrap_or(1)
}

/// Line `line`'s text as it is drawn, with what there is to say about its end.
pub fn shown_text(doc: &DiffDocument, line: usize) -> std::borrow::Cow<'_, str> {
    let text = doc.display_text(line);
    end_note(doc, line).map_or(text.into(), |note| (text.to_owned() + &note).into())
}

/// Where the rows of line `line` after the first start when it is wrapped at `cols`, in its text
/// with tabs expanded: broken with what is said at its end.
pub fn line_breaks(doc: &DiffDocument, line: usize, cols: usize) -> Vec<usize> {
    let end = expand_tabs(doc.display_text(line)).0.len();
    let mut cuts = crate::wrap::breaks(&expand_tabs(&shown_text(doc, line)).0, cols);
    cuts.retain(|&at| at <= end);
    cuts
}

/// What stands for the rest of a line that is cut, or for a line ending that others don't have.
fn end_note(doc: &DiffDocument, line: usize) -> Option<String> {
    let Some((more, changed)) = doc.left_out(line) else { return doc.tells_cr(line).then(|| "␍".to_owned()) };
    Some(format!(" ⋯ {} more{}", dv_core::doc::fmt_thousands(more as u64), if changed { ", changed" } else { "" }))
}

/// How line cells draw their text: scrolled sideways by `x`, or wrapped at `cols`.
#[derive(Clone, Copy)]
pub struct LineView {
    pub x: f32,
    pub cols: Option<usize>,
}

/// How far one line of a mouse wheel scrolls (before the speed setting).
/// Height of a file's horizontal scrollbar strip.
pub const HBAR_H: f32 = 12.;

/// A drag of a file's horizontal scrollbar thumb: the file, and the track's geometry
/// (`x0` in window coordinates).
#[derive(Clone, Copy)]
pub struct HScrollDrag {
    /// The document `file` is in.
    serial: u64,
    file: usize,
    x0: f32,
    track: f32,
    view: f32,
    content: f32,
    thumb: f32,
}
/// Space after a line's text.
const CODE_PAD: f32 = 16.;

/// A few words in the middle of the area.
fn message(text: impl Into<SharedString>) -> gpui::Div {
    div().flex().items_center().justify_center().text_color(c(FG_DIM)).child(glass::label(text.into()))
}

pub fn loading() -> gpui::Div {
    message("Loading…").debug_selector(|| "loading".into())
}

/// A file in its own tab is one card.
pub fn file_card<E: Styled>(el: E) -> E {
    el.mx(px(CARD_INSET))
        .mt(px(CARD_GAP))
        .mb(px(PANEL_FOOT))
        .rounded(radius(CARD_RADIUS))
        .border_1()
        .border_color(ca(HAIRLINE))
        .bg(ca(PAGE))
        .shadow(glass::card_shadow())
}

impl Review {
    /// Height of what is pinned over the top of the view: the file's header (none in a file's
    /// own tab).
    pub fn head_h(&self) -> f32 {
        if self.file.is_some() { 0. } else { head_h() }
    }

    /// Where a row's content starts: after the card's inset and border.
    pub fn row_x0(&self) -> f32 {
        if self.file.is_some() { 0. } else { ROW_X0 }
    }

    /// Width of a row's content.
    pub fn row_w(&self) -> f32 {
        self.area_w - 2. * self.row_x0()
    }

    /// Width of the line numbers of a one-column row: both sides', or the file's.
    pub fn numbers_w(&self) -> f32 {
        metrics().gutter_w * if self.file.is_some() { 1. } else { 2. }
    }

    /// Width of the code column of a line row: of a side of a split row, or of a one-column
    /// row.
    pub(crate) fn code_w(&self, split: bool) -> f32 {
        let m = metrics();
        let (side, numbers) = if split { ((self.row_w() - 1.) / 2., m.gutter_w) } else { (self.row_w(), self.numbers_w()) };
        (side - numbers - m.sign_w - CODE_PAD).max(m.char_w)
    }

    /// Whether `file`'s line rows are split in two sides.
    pub fn split_file(&self, file: usize) -> bool {
        self.shown.doc.as_ref().is_some_and(|d| d.split_file(file))
    }

    /// Width the code column of `file`'s lines has.
    pub fn code_width(&self, file: usize) -> f32 {
        self.code_w(self.split_file(file))
    }

    /// Columns the lines of split rows (or one-column rows) wrap at, when wrapping and the
    /// area's width is known.
    pub fn wrap_cols(&self, split: bool) -> Option<usize> {
        (self.wrap && self.area_w > 0.).then(|| (self.code_w(split) / metrics().char_w).floor().max(2.) as usize)
    }

    /// Columns `file`'s lines wrap at.
    pub fn file_wrap_cols(&self, file: usize) -> Option<usize> {
        self.wrap_cols(self.split_file(file))
    }

    /// Widest line of `file`, in columns.
    fn file_columns(&mut self, file: usize) -> u32 {
        let Some(doc) = &self.shown.doc else { return 0 };
        if self.shown.file_cols.len() != doc.diff.files.len() {
            self.shown.file_cols = vec![u32::MAX; doc.diff.files.len()];
        }
        if self.shown.file_cols[file] == u32::MAX {
            let span = file_span(doc, file);
            self.shown.file_cols[file] = doc.rows[span]
                .iter()
                .filter(|r| r.kind == RowKind::Line)
                .flat_map(|r| [r.index, r.right])
                .filter(|&l| l != NO_ROW)
                .map(|l| self.shown.widths.of(doc, l as usize))
                .max()
                .unwrap_or(0);
        }
        self.shown.file_cols[file]
    }

    /// How far `file`'s lines are scrolled sideways.
    pub fn file_x(&self, file: usize) -> f32 {
        if self.wrap && !self.is_pictured(file) { 0. } else { self.shown.scroll_x.get(&file).copied().unwrap_or(0.) }
    }

    /// How far `file`'s lines can scroll sideways: its widest line's end in view.
    pub fn max_x(&mut self, file: usize) -> f32 {
        if self.is_pictured(file) {
            return self.picture_max_x();
        }
        if self.wrap || self.area_w <= 0. {
            return 0.;
        }
        let w = self.code_width(file);
        (self.file_columns(file) as f32 * metrics().char_w - w).max(0.)
    }

    /// Scrolls `file`'s lines sideways to `x` (clamped).
    pub fn set_file_x(&mut self, file: usize, x: f32) {
        let x = x.clamp(0., self.max_x(file));
        if x > 0. {
            self.shown.scroll_x.insert(file, x);
        } else {
            self.shown.scroll_x.remove(&file);
        }
    }

    /// The file under window point `p`: the pinned header's, or the one whose rows are there.
    pub fn file_under(&self, p: gpui::Point<gpui::Pixels>) -> Option<usize> {
        let doc = self.shown.doc.as_ref().filter(|d| !d.rows.is_empty())?;
        let ly = f32::from(p.y - self.diff_scroll.bounds().origin.y);
        let (file, push) = self.sticky_header();
        if ly < push + self.head_h() {
            return Some(file);
        }
        let row = self.shown.layout.row_at(ly + self.scroll_y());
        Some(if self.one_file { self.shown.view_file } else { doc.file_at_row(row) })
    }

    /// The file whose header is pinned at the top, and how far the next file's header has
    /// pushed it up (0 or less).
    pub fn sticky_header(&self) -> (usize, f32) {
        self.sticky_header_at(self.scroll_y())
    }

    /// The same as the diff is scrolled to `y`.
    fn sticky_header_at(&self, y: f32) -> (usize, f32) {
        let Some(doc) = self.shown.doc.as_ref().filter(|d| !d.rows.is_empty()) else { return (0, 0.) };
        let first = self.shown.layout.row_at(y);
        let file = if self.one_file { self.shown.view_file } else { doc.file_at_row(first) };
        let push = doc
            .order
            .get(doc.position[file] as usize + 1)
            .filter(|_| !self.one_file)
            .map(|&f| self.shown.layout.top(doc.file_rows[f as usize] as usize))
            // After the last file, the comments on files that aren't in the diff.
            .or_else(|| (self.end_height() > 0.).then(|| self.shown.layout.total()))
            .map(|next| next - y - self.head_h())
            .filter(|&d| d < 0.)
            .unwrap_or(0.);
        (file, push)
    }

    /// How much of the top of the view the pinned header covers: less while the next file's card
    /// pushes it up, none past the diff.
    pub fn header_cover(&self) -> f32 {
        self.header_cover_at(self.scroll_y())
    }

    /// The same as the diff is scrolled to `y`.
    pub fn header_cover_at(&self, y: f32) -> f32 {
        if self.shown.doc.as_ref().is_none_or(|d| d.rows.is_empty()) {
            return 0.;
        }
        (self.head_h() + self.sticky_header_at(y).1).max(0.)
    }

    /// Where to scroll for what is at `top` in the content to be just under the pinned header: at
    /// the top of the view past the diff, where none is.
    pub fn scroll_for_top(&self, top: f32) -> f32 {
        if self.header_cover_at(top) == 0. { top } else { top - self.head_h() }
    }

    /// Mouse wheel and trackpad, scaled by the speed setting. Sideways (a trackpad swipe,
    /// or shift with a wheel) scrolls the long lines of the file under the pointer, unless
    /// lines wrap.
    fn wheel(&mut self, ev: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        self.drop_peek(cx);
        if let Some(dx) = crate::smooth::sideways(ev) {
            if let Some(file) = self.file_under(ev.position)
                && self.max_x(file) > 0.
            {
                let x = self.file_x(file) - dx;
                self.set_file_x(file, x);
                cx.notify();
            }
            return;
        }
        let (dy, lines) = match ev.delta {
            gpui::ScrollDelta::Lines(p) => (crate::smooth::wheel_lines(p).y, true),
            gpui::ScrollDelta::Pixels(p) => (f32::from(p.y), false),
        };
        if dy == 0. {
            return;
        }
        if lines {
            self.wheel_input.wheel(std::time::Instant::now(), -dy);
        } else {
            self.wheel_input.trackpad(crate::smooth::event_time(), -dy);
        }
        gpui::App::notify(cx, self.pane.entity_id());
    }

    /// A thin horizontal scrollbar at the bottom of the visible part of each file on screen
    /// whose lines are wider than the view (one per side, split).
    fn render_hbars(&mut self, on_screen: &[usize], cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.area_w <= 0. {
            return Vec::new();
        }
        let m = metrics();
        let (y, h) = (self.scroll_y(), self.viewport_height());
        let origin_x = f32::from(self.diff_scroll.bounds().origin.x);
        let mut out = Vec::new();
        for &file in on_screen {
            let split = self.split_file(file);
            let pictured = self.is_pictured(file);
            let view = if pictured { self.row_w() } else { self.code_width(file) };
            let max = self.max_x(file);
            let Some(doc) = &self.shown.doc else { break };
            if max <= 0. || doc.display(file) == FileDisplay::Folded {
                continue;
            }
            let header = doc.file_rows[file] as usize;
            let span = file_span(doc, file);
            // In the card's bottom strip, or at the bottom of the view while the card goes on.
            let top = (self.shown.layout.top(header + 1) - y).max(self.head_h());
            let bottom = (self.shown.layout.top(span.end) - y).min(h);
            if bottom - top < HBAR_H * 2. {
                continue;
            }
            let content = view + max;
            let x = self.file_x(file);
            let sides: &[crate::selection::SelSide] = if split {
                &[crate::selection::SelSide::Old, crate::selection::SelSide::New]
            } else {
                &[crate::selection::SelSide::Unified]
            };
            for (k, &side) in sides.iter().enumerate() {
                let x0 = if pictured { self.row_x0() } else { self.code_x0(side) };
                let track = if split { (self.row_w() - 1.) / 2. - m.gutter_w - m.sign_w } else { self.area_w - self.row_x0() - x0 } - 6.;
                let (left, thumb) = crate::ui::thumb(track, view, content, x);
                let group: SharedString = format!("hbar-{file}-{k}").into();
                let drag = HScrollDrag { serial: self.shown.serial, file, x0: origin_x + x0, track, view, content, thumb };
                out.push(
                    div()
                        .id(eid("hbar", file * 2 + k))
                        .group(group.clone())
                        .absolute()
                        .top(px(bottom - HBAR_H))
                        .left(px(x0))
                        .w(px(track))
                        .h(px(HBAR_H))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let at = f32::from(ev.position.x) - drag.x0;
                                this.hgrab = if (left..=left + thumb).contains(&at) { at - left } else { thumb / 2. };
                                let x = crate::ui::thumb_scroll(track, view, content, thumb, at - this.hgrab);
                                this.set_file_x(file, x);
                                cx.notify();
                            }),
                        )
                        .on_drag(drag, |_, _, _, cx| cx.new(|_| crate::ui::Nothing))
                        .child(
                            div()
                                .absolute()
                                .left(px(left))
                                .w(px(thumb))
                                .bottom(px(2.))
                                .h(px(6.))
                                .rounded(px(5.))
                                .bg(ca(THUMB))
                                .group_hover(group, |s| s.h(px(9.)).bg(ca(THUMB_HOVER))),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// What a right-click at window point `p` acts on: the file there, and the line (in the
    /// new file, or the deleted one) when on one.
    pub fn target_at(&self, p: gpui::Point<gpui::Pixels>) -> Option<crate::review::MenuTarget> {
        let file = self.file_under(p)?;
        let doc = self.shown.doc.as_ref()?;
        let ly = f32::from(p.y - self.diff_scroll.bounds().origin.y);
        let (y, gone) = (ly + self.scroll_y(), doc.diff.files[file].new_path.is_none());
        let on_header = ly < self.sticky_header().1 + self.head_h();
        let row = self.row_on_side(self.shown.layout.row_at(y), if gone { crate::selection::SelSide::Old } else { crate::selection::SelSide::New }, y);
        let line = row.filter(|&row| !on_header && doc.rows[row].file as usize == file).and_then(|row| {
            let (old, new) = crate::comments::numbers(doc, row);
            Some(if gone { old } else { new }).filter(|&n| n > 0)
        });
        Some(crate::review::MenuTarget::File { path: doc.diff.files[file].path().to_owned(), file, line, serial: self.shown.serial })
    }

    /// Scrolls `line`'s file sideways so its text `start..end` (byte offsets) is in view.
    pub fn reveal_x(&mut self, line: u32, start: u32, end: u32) {
        let Some(doc) = &self.shown.doc else { return };
        if self.wrap || self.area_w <= 0. {
            return;
        }
        let Some(row) = doc.line_row(line) else { return };
        let file = doc.rows[row as usize].file as usize;
        let text = doc.display_text(line as usize);
        let at = |o: u32| crate::wrap::columns(&text[..text.floor_char_boundary(o as usize)]) as f32 * metrics().char_w;
        let (x0, x1) = (at(start), at(end));
        let w = self.code_width(file);
        let x = self.file_x(file);
        if x0 < x || x1 > x + w {
            self.set_file_x(file, x0 - w / 3.);
        }
    }
}

/// Rows of `file`: its header to the next file's header.
pub fn file_span(doc: &DiffDocument, file: usize) -> std::ops::Range<usize> {
    let start = doc.file_rows[file] as usize;
    let end = doc.order.get(doc.position[file] as usize + 1).map_or(doc.rows.len(), |&f| doc.file_rows[f as usize] as usize);
    start..end
}

/// Gutter-wide button that shows hidden lines (⌥-click: all of them).
/// `loading`: they are on their way.
pub(crate) fn expand_button(id: ElementId, loading: bool, on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(metrics().gutter_w * 2.))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(ca(HUNK_GUTTER_BG))
        .text_color(c(HUNK_FG))
        .cursor_pointer()
        .hover(|s| s.bg(ca(HUNK_HOVER)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .map(|d| {
            let icon = app_icon("unfold-vertical").size(px(14.));
            if loading { d.child(crate::ui::later("expand-loading", crate::ui::spinner()).after(icon)) } else { d.child(icon) }
        })
        .tip_keys("Show more lines", Some("⌥-click: all"))
        .on_click(on_click)
}

fn sel_side(side: Side) -> crate::selection::SelSide {
    match side {
        Side::Both => crate::selection::SelSide::Unified,
        Side::Old => crate::selection::SelSide::Old,
        Side::New => crate::selection::SelSide::New,
    }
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
pub fn counts(add: u64, del: u64) -> impl IntoElement {
    counts_as(add, del, dv_core::doc::fmt_thousands)
}

/// Lines added and removed, written with `fmt`; nothing for none, nor a gap where it would be.
pub fn counts_as(add: u64, del: u64, fmt: impl Fn(u64) -> String) -> gpui::Div {
    counts_in(add, del, [FG_ADD, FG_DEL], fmt)
}

fn counts_in(add: u64, del: u64, [added, deleted]: [Tone; 2], fmt: impl Fn(u64) -> String) -> gpui::Div {
    let part = |sign: &str, n: u64, color: Tone| (n > 0).then(|| div().text_color(c(color)).child(format!("{sign}{}", fmt(n))));
    div().flex().flex_none().gap(px(6.)).font_family(mono_font()).text_size(tx(SMALL)).children(part("+", add, added)).children(part("−", del, deleted))
}

/// Columns a tab takes: it becomes this many spaces.
pub const TAB_WIDTH: usize = 4;

/// What is drawn for a character that draws nothing or reorders the text around it: code
/// must not read differently from what it is. Always one character, one column wide, for one.
pub const fn shown_as(ch: char) -> Option<char> {
    match ch {
        '\t'..='\r' => None,
        '\0'..='\x1f' => char::from_u32(0x2400 + ch as u32),
        '\x7f' => Some('\u{2421}'),
        '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}' => Some('\u{fffd}'),
        _ => None,
    }
}

/// Replaces tabs with spaces and hidden characters with visible ones; returns the new text
/// and, when there were any, the new offset of every original byte offset (plus the end).
pub(crate) fn expand_tabs(text: &str) -> (std::borrow::Cow<'_, str>, Option<Vec<u32>>) {
    // Most code is plain ASCII.
    let plain = text.bytes().all(|b| (0x20..0x7f).contains(&b));
    if plain || !text.chars().any(|ch| ch == '\t' || shown_as(ch).is_some()) {
        return (text.into(), None);
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut map = Vec::with_capacity(text.len() + 1);
    for ch in text.chars() {
        let start = out.len() as u32;
        map.extend((0..ch.len_utf8() as u32).map(|k| start + k));
        if ch == '\t' {
            out.push_str(&" ".repeat(TAB_WIDTH));
        } else {
            out.push(shown_as(ch).unwrap_or(ch));
        }
    }
    map.push(out.len() as u32);
    (out.into(), Some(map))
}

/// A byte of the original line, possibly past its displayed part.
pub(crate) fn expanded_offset(text: &str, map: Option<&[u32]>, offset: usize) -> usize {
    let at = text.floor_char_boundary(offset);
    map.map_or(at, |m| m[at] as usize)
}

impl Review {
    /// A file's own tab is one card: its head over what it shows, which fades in in it (`shows`).
    fn file_tab_card(&self, body: impl IntoElement, selector: &'static str, shows: f32, cx: &mut Context<Self>) -> gpui::Div {
        file_card(div().flex_1().min_w_0().flex().flex_col())
            .debug_selector(move || selector.into())
            .relative()
            .children(glass::page())
            .child(self.render_file_head(cx))
            .child(div().flex_1().min_h_0().flex().flex_col().opacity(shows).child(body))
    }

    /// What has the place of the diff's list while that isn't there, for the diff to be laid out for
    /// the room it will have. As high as the diff, it stays scrolled as it is.
    fn no_list(&self) -> gpui::Stateful<gpui::Div> {
        div().id("no-diff").track_scroll(&self.diff_scroll).child(div().h(px(self.content_height())))
    }

    /// `body` in `pane` instead of the diff's list, in the room of that.
    fn without_list(&self, pane: gpui::Stateful<gpui::Div>, body: AnyElement, selector: &'static str, shows: f32, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        // A file's card has the room it has with lines, beside the ruler.
        match self.file.is_some() {
            true => {
                let body = div().relative().flex_1().min_h_0().child(body).child(self.no_list().absolute().inset_0());
                pane.flex().child(self.file_tab_card(body, selector, shows, cx)).child(ruler_space())
            }
            false => {
                let room = div().absolute().inset_0().flex().child(self.no_list().flex_1().min_w_0().mb(px(PANEL_FOOT))).child(ruler_space());
                pane.child(body).child(room)
            }
        }
    }

    /// The diff's pane with nothing in it but its room.
    pub(crate) fn render_diff_room(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.without_list(div().id("diff-room").relative().flex_1().min_h_0().w_full(), div().into_any_element(), "diff-room", 1., cx)
    }

    /// The area's width, once something was drawn in it.
    pub(crate) fn measure_area(&mut self) {
        let w = f32::from(self.diff_scroll.bounds().size.width);
        if w > 0. {
            self.area_w = w;
        }
    }

    /// Brings what the diff shows up to date, before anything of the frame reads where it is.
    pub fn prepare_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.shown.hl_after_frame) {
            self.shown.hl_running = true;
            // The document's first frame: highlight the rest once it is drawn, so that the
            // work doesn't slow it down.
            let (serial, this) = (self.shown.serial, cx.weak_entity());
            window.on_next_frame(move |_, cx| {
                this.update(cx, |this, cx| {
                    if this.shown.serial == serial {
                        this.highlight(cx);
                    }
                })
                .ok();
            });
        }
        self.highlight_shown(cx);
        self.text_system = Some(window.text_system().clone());
        #[cfg(feature = "bench")]
        if self.shown.doc.is_some()
            && let Some(s) = crate::bench_hook::frame()
        {
            if s.done {
                std::process::exit(0);
            }
            let row = (s.top_row.floor() as usize).min(self.shown.layout.len().saturating_sub(1));
            let within = if self.shown.layout.is_empty() { 0. } else { (s.top_row.fract() as f32) * self.shown.layout.height(row) };
            let y = self.shown.layout.top(row) + within;
            self.diff_scroll.set_offset(gpui::point(px(0.), px(-y)));
            if s.query != self.query {
                self.set_query_text(s.query, window, cx);
            }
            window.request_animation_frame();
        }
        // An animated scroll: the next step, unless the user scrolled meanwhile.
        if let Some(g) = self.shown.glide {
            if (self.scroll_y() - g.last).abs() > 1. {
                self.shown.glide = None;
            } else {
                let (y, done) = g.at(std::time::Instant::now());
                self.diff_scroll.set_offset(gpui::point(px(0.), px(-y)));
                self.shown.glide = (!done).then_some(g.moved_to(y));
                self.draw_pane_next(window);
            }
        }
        // Empty strips that scrolled away go (keeping what is on screen in place).
        if !self.shown.trailing_idle.is_empty() {
            self.drop_idle_trailing();
        }
        self.fit_diff(window, cx);
        // Dragging a selection past the top or bottom edge scrolls toward the pointer.
        if self.drag_autoscroll() {
            self.draw_pane_next(window);
        }
    }

    /// Lays out what the diff shows for the room it has.
    pub(crate) fn fit_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Wrapped rows follow the area's width: wrap again when it changes.
        self.measure_area();
        self.follow_previews(window, cx);
        if self.area_w > 0. && (self.wrap && (self.area_w - self.shown.wrapped_w).abs() >= 0.5 || self.previews_outdated()) {
            self.width_changed();
        }
        self.lay_previews(window, cx);
        self.draw_pictures(window, cx);
        self.measure_comments(window, cx);
        // With the cards measured and the diff where this frame shows it: a frame drawn last
        // is watched too.
        self.watch_unseen(window, cx);
        // Also with no diff: a message is outlined in the list too.
        self.flash_drawn = self.render_flash(window, cx).map(IntoElement::into_any_element);
    }

    /// `shows`: how far a file's lines have faded in, in its card.
    pub fn render_diff_pane(&mut self, shows: f32, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let flash = self.flash_drawn.take();
        let pane = div()
            .id("diff-pane")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .key_context(DIFF)
            .track_focus(&self.diff_focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.diff_focus, cx)));
        let Some(doc) = &self.shown.doc else {
            let chosen = self.file.as_ref().is_none_or(|f| f.is_chosen());
            let (body, selector) = match &self.state {
                LoadState::Failed(e) => {
                    let gone = !self.repo.path().exists();
                    let (title, detail): (&str, SharedString) = if gone {
                        ("Worktree not found", crate::workspace::display_path(self.repo.path()).into())
                    } else {
                        let what = match &self.file {
                            None => "Can't load this comparison",
                            Some(_) if chosen => "Can't show this file",
                            Some(_) => "Can't show these files",
                        };
                        (what, e.trim().to_owned().into())
                    };
                    let mut actions = vec![text_button("close-failed-tab", "Close tab")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(crate::review::ReviewEvent::CloseRequested)))
                        .into_any_element()];
                    if !gone {
                        actions.insert(
                            0,
                            text_button("retry", "Retry").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry(cx))).into_any_element(),
                        );
                    }
                    (crate::ui::error_panel(title, detail, actions).into_any_element(), "file-card")
                }
                LoadState::Ready if !chosen => (no_file().into_any_element(), "no-file"),
                LoadState::Ready if let Some(f) = &self.file => (no_lines(format!("Not in {}", f.version.label)).into_any_element(), "no-lines"),
                _ => (loading().size_full().into_any_element(), "file-card"),
            };
            return self.without_list(pane, body, selector, shows, cx);
        };
        if doc.diff.files.is_empty() {
            // What was said about changes that are gone is still there.
            let cards = self.render_end_cards(cx);
            if self.comments.end.is_empty() {
                return pane.child(message("No changes").size_full());
            }
            return pane.child(
                div().id("end-cards").size_full().overflow_y_scroll().track_scroll(&self.diff_scroll).children(cards).child(
                    div().h(px(BOTTOM_PAD)).flex().items_center().justify_center().text_color(c(FG_DIM)).child(glass::label("No changes")),
                ),
            );
        }
        if doc.order.is_empty() {
            let hidden = div().size_full().flex().flex_col().items_center().justify_center().gap(px(12.)).text_color(c(FG_DIM)).child(glass::label(match doc.diff.files.len() {
                    1 => "1 file hidden".to_owned(),
                    n => format!("{} files hidden", dv_core::doc::fmt_thousands(n as u64)),
                }))
                .child(div().debug_selector(|| "show-hidden".into()).child(glass::capsule(text_button("show-hidden", "Show").on_clear(false).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let all = this.shown.doc.as_ref().map_or(0, |d| d.diff.files.len());
                    this.show_hidden(&(0..all).collect::<Vec<_>>(), cx);
                })))));
            if self.comments.end.is_empty() {
                return pane.child(hidden);
            }
            return pane.child(
                div().id("end-cards").size_full().overflow_y_scroll().track_scroll(&self.diff_scroll)
                    .child(hidden.h(px(self.hidden_message_h())))
                    .children(self.render_end_cards(cx))
                    .child(div().h(px(BOTTOM_PAD))),
            );
        }

        if self.file.is_some() && doc.diff.lines.is_empty() && self.whole_picture().is_none() {
            return pane.flex().child(self.file_tab_card(no_lines("Empty file"), "no-lines", shows, cx)).child(ruler_space());
        }

        self.header_text.borrow_mut().clear();
        let y = self.scroll_y();
        let h = self.viewport_height();
        let mut range = self.shown.layout.visible(y, h, 1);
        if self.one_file {
            let span = file_span(doc, self.shown.view_file);
            range = range.start.max(span.start)..range.end.min(span.end).max(range.start.max(span.start));
        }
        // Each file on screen scrolls sideways on its own, as far as its widest line needs.
        let on_screen: Vec<usize> = {
            let mut v: Vec<usize> = range.clone().map(|ix| doc.rows[ix].file as usize).collect();
            v.dedup();
            v
        };
        let wrapping = self.shown.wrapped_w > 0.;
        let views: Vec<(usize, LineView)> = on_screen
            .iter()
            .map(|&f| match self.file_wrap_cols(f).filter(|_| wrapping && !self.is_pictured(f)) {
                Some(cols) => (f, LineView { x: 0., cols: Some(cols) }),
                None => {
                    let x = self.file_x(f);
                    self.set_file_x(f, x);
                    (f, LineView { x: self.file_x(f), cols: None })
                }
            })
            .collect();
        // Every row drawn is of a file on screen.
        let view_of = |f: usize| views.iter().find(|(g, _)| *g == f).map_or(LineView { x: 0., cols: None }, |(_, v)| *v);
        let hbars = self.render_hbars(&on_screen, cx);
        let Some(doc) = &self.shown.doc else { return pane };
        let mono = code_font();
        let current = self.highlights().1;
        // Files whose "more lines below" strip is on screen or within a screen of it: read them
        // to learn whether anything is hidden there, before a strip that hides nothing shows.
        // Of one file, its rows only: the others' take no room, so a screen ends past all of them.
        let mut near = self.shown.layout.visible((y - h).max(0.), h * 3., 0);
        if self.one_file {
            let span = file_span(doc, self.shown.view_file);
            near = near.start.max(span.start)..near.end.min(span.end);
        }
        let to_read: Vec<usize> = near
            .filter(|&ix| self.shown.trailing.binary_search(&(ix as u32)).is_ok())
            .map(|ix| doc.rows[ix].file as usize)
            .filter(|f| !self.shown.file_texts.contains_key(f) && !self.shown.texts_reading.contains(f))
            .collect();
        // A row is a slice of its file's card: the card's sides, and under its last row the
        // card's rounded bottom.
        let card_side = |d: gpui::Div| d.flex_none().border_l_1().border_r_1().border_color(ca(HAIRLINE)).bg(ca(PAGE));
        let whole = self.file.is_some();
        // Rows start under the pinned header: what is above shows the glass, and the next
        // file's card, which pushes the header up.
        let (sticky_file, push) = self.sticky_header();
        let clip = if whole { y } else { y + self.head_h() + push };
        // From where to where a file's card is, near the view.
        let card_part = |f: usize| {
            let top = (self.shown.layout.top(doc.file_rows[f] as usize) + snap(CARD_GAP)).max(y - 100.);
            (top, self.shown.layout.top(file_span(doc, f).end).min(y + h + 100.))
        };
        // A card is drawn in slices; its shadow is one, around the part of it near the view.
        let shadows: Vec<AnyElement> = on_screen
            .iter()
            .filter(|_| !whole)
            .map(|&f| {
                let (top, bottom) = card_part(f);
                div()
                    .absolute()
                    .top(px(top - clip))
                    .left(px(CARD_INSET))
                    .right(px(CARD_INSET))
                    .h(px((bottom - top).max(0.)))
                    .rounded(radius(CARD_RADIUS))
                    .shadow(glass::card_shadow())
                    .children(glass::page())
                    .into_any_element()
            })
            .collect();
        // Around a file that only what is new is shown of: over its card's edges, where nothing moves.
        let frames: Vec<AnyElement> = on_screen
            .iter()
            .filter(|&&f| !whole && doc.diff.files[f].since_viewed.is_some())
            .map(|&f| {
                let (top, bottom) = card_part(f);
                new_frame().debug_selector(move || format!("new-frame-{f}")).top(px(top - clip - 1.)).left(px(CARD_INSET - 1.)).right(px(CARD_INSET - 1.)).h(px((bottom - top + 2.).max(0.))).border_2().rounded(radius(CARD_RADIUS + 1.)).into_any_element()
            })
            .collect();
        // The row with the field typed in is there wherever the view is: else the keys would go nowhere.
        let typed_on = self.comments.focused.and_then(|d| self.comments.card_of(d)).and_then(|card| {
            let row = self.comments.slots.iter().find(|s| s.cards.contains(&card))?.row as usize;
            (!self.one_file || doc.rows[row].file as usize == self.shown.view_file).then(|| (row, self.comments.side(card)))
        });
        let typed_in = typed_on.map(|t| t.0).filter(|row| !range.contains(row));
        self.pointed.set(self.row_under(window.mouse_position()));
        let rows: Vec<AnyElement> = range
            .chain(typed_in)
            .map(|ix| {
                let h = self.shown.layout.height(ix);
                let top = self.shown.layout.top(ix) - clip;
                if whole {
                    if doc.rows[ix].kind == RowKind::Line {
                        return self.code_line(doc, ix, Place::By { top, inset: 0., h, card: false }, &mono, current, view_of(0), cx);
                    }
                    let line = doc.rows[ix].kind == RowKind::Read;
                    return div()
                        .absolute()
                        .top(px(self.shown.layout.top(ix) - clip))
                        .left_0()
                        .right_0()
                        .h(px(h))
                        .when(line, |d| d.child(self.render_row(doc, ix, &mono, current, view_of(0), cx)))
                        .into_any_element();
                }
                let row = div()
                    .absolute()
                    .top(px(self.shown.layout.top(ix) - clip))
                    .left(px(CARD_INSET))
                    .right(px(CARD_INSET))
                    .h(px(h))
                    .flex()
                    .flex_col();
                let file = doc.rows[ix].file as usize;
                if doc.rows[ix].kind == RowKind::FileHeader {
                    return row
                        .child(div().h(px(CARD_GAP)).flex_none())
                        .child(div().flex_1().child(self.file_header(doc, file, None, cx)))
                        .into_any_element();
                }
                let view = view_of(file);
                let trailing = self.shown.trailing.binary_search(&(ix as u32)).is_ok();
                let idle = self.shown.trailing_idle.contains(&file);
                let foot = ends_card(doc, ix);
                let slot = self.comments.slot(ix).filter(|_| !self.shown.previews.flowing(&doc.rows[ix]));
                let notes_h = slot.map_or(0., |s| s.h);
                if doc.rows[ix].kind == RowKind::Line && slot.is_none() && !trailing && !foot {
                    return self.code_line(doc, ix, Place::By { top, inset: CARD_INSET, h, card: true }, &mono, current, view, cx);
                }
                let content_h = h - notes_h - if trailing { snap(H_EXPAND) } else { 0. } - if foot { snap(CARD_FOOT) } else { 0. };
                let gap = doc.diff.files[file].hunks.len();
                row.child(card_side(div()).h(px(content_h)).child(self.render_row(doc, ix, &mono, current, view, cx)))
                    .when_some(slot, |d, s| {
                        let split = doc.split_file(file);
                        d.child(
                            card_side(div())
                                .relative()
                                .h(px(notes_h))
                                .overflow_hidden()
                                .when(split, |d| d.child(div().absolute().top_0().bottom_0().left(px((self.row_w() - 1.) / 2.)).w(px(1.)).bg(ca(HAIRLINE))))
                                .children(self.render_slot(&s.cards, file, cx)),
                        )
                    })
                    // A strip that turned out to hide nothing is plain card space until it goes.
                    .when(trailing, |d| {
                        d.child(card_side(div()).h(px(H_EXPAND)).when(!idle, |d| {
                            d.child(
                                div()
                                    .size_full()
                                    .flex()
                                    .bg(ca(HUNK_BG))
                                    .border_t_1()
                                    .border_color(ca(HUNK_BORDER))
                                    .child(expand_button(eid("expand-end", file), self.is_revealing(file, gap), cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                        this.expand(file, gap, ev.modifiers().alt, cx)
                                    }))),
                            )
                        }))
                    })
                    .when(foot, |d| {
                        d.child(
                            div()
                                .h(px(CARD_FOOT))
                                .flex_none()
                                .border_l_1()
                                .border_r_1()
                                .border_b_1()
                                .border_color(ca(HAIRLINE))
                                .rounded_b(radius(CARD_RADIUS))
                                .bg(ca(PAGE)),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        // Comments on files that aren't in the diff.
        let end = (self.end_height() > 0.).then(|| {
            div()
                .absolute()
                .top(px(self.shown.layout.total() - clip))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .children(self.render_end_cards(cx))
        });
        // The header of the file at the top stays pinned; the next file's card pushes it up.
        let sticky = (!whole).then(|| div()
            .absolute()
            .top(px(push))
            .left_0()
            .right_0()
            .h(px(head_h()))
            .pt(px(CARD_GAP))
            .px(px(CARD_INSET))
            .child(
                div()
                    .relative()
                    .size_full()
                    .rounded_t(radius(CARD_RADIUS))
                    // Over its card's rows; pushed up, it is all that shows of the card.
                    .map(|d| if push < 0. {
                        d.rounded_b(radius(CARD_RADIUS)).shadow(glass::card_shadow())
                    } else {
                        d.shadow(vec![gpui::BoxShadow {
                            color: ca(HEADER_SHADOW),
                            offset: gpui::point(px(0.), px(7.)),
                            blur_radius: px(12.),
                            spread_radius: px(-5.),
                            inset: false,
                        }])
                    })
                    .child(self.file_header(doc, sticky_file, Some(push), cx))
                    .when(doc.diff.files[sticky_file].since_viewed.is_some(), |d| {
                        let frame = new_frame().top(px(-1.)).left(px(-1.)).right(px(-1.)).rounded_t(radius(CARD_RADIUS + 1.));
                        d.child(match push < 0. || self.ends_at_header(sticky_file) {
                            true => frame.bottom(px(-1.)).border_2().rounded_b(radius(CARD_RADIUS + 1.)),
                            false => frame.bottom_0().border_t_2().border_l_2().border_r_2(),
                        })
                    }),
            ));

        let marks = self.render_marks(clip);
        let beside = self.render_beside(window, cx);
        let tools = (!whole).then(|| self.fold_buttons(cx));

        // While a selection is being dragged, the pointer is followed anywhere in the window.
        let follow = self.shown.selecting.then(|| {
            let review = cx.entity().downgrade();
            gpui::canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let r = review.clone();
                    window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            r.update(cx, |this, cx| match ev.pressed_button {
                                Some(MouseButton::Left) => this.select_drag(ev.position, cx),
                                _ => this.select_release(cx),
                            })
                            .ok();
                        }
                    });
                    let r = review.clone();
                    window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble && ev.button == MouseButton::Left {
                            r.update(cx, |this, cx| this.select_release(cx)).ok();
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        let area = div()
            .id("diff-area")
            .relative()
            .flex_1()
            .min_w_0()
            // A file's card holds it; a comparison's cards are in it.
            .map(|d| if whole { d.min_h_0() } else { d.mb(px(PANEL_FOOT)) })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                if ev.modifiers.secondary(cx)
                    && let Some(name) = this.link_at(ev.position, cx)
                {
                    return this.go_to_definition(name, window, cx);
                }
                this.press_code(cx);
                this.nav.landed = None;
                this.select_press(ev, cx)
            }))
            .on_hover(cx.listener(|this, over: &bool, window, cx| {
                if !over {
                    this.left_code(window.mouse_position(), window, cx);
                }
            }))
            // Over the diff; past its edges the listeners in `follow` take over.
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| {
                // Another line has the plus.
                if this.row_under(ev.position) != this.pointed.get() {
                    gpui::App::notify(cx, this.pane.entity_id());
                }
                match ev.pressed_button {
                    Some(MouseButton::Left) => this.select_drag(ev.position, cx),
                    _ => {
                        this.let_go_of_comment(ev.position, cx);
                        this.point(ev.position, ev.modifiers.secondary(cx), window, cx)
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &gpui::MouseUpEvent, _, cx| this.select_release(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &gpui::MouseDownEvent, _, _| {
                this.menu_target = this.target_at(ev.position);
                this.menu_name = this.name_at(ev.position);
                let side = this.side_at(f32::from(ev.position.x));
                this.menu_row = this.pos_at(ev.position, side, true).map(|p| (p.row as usize, side)).filter(|&(row, side)| this.file.is_none() && this.plus_lines(row, side).is_some());
            }))
            .child(
                div()
                    .id("diff-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.diff_scroll)
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(self.content_height()))
                            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                                cx.stop_propagation();
                                this.wheel(ev, cx);
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(clip))
                                    .left_0()
                                    .right_0()
                                    .h(px((y + h - clip).max(0.)))
                                    .overflow_hidden()
                                    .children(shadows)
                                    .children(rows)
                                    .children(self.render_columns(clip, y + h, typed_on, cx))
                                    .children(frames)
                                    .children(marks)
                                    .children(end),
                            ),
                    ),
            )
            .child(crate::vlist::is_filled("diff", &self.diff_scroll, (y, y + h), self.content_height()))
            .children(hbars)
            // Pushed up, it goes under the area's edge, not over the bar above.
            .children(sticky.map(|s| div().absolute().top_0().left_0().right_0().h(px(head_h() + 24.)).overflow_hidden().child(s)))
            .children(flash)
            .children(tools)
            .children(beside)
            .children(self.render_find_bar(window, cx))
            .children(follow)
            .context_menu(crate::menus::diff_menu(cx.entity().downgrade()));
        let ruler = self.render_ruler(cx);
        for f in to_read {
            self.look_below(f, cx);
        }
        pane.flex()
            .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<crate::ruler::RulerDrag>, _, cx| {
                this.ruler_drag_to(ev.event.position.y, cx)
            }))
            .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<HScrollDrag>, _, cx| {
                let d = *ev.drag(cx);
                // Another diff by now: the bar is gone.
                if d.serial != this.shown.serial {
                    return;
                }
                let at = f32::from(ev.event.position.x) - d.x0;
                let x = crate::ui::thumb_scroll(d.track, d.view, d.content, d.thumb, at - this.hgrab);
                this.set_file_x(d.file, x);
                cx.notify();
            }))
            .on_drop(cx.listener(|this, _: &crate::ruler::RulerDrag, _, cx| {
                this.ruler.grab = None;
                cx.notify();
            }))
            .child(match whole {
                true => self.file_tab_card(area, "file-card", shows, cx).into_any_element(),
                false => area.into_any_element(),
            })
            .child(ruler)
    }

    /// Folds all the files, and unfolds them: over the diff's corner. The wheel scrolls the code
    /// under them.
    fn fold_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (folded, files) = self.shown.doc.as_ref().map_or((0, 0), |d| (d.folded_count(), d.diff.files.len()));
        let one = |id: &'static str, icon: &str, fold: bool, does: bool, tip: &'static str, keys: &'static str| {
            icon_button_if(id, app_icon(icon), does)
                .debug_selector(move || id.to_owned())
                .tip_keys(tip, Some(keys))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_all_folded(fold, cx)))
        };
        let fold = one("collapse-all", "list-chevrons-down-up", true, folded < files, "Collapse all files", "⌥⌘[");
        let unfold = one("expand-all", "list-chevrons-up-down", false, folded > 0, "Expand all files", "⌥⌘]");
        glass::over_code(
            div().block_mouse_except_scroll().absolute().bottom(px(TOOLS_BOTTOM)).right(px(30.)).h(px(TOOLS_H)).p(px(3.)).flex().gap(px(2.)).child(fold).child(unfold),
        )
    }

    fn render_row(
        &self,
        doc: &DiffDocument,
        ix: usize,
        mono: &gpui::Font,
        current: Option<dv_core::Match>,
        view: LineView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = doc.rows[ix];
        let file = row.file as usize;
        match row.kind {
            RowKind::FileHeader => self.file_header(doc, file, None, cx).into_any_element(),
            RowKind::HunkHeader => {
                let section = doc.row_text(&row);
                let label = if section.is_empty() { doc.hunk_label(&row) } else { format!("{} {}", doc.hunk_label(&row), section) };
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .bg(ca(HUNK_BG))
                    .border_t_1()
                    .border_b_1()
                    .border_color(ca(HUNK_BORDER))
                    .in_code_font()
                    .text_size(px(metrics().code - 0.5))
                    .text_color(c(HUNK_FG))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(if doc.hidden_lines(file, row.index as usize, None).is_some() {
                        let gap = row.index as usize;
                        expand_button(eid("expand", ix), self.is_revealing(file, gap), cx.listener(move |this, ev: &ClickEvent, _, cx| this.expand(file, gap, ev.modifiers().alt, cx)))
                            .into_any_element()
                    } else {
                        div().w(px(metrics().gutter_w * 2.)).h_full().flex_none().bg(ca(HUNK_GUTTER_BG)).into_any_element()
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
                    .bg(ca(PAGE))
                    .text_size(tx(TEXT))
                    .text_color(c(FG_DIM))
                    .child(match self.picture_on_its_way(file) {
                        Some(says) => div().flex_1().child(says),
                        None => div().flex_1().child(doc.card_label(file)),
                    })
                    .when(can_open, |d| {
                        d.child(
                            text_button(eid("card", file), if open { "Hide" } else { "Show" })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_card(file, cx))),
                        )
                    })
                    .into_any_element()
            }
            RowKind::Line => self.code_line(doc, ix, Place::Within, mono, current, view, cx),
            RowKind::Read => self.render_read(doc, ix, cx),
        }
    }

    /// The row at `p`, whatever is over it there.
    fn row_under(&self, p: gpui::Point<gpui::Pixels>) -> Option<usize> {
        let at = self.diff_scroll.bounds();
        at.contains(&p).then(|| self.shown.layout.row_at(f32::from(p.y - at.top()) + self.scroll_y()))
    }

    /// A line row at `place`. The one the pointer is on has the plus that comments on it.
    #[allow(clippy::too_many_arguments)]
    fn code_line(&self, doc: &DiffDocument, ix: usize, place: Place, mono: &gpui::Font, current: Option<dv_core::Match>, view: LineView, cx: &mut Context<Self>) -> AnyElement {
        let row = doc.rows[ix];
        let of = |line: u32| (line != NO_ROW).then_some(line);
        let sides: &[(Option<u32>, Side)] = match doc.split_file(row.file as usize) {
            true => &[(of(row.index), Side::Old), (of(row.right), Side::New)],
            false => &[(Some(row.index), Side::Both)],
        };
        let line = |place| CodeLine::new(self.lines_held.clone(), place, self.shown.layout.top(ix), sides.iter().map(|&(line, side)| self.line_cell(doc, ix, line, side, mono, current, view)));
        if self.pointed.get() != Some(ix) {
            return line(place).into_any_element();
        }
        let pluses: Vec<AnyElement> = sides.iter().enumerate().filter_map(|(i, &(line, side))| {
            let group = SharedString::from(format!("line-{i}"));
            let plus = self.line_plus(doc, ix, line?, side, group.clone(), cx)?;
            let w = 1. / sides.len() as f32;
            // The right side starts after the line between them.
            let x = if i > 0 { px(0.5) } else { px(0.) };
            Some(div().group(group).absolute().top_0().bottom_0().left(gpui::relative(w * i as f32)).ml(x).w(gpui::relative(w)).child(plus).into_any_element())
        }).collect();
        match place {
            Place::Within => div().relative().size_full().child(line(place)).children(pluses).into_any_element(),
            Place::By { top, inset, h, card } => {
                let inset = px(inset + if card { 1. } else { 0. });
                let over = div().absolute().top(px(top)).left(inset).right(inset).h(px(h)).children(pluses);
                div().absolute().inset_0().child(line(place)).child(over).into_any_element()
            }
        }
    }

    /// The plus over the sign of `line`, if that can be commented on.
    fn line_plus(&self, doc: &DiffDocument, row: usize, line: u32, side: Side, group: SharedString, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = &doc.diff.lines[line as usize];
        // One that was viewed and is gone may be on neither side.
        let on_side = match side {
            Side::Both => line.old_no.max(line.new_no),
            Side::Old => line.old_no,
            Side::New => line.new_no,
        };
        let numbers = if side == Side::Both { self.numbers_w() } else { metrics().gutter_w };
        (self.file.is_none() && takes_comments(line.kind) && on_side > 0).then(|| self.plus_button(row, sel_side(side), numbers, group, cx))
    }

    /// One side of a line row (or the whole row, unified). `None`: the empty side of a
    /// split row.
    #[allow(clippy::too_many_arguments)]
    fn line_cell(&self, doc: &DiffDocument, row: usize, line: Option<u32>, side: Side, mono: &gpui::Font, current: Option<dv_core::Match>, view: LineView) -> LineCell {
        let Some(l) = line else { return LineCell { empty: Some(ca(SPLIT_EMPTY_BG)), ..LineCell::default() } };
        let li = l as usize;
        let line = &doc.diff.lines[li];
        let colors = line_colors(line.kind);
        let text = doc.display_text(li);
        let matches = self.highlights().0.for_line(l);
        let is_current = current.is_some_and(|m| m.line == l);
        let sel = if line.kind == LineKind::NoNewline { None } else { self.selected_in_row(row, sel_side(side)) };
        let selected = sel.as_ref().map(|(r, _)| r.start as u32..r.end as u32);
        let runs = runs(text, doc.highlights.line(li), doc.changed.ranges(li), colors.emphasis, matches, current, selected);
        let (shown, map) = expand_tabs(text);
        let at = |o: u32| expanded_offset(text, map.as_deref(), o as usize);
        let mut text_runs: Vec<TextRun> = runs
            .iter()
            .map(|r| TextRun {
                len: at(r.end) - at(r.start),
                font: mono.clone(),
                // A file by itself has no changes to tell from the rest.
                color: ca(if self.file.is_some() { r.fg } else { ink(line.kind, r) }),
                background_color: r.bg.map(ca),
                underline: None,
                strikethrough: None,
            })
            .collect();
        let m = metrics();
        let mut shown = shown.into_owned();
        if let Some(note) = end_note(doc, li) {
            shown.push_str(&note);
            text_runs.push(TextRun {
                len: note.len(),
                font: mono.clone(),
                color: c(FG_DIM),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
        let cuts = match view.cols {
            Some(cols) if line.kind != LineKind::NoNewline => crate::wrap::breaks(&shown, cols),
            _ => Vec::new(),
        };
        // A selection that goes on to the next line covers this one's end.
        if sel.as_ref().is_some_and(|(_, more)| *more) {
            shown.push(' ');
            text_runs.push(TextRun {
                len: 1,
                font: mono.clone(),
                color: ca(CLEAR),
                background_color: Some(ca(SELECT_BG)),
                underline: None,
                strikethrough: None,
            });
        }
        let code = if line.kind == LineKind::NoNewline {
            let text = "No newline at end of file";
            let font = gpui::Font { style: gpui::FontStyle::Italic, ..mono.clone() };
            vec![Piece { text: text.into(), runs: vec![TextRun { len: text.len(), font, color: c(FG_LINE_NO), background_color: None, underline: None, strikethrough: None }], hang: 0. }]
        } else if cuts.is_empty() {
            vec![Piece { text: shown.into(), runs: text_runs, hang: 0. }]
        } else {
            // Each wrapped row with its share of the runs.
            let runs: Vec<(usize, TextRun)> = text_runs.into_iter().map(|r| (r.len, r)).collect();
            let mut starts = vec![0];
            starts.extend(cuts.iter().copied());
            starts.push(shown.len());
            let hang = view.cols.map_or(0, |cols| crate::wrap::hang(&shown, cols)) as f32 * m.char_w;
            crate::wrap::split_runs(&runs, &cuts)
                .into_iter()
                .enumerate()
                .map(|(k, runs)| Piece {
                    text: shown[starts[k]..starts[k + 1]].to_owned().into(),
                    runs: runs.into_iter().map(|(len, r)| TextRun { len, ..r }).collect(),
                    hang: if k > 0 { hang } else { 0. },
                })
                .collect()
        };
        let covered = match side {
            Side::Both => self.comments.is_covered(row, dv_core::comments::Side::New) || self.comments.is_covered(row, dv_core::comments::Side::Old),
            Side::Old => self.comments.is_covered(row, dv_core::comments::Side::Old),
            Side::New => self.comments.is_covered(row, dv_core::comments::Side::New),
        };
        LineCell {
            empty: None,
            bg: colors.bg.map(ca),
            bar: change_bar(line.kind).filter(|_| self.file.is_none()).map(ca),
            numbers: match side {
                Side::Both if self.file.is_none() => [line.old_no, line.new_no].into_iter().collect(),
                Side::Old if self.file.is_none() => std::iter::once(line.old_no).collect(),
                Side::Both | Side::New => std::iter::once(line.new_no).collect(),
                Side::Old => Default::default(),
            },
            number_color: c(colors.number),
            number_bg: colors.gutter_bg.map(ca),
            sign: colors.sign,
            sign_color: c(colors.sign_color),
            code,
            x: if cuts.is_empty() && line.kind != LineKind::NoNewline { view.x } else { 0. },
            edges: [covered.then(|| c(ACCENT)), is_current.then(|| c(MATCH_EDGE))].into_iter().flatten().collect(),
        }
    }

    /// Whether file `file`'s header is all there is of its card: it is folded.
    fn ends_at_header(&self, file: usize) -> bool {
        let Some(doc) = &self.shown.doc else { return true };
        doc.rows.get(doc.file_rows[file] as usize + 1).is_none_or(|n| n.kind == RowKind::FileHeader)
    }

    /// The button that shows only what is new in file `file`, or all of its change again: the same
    /// either way, that nothing beside it moves.
    fn since_viewed_button(&self, file: usize, sticky: bool, said: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.wants_since_viewed(file);
        let (fg, bg) = if on { (c(ON_NEW), c(NEW_EDGE)) } else { (c(FG), ca(OUTDATED_BG)) };
        crate::ui::pill(eid(if sticky { "since-viewed-sticky" } else { "since-viewed" }, file), fg, bg)
            .debug_selector(move || format!("since-viewed-{file}"))
            .border_color(c(NEW_EDGE))
            .cursor_pointer()
            .hover(move |s| if on { s.opacity(crate::ui::POINTED) } else { s.bg(ca(NEW_HOVER)) })
            .child(if said { "New since viewed" } else { "New" })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .tip_keys(if on { "Show the whole change" } else { "Show only what is new since you viewed it" }, Some("⌥V"))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_since_viewed(file, cx)
            }))
    }

    /// `pinned`: at the top of the view, and how far pushed up (see [`Review::sticky_header`]).
    pub fn file_header(&self, doc: &DiffDocument, file: usize, pinned: Option<f32>, cx: &mut Context<Self>) -> impl IntoElement {
        let sticky = pinned.is_some();
        let f = &doc.diff.files[file];
        let path = f.path();
        let (dir, name) = match path.rfind('/') {
            Some(i) => (&path[..=i], &path[i + 1..]),
            None => ("", path),
        };
        let folded = doc.display(file) == FileDisplay::Folded;
        let generated = doc.cards[file].is_some_and(|c| c.is_generated());
        let (marks, view) = (self.views_known(), self.view(file));
        // A narrow diff keeps its room for the path: the box says what it is when pointed at.
        let says_viewed = self.row_w() >= ux(VIEWED_SAID_FROM);
        let renamed_from = f.old_path.as_deref().filter(|o| *o != path && f.new_path.is_some());
        // The path is selectable text; the rest of the header folds the file.
        let row = doc.file_rows[file];
        let sel = self.selected_in_row(row as usize, crate::selection::SelSide::Unified).map(|(r, _)| r);
        let text = path_text(path, dir.len(), f.status, sel);
        let painted = std::rc::Rc::new(std::cell::Cell::new(false));
        self.header_text.borrow_mut().push(crate::selection::HeaderText { row, sticky, layout: text.layout().clone(), painted: painted.clone() });
        let _ = name;
        // The card's top; all of a folded file's card, or of one pushed out of view.
        let alone = pinned.is_some_and(|push| push < 0.) || self.ends_at_header(file);
        let head = div()
            .id(eid(if sticky { "sticky-header" } else { "header" }, file))
            .relative()
            .size_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(6.))
            .pr(px(12.))
            .border_1()
            .border_color(ca(HAIRLINE))
            .rounded_t(radius(CARD_RADIUS))
            .when(alone, |d| d.rounded_b(radius(CARD_RADIUS)))
            .text_size(tx(TEXT))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.bg(ca(HOVER)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                // At the top the pinned header lies over the file's own: one fold per click.
                cx.stop_propagation();
                if let ClickEvent::Mouse(m) = ev {
                    let d = m.up.position - m.down.position;
                    let dragged = f32::from(d.x).abs() + f32::from(d.y).abs() > 4.;
                    if dragged || this.on_header_text(m.down.position) {
                        return;
                    }
                }
                this.toggle_fold(file, cx);
            }))
            .child(
                div()
                    .size(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(c(FG_MUTED))
                    .child(Icon::new(if folded { IconName::ChevronRight } else { IconName::ChevronDown }).size(px(14.))),
            )
            .child(crate::file_mark::edge_bar(f.status, 9., 3.))
            .child(crate::file_mark::letter(f.status).text_color(c(status_on_head(f.status))).w(px(14.)).text_size(tx(SMALL)))
            .child(crate::file_mark::glyph(path))
            .child(
                div()
                    .debug_selector(move || format!("header-path-{file}"))
                    .relative()
                    .min_w_0()
                    .overflow_hidden()
                    // Too long for the header, it loses its start: the file's name stays.
                    .flex()
                    .justify_end()
                    .cursor_text()
                    .child(div().flex_none().child(text))
                    .child(gpui::canvas(|_, _, _| (), move |_, _, _, _| painted.set(true)).absolute().size_0()),
            )
            .when_some(renamed_from, |d, from| {
                let mut from = div().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).child(format!("← {from}"));
                from.style().flex_shrink = Some(100.);
                d.child(from)
            })
            .when(generated, |d| d.child(tag("generated", FG, NUMBER_BG)))
            .when(view == View::Changed, |d| match self.has_since_viewed(file) {
                true => d.child(self.since_viewed_button(file, sticky, says_viewed, cx)),
                false => d.child(tag("changed since viewed", FG, OUTDATED_BG)),
            })
            .child(div().flex_1())
            // Folded, its comments with answers not seen yet, as the file's row of the tree counts them.
            .when(folded && self.row_w() >= ux(NEW_COUNTED_FROM), |d| {
                let (new, answers) = self.new_in_file(file);
                d.when(new > 0, |d| {
                    d.child(
                        crate::comments_panel::comment_count(format!("header-comments-{file}"), 0, new, 0)
                            .id(eid(if sticky { "new-sticky" } else { "new" }, file))
                            .tip_keys(crate::unseen::says_new(answers), Some("U")),
                    )
                })
            })
            .child({
                let counted = |(add, del): (u32, u32)| counts_in(add as u64, del as u64, [ADD_ON_HEAD, DEL_ON_HEAD], dv_core::doc::fmt_thousands);
                // As wide with the button on as off, that it stays where it is.
                let other = self.since_viewed_counts(file).map(|new| if f.since_viewed.is_some() { f.counts() } else { new });
                div().flex().flex_none().flex_col().items_end().child(counted((f.additions, f.deletions))).children(other.map(|n| div().h_0().overflow_hidden().child(counted(n))))
            })
            .children(self.picture_ways(if sticky { "ways-sticky" } else { "ways" }, file, cx))
            .children(self.preview_switch(if sticky { "preview-sticky" } else { "preview" }, file, cx))
            .when(self.opens_whole(file), |d| {
                d.child(header_icon(if sticky { "open-sticky" } else { "open" }, file, "file-text").tip("Open whole file").on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_file(file, None, cx)
                    },
                )))
            })
            .when(self.editor_path(file).is_some(), |d| {
                d.child(
                    header_icon(if sticky { "editor-sticky" } else { "editor" }, file, "square-arrow-out-up-right")
                        .tip_keys("Open in editor", Some("⌘E"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_in_editor(file, None, cx)
                        })),
                )
            })
            // In the same place ticked or not; lit while pointed at, as the buttons beside it.
            .when(marks, |d| {
                let ticked = view == View::Yes;
                d.child(
                    div()
                        .id(eid(if sticky { "viewed-sticky" } else { "viewed" }, file))
                        .debug_selector(move || format!("viewed-{file}"))
                        .group("viewed")
                        .flex_none()
                        .h(px(crate::ui::CONTROL_H))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .rounded_control()
                        .border_1()
                        .border_color(ca(CLEAR))
                        .cursor_pointer()
                        .hover(crate::ui::pointed)
                        .child(crate::ui::check_box(ticked).when(!ticked, |b| b.group_hover("viewed", |s| s.border_color(c(FG_DIM)))))
                        .when(says_viewed, |d| {
                            d.child(div().text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).group_hover("viewed", |s| s.text_color(c(FG))).child("Viewed"))
                        })
                        .tip_keys(if ticked { "Mark not viewed" } else { "Mark viewed" }, (!ticked).then_some("V"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.toggle_viewed(file, cx)
                        })),
                )
            });
        glass::head(head, alone)
    }
}

/// What tells a file that only what is new is shown of from the others.
fn new_frame() -> gpui::Div {
    div().absolute().border_color(c(NEW_EDGE))
}

/// An icon button at the end of a file's header.
fn header_icon(id: &'static str, file: usize, icon: &str) -> gpui::Stateful<gpui::Div> {
    icon_button(eid(id, file), app_icon(icon))
        .debug_selector(move || format!("{id}-{file}"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A header's path: the folder softer, the name in its status color (struck through when deleted),
/// the selected part highlighted.
fn path_text(path: &str, dir_len: usize, status: dv_core::model::FileStatus, sel: Option<std::ops::Range<usize>>) -> StyledText {
    let ui = font(ui_font());
    let bold = gpui::Font { weight: FontWeight::SEMIBOLD, ..ui.clone() };
    let deleted = status == dv_core::model::FileStatus::Deleted;
    let name_color = c(status_on_head(status));
    let mut cuts = vec![0, dir_len, path.len()];
    if let Some(r) = &sel {
        cuts.extend([r.start, r.end]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let runs = cuts
        .windows(2)
        .filter(|w| w[0] < w[1])
        .map(|w| {
            let name = w[0] >= dir_len;
            TextRun {
                len: w[1] - w[0],
                font: if name { bold.clone() } else { ui.clone() },
                color: if name { name_color } else { c(FG_MUTED) },
                background_color: sel.as_ref().filter(|r| r.start <= w[0] && w[1] <= r.end).map(|_| ca(SELECT_BG)),
                underline: None,
                strikethrough: (name && deleted).then(|| gpui::StrikethroughStyle { thickness: px(1.), color: Some(name_color) }),
            }
        })
        .collect();
    StyledText::new(SharedString::from(path.to_owned())).with_runs(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Laid out again at the same width, at another, and with more lines: as if for the first time.
    #[test]
    fn a_layout_that_knows_its_lines_is_as_one_that_doesnt() {
        let line = |i: usize| format!("+\tlet value_{i} = compute(first_{i}, second, third, fourth); // {}\n", "é漢 ".repeat(i % 7));
        let added: String = (0..40).map(line).collect();
        let patch = format!("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1,40 @@\n-old\n{added}");
        let mut doc = DiffDocument::new(dv_core::parse::parse(patch.as_bytes()).unwrap());
        let tops = |doc: &DiffDocument, widths: &mut Widths, split, full| {
            widths.measure(doc);
            let l = layout(doc, None, &[], &[], Some(Wrap { split, full, widths }), false, |_, _| 0.);
            (0..=l.len()).map(|r| l.top(r)).collect::<Vec<_>>()
        };
        let mut known = Widths::default();
        for (is_split, split, full) in [(false, 20, 50), (false, 20, 50), (true, 20, 50), (true, 31, 70), (false, 31, 70), (false, 20, 50)] {
            doc.set_layout(if is_split { dv_core::doc::Layout::Split } else { dv_core::doc::Layout::Unified });
            assert_eq!(tops(&doc, &mut known, split, full), tops(&doc, &mut Widths::default(), split, full), "{is_split} {split} {full}");
        }
    }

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
    fn characters_that_hide_or_reorder_code_are_shown() {
        // Right-to-left override, zero-width space, escape.
        let (s, map) = expand_tabs("a\u{202e}b\u{200b}c\x1b");
        assert_eq!(s, "a\u{fffd}b\u{fffd}c\u{241b}");
        let map = map.unwrap();
        assert_eq!((map[0], map[1], map[4], map[8], map[9]), (0, 1, 4, 8, 9));
        assert_eq!(*map.last().unwrap() as usize, s.len());
        // A carriage return, emoji joiners and right-to-left text itself are left alone.
        for plain in ["a\r", "\u{1f468}\u{200d}\u{1f469}", "\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "a → b…"] {
            assert!(expand_tabs(plain).1.is_none(), "{plain:?}");
        }
    }

    #[test]
    fn heights_follow_row_kinds() {
        let m = metrics();
        assert_eq!(row_height(RowKind::FileHeader), m.file_h + CARD_GAP);
        assert_eq!(row_height(RowKind::Line), m.line_h);
        assert_eq!(row_height(RowKind::HunkHeader), m.hunk_h);
    }
}

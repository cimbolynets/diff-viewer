//! Selecting and copying the diff's text. A drag selects text on one side (a split row's old
//! or new line, or a unified row's line) and across file paths; double-click selects a word,
//! triple-click a line; ⌘C copies, ⌘A selects the file.

use crate::markdown::document::APART;
use crate::review::Review;
use crate::theme::*;
use dv_core::doc::{Layout as DocLayout, NO_ROW};
use dv_core::model::LineKind;
use dv_core::search::SearchResult;
use dv_core::{DiffDocument, Match, RowKind};
use gpui::{Context, MouseDownEvent, Pixels, Point, TextLayout};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// Which text of a line row a selection covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelSide {
    Unified,
    Old,
    New,
}

impl From<dv_core::comments::Side> for SelSide {
    fn from(side: dv_core::comments::Side) -> SelSide {
        match side {
            dv_core::comments::Side::Old => SelSide::Old,
            dv_core::comments::Side::New => SelSide::New,
        }
    }
}

impl From<LineKind> for SelSide {
    /// The side by side view's side that a line is on: an unchanged one is where it is by now.
    fn from(kind: LineKind) -> SelSide {
        if kind == LineKind::Removed { SelSide::Old } else { SelSide::New }
    }
}

/// One end of a selection: a row, and a byte offset into its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPos {
    pub row: u32,
    pub offset: u32,
}

/// What a row shows, so an end can be found again when the rows change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKey {
    Line(u32),
    Header(u32),
    /// A part of a file shown as it reads, by its index on a side (`base`: the old one).
    Passage {
        file: u32,
        base: bool,
        block: u32,
    },
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSelection {
    pub anchor: TextPos,
    pub head: TextPos,
    pub side: SelSide,
    /// Whole lines: begun on their numbers.
    whole: bool,
    keys: [RowKey; 2],
}

impl TextSelection {
    pub(crate) fn new(doc: &DiffDocument, anchor: TextPos, head: TextPos, side: SelSide) -> TextSelection {
        TextSelection { anchor, head, side, whole: false, keys: [row_key(doc, anchor.row, side), row_key(doc, head.row, side)] }
    }

    fn with_head(self, doc: &DiffDocument, head: TextPos) -> TextSelection {
        let down = self.anchor <= head;
        let ends = (on_text(doc, self.anchor, self.side, down), on_text(doc, head, self.side, !down));
        // With no text between them, they stay where they are.
        let (anchor, head) = if (ends.0 <= ends.1) == down { ends } else { (self.anchor, head) };
        TextSelection { whole: self.whole, ..TextSelection::new(doc, anchor, head, self.side) }
    }

    /// It in a later read of the diff, where `line`, `file` and `passage` say what its ends are on now.
    pub(crate) fn carried(
        self,
        line: impl Fn(u32) -> Option<u32>,
        file: impl Fn(usize) -> Option<usize>,
        passage: impl Fn(usize, bool, u32) -> Option<(usize, u32)>,
    ) -> Option<TextSelection> {
        let now = |key: RowKey| match key {
            RowKey::Line(l) => line(l).map(RowKey::Line),
            RowKey::Header(f) => file(f as usize).map(|f| RowKey::Header(f as u32)),
            RowKey::Passage { file, base, block } => passage(file as usize, base, block).map(|(f, block)| RowKey::Passage { file: f as u32, base, block }),
            RowKey::Other => None,
        };
        Some(TextSelection { keys: [now(self.keys[0])?, now(self.keys[1])?], ..self })
    }

    /// The ends in document order; the end of whole lines is past the text of the last.
    pub fn ordered(&self) -> (TextPos, TextPos) {
        let down = self.anchor <= self.head;
        let (mut s, mut e) = if down { (self.anchor, self.head) } else { (self.head, self.anchor) };
        if self.whole {
            // Dragged on to a file's header, up to it: that is no line.
            if matches!(self.keys[1], RowKey::Header(_)) && self.anchor.row != self.head.row {
                if down { e.row -= 1 } else { s.row += 1 }
            }
            (s.offset, e.offset) = (0, u32::MAX);
        }
        (s, e)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The selected bytes of `row`'s text, and whether the selection goes on past its end.
    pub fn in_row(&self, row: usize, len: usize) -> Option<(Range<usize>, bool)> {
        let (s, e) = self.ordered();
        let row = row as u32;
        if self.is_empty() || row < s.row || row > e.row {
            return None;
        }
        let from = if row == s.row { (s.offset as usize).min(len) } else { 0 };
        let to = if row == e.row { (e.offset as usize).min(len) } else { len };
        Some((from..to.max(from), row < e.row))
    }
}

/// `at`, or the text next to it if it is on what stands for a part left out of a file shown as it
/// reads: the start of what is after that with `down`, else the end of what is before it.
fn on_text(doc: &DiffDocument, at: TextPos, side: SelSide, down: bool) -> TextPos {
    let row = at.row as usize;
    if doc.read_row(row).is_none_or(|p| p.says.iter().any(Option::is_some)) {
        return at;
    }
    let text = |r: usize| Some((r, row_text(doc, r, side).filter(|_| doc.rows[r].kind == RowKind::Read)?.len()));
    let same = |r: &usize| doc.rows[*r].file == doc.rows[row].file;
    let next = if down { (row..doc.rows.len()).take_while(same).find_map(text) } else { (0..row).rev().take_while(same).find_map(text) };
    next.map_or(at, |(r, len)| TextPos { row: r as u32, offset: if down { 0 } else { len as u32 } })
}

/// By the line on the selection's side, if there is one.
fn row_key(doc: &DiffDocument, row: u32, side: SelSide) -> RowKey {
    match doc.rows.get(row as usize) {
        Some(r) if r.kind == RowKind::FileHeader => RowKey::Header(r.file),
        Some(r) if r.kind == RowKind::Read => match doc.read_row(row as usize) {
            Some(p) if let Some(block) = p.block(false).filter(|_| side != SelSide::Old || p.block(true).is_none()) => RowKey::Passage { file: r.file, base: false, block },
            Some(p) if let Some(block) = p.block(true) => RowKey::Passage { file: r.file, base: true, block },
            _ => RowKey::Other,
        },
        Some(r) => side_line(doc, row as usize, side).or(r.line()).map_or(RowKey::Other, RowKey::Line),
        None => RowKey::Other,
    }
}

/// The line a side of a line row shows (a one-column row shows its line on both).
pub(crate) fn side_line(doc: &DiffDocument, row: usize, side: SelSide) -> Option<u32> {
    let r = doc.rows.get(row)?;
    let l = match side {
        SelSide::New if doc.split_file(r.file as usize) => r.right,
        _ => r.index,
    };
    (r.kind == RowKind::Line && l != NO_ROW).then_some(l)
}

/// The text a selection covers in `row` as shown (lines cut to the display limit); `None`
/// for rows without text on that side.
pub fn row_text(doc: &DiffDocument, row: usize, side: SelSide) -> Option<&str> {
    match doc.rows.get(row)?.kind {
        RowKind::FileHeader => Some(doc.diff.files[doc.rows[row].file as usize].path()),
        // Git's "No newline at end of file" note isn't the file's text.
        RowKind::Line => side_line(doc, row, side)
            .filter(|&l| doc.diff.lines[l as usize].kind != dv_core::model::LineKind::NoNewline)
            .map(|l| doc.display_text(l as usize)),
        RowKind::Read => doc.said(row, side == SelSide::New).map(|s| &*s.text),
        _ => None,
    }
}

/// Copy just the selected text, turning displayed spaces back into tabs. A
/// removed row can contain a tab, so process the outer range first.
fn said(s: &dv_core::Said, at: &Range<usize>, omit: bool) -> String {
    let mut parts: Vec<_> = s.gone.iter().filter(|_| omit).map(|r| (r, true)).chain(s.tabs.iter().map(|r| (r, false))).collect();
    parts.sort_unstable_by_key(|(r, gone)| (r.start, !gone));
    let (mut out, mut from) = (String::new(), at.start);
    for (r, gone) in parts {
        let (start, end) = (r.start as usize, r.end as usize);
        if end <= from || start >= at.end {
            continue;
        }
        out.push_str(&s.text[from..start.max(from)]);
        if !gone {
            out.push('\t');
        }
        from = end;
        if gone && s.text[end..].starts_with(APART) {
            from += APART.len_utf8();
        }
    }
    out.push_str(s.text.get(from..at.end).unwrap_or_default());
    out
}

/// Apply the deletion-only fallback to the entire selection. Doing it once
/// per block would put a deleted last table row back before a new paragraph.
pub fn selected_text(doc: &DiffDocument, sel: &TextSelection) -> String {
    let (s, e) = sel.ordered();
    let rows = s.row as usize..=(e.row as usize).min(doc.rows.len().saturating_sub(1));
    let copy = |current: bool| {
        let mut out = String::new();
        let mut first = true;
        let mut removed = false;
        for row in rows.clone() {
            // In a column of its own, what was removed is what that says.
            let omit = current && !doc.split_file(doc.rows[row].file as usize);
            if omit && doc.read_row(row).is_some_and(|p| p.new.0 == 0 && p.removed) {
                removed = true;
                continue;
            }
            let Some(shown) = row_text(doc, row, sel.side) else { continue };
            let Some((r, goes_on)) = sel.in_row(row, shown.len()) else { continue };
            let text = if let Some(part) = doc.said(row, sel.side == SelSide::New) {
                let text = said(part, &r, omit);
                if omit && !part.gone.is_empty() && !r.is_empty() && text.trim().is_empty() {
                    removed = true;
                    continue;
                }
                std::borrow::Cow::Owned(text)
            } else {
                // Lines copied whole include anything past the display limit.
                let full = side_line(doc, row, sel.side).map_or(shown, |l| doc.diff.line_text(&doc.diff.lines[l as usize]));
                let end = if r.end == shown.len() && (r.start == 0 || goes_on) { full.len() } else { r.end };
                std::borrow::Cow::Borrowed(&full[r.start..end])
            };
            if !first {
                out.push('\n');
            }
            first = false;
            out.push_str(&text);
        }
        (out, removed)
    };
    let (current, removed) = copy(true);
    if removed && current.trim().is_empty() { copy(false).0 } else { current }
}

/// Selected text that is part of one row, for searching for it.
pub struct Selected {
    pub text: String,
    pub row: usize,
    /// The line it is in, unless it is in a file's path.
    at: Option<Match>,
}

impl Selected {
    /// Which of the matches of `result` it is.
    pub fn among(&self, result: &SearchResult) -> Option<usize> {
        let at = self.at?;
        result.matches.iter().position(|m| m.line == at.line && m.start < at.end && at.start < m.end)
    }
}

/// The char boundary of `text` nearest to column `col` (tabs take
/// [`TAB_WIDTH`](crate::diff_pane::TAB_WIDTH) columns).
pub fn offset_at_col(text: &str, col: f32) -> usize {
    let mut at = 0.;
    for (i, ch) in text.char_indices() {
        let w = crate::wrap::char_cols(ch) as f32;
        if col < at + w / 2. {
            return i;
        }
        at += w;
    }
    text.len()
}

/// The offset in `text` of offset `at` in what [`expand_tabs`](crate::diff_pane::expand_tabs)
/// made of it (with its `map`).
fn unexpanded(text: &str, map: Option<&[u32]>, at: usize) -> usize {
    let Some(map) = map else { return at.min(text.len()) };
    let i = text.floor_char_boundary(map.partition_point(|&m| m as usize <= at).saturating_sub(1));
    // In a tab: the nearer end of it.
    let past_half = text[i..].starts_with('\t') && (at - map[i] as usize) * 2 > crate::diff_pane::TAB_WIDTH;
    i + usize::from(past_half)
}

/// The word at `offset`: a run of letters, digits and `_`, else the one character there.
pub fn word_at(text: &str, offset: usize) -> Range<usize> {
    // With the accents that are characters of their own.
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || crate::wrap::char_cols(c) == 0;
    let offset = offset.min(text.len());
    let after = text[offset..].chars().next();
    let before = text[..offset].chars().next_back();
    // At a word's end (or a line's), take the word before.
    let at = match (after, before) {
        (Some(c), _) if is_word(c) => offset,
        (_, Some(c)) if is_word(c) => offset - c.len_utf8(),
        (Some(c), _) => return offset..offset + c.len_utf8(),
        (None, Some(c)) => return offset - c.len_utf8()..offset,
        (None, None) => return offset..offset,
    };
    let start = text[..at].char_indices().rev().take_while(|&(_, c)| is_word(c)).last().map_or(at, |(i, _)| i);
    let end = text[at..].char_indices().find(|&(_, c)| !is_word(c)).map_or(text.len(), |(i, _)| at + i);
    start..end
}

/// Autoscroll speed per pixel the pointer is past the edge, in pixels a second (20 px out:
/// 600 px/s; at most 3,000).
const AUTOSCROLL_RATE: f32 = 30.;

/// A file path in a header, laid out this frame, for finding a character under the pointer.
pub struct HeaderText {
    pub row: u32,
    pub sticky: bool,
    pub layout: TextLayout,
    /// Set once it is painted: the layout can't be asked before that.
    pub painted: Rc<Cell<bool>>,
}

impl HeaderText {
    /// The offset nearest to `p`, once painted.
    fn offset_at(&self, p: Point<Pixels>) -> Option<usize> {
        self.painted.get().then(|| self.layout.index_for_position(p).unwrap_or_else(|i| i))
    }

    fn contains(&self, p: Point<Pixels>) -> bool {
        self.painted.get() && self.layout.bounds().contains(&p)
    }
}

impl Review {
    /// The side of a line row under window x `x`.
    pub fn side_at(&self, x: f32) -> SelSide {
        let split = self.shown.doc.as_ref().is_some_and(|d| d.layout() == DocLayout::Split);
        let b = self.diff_scroll.bounds();
        let local = x - f32::from(b.origin.x);
        match split {
            false => SelSide::Unified,
            true if local < self.row_x0() + (self.row_w() - 1.) / 2. => SelSide::Old,
            true => SelSide::New,
        }
    }

    /// Where the code of a line row's `side` starts, from the scroll area's left edge.
    pub fn code_x0(&self, side: SelSide) -> f32 {
        let m = metrics();
        match side {
            SelSide::Unified => self.row_x0() + self.numbers_w() + m.sign_w,
            SelSide::Old => self.row_x0() + m.gutter_w + m.sign_w,
            SelSide::New => self.row_x0() + (self.row_w() - 1.) / 2. + 1. + m.gutter_w + m.sign_w,
        }
    }

    /// [`Review::code_x0`] in `file`: one with nothing to show side by side has one column.
    pub fn code_left(&self, file: usize, side: SelSide) -> f32 {
        self.code_x0(if self.split_file(file) { side } else { SelSide::Unified })
    }

    /// Whether window point `p` is on a header's path (where a click selects, not folds).
    pub fn on_header_text(&self, p: Point<Pixels>) -> bool {
        self.header_text.borrow().iter().any(|h| h.contains(p))
    }

    /// The text position under window point `p` on `side`, clamped to the rows (a point
    /// above or below the diff takes the first or last row in view).
    pub fn pos_at(&self, p: Point<Pixels>, side: SelSide, sticky: bool) -> Option<TextPos> {
        let doc = self.shown.doc.as_ref()?;
        if doc.rows.is_empty() {
            return None;
        }
        let b = self.diff_scroll.bounds();
        let (lx, ly) = (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y));
        if sticky {
            let (file, push) = self.sticky_header();
            if ly < push + self.head_h() {
                let row = doc.file_rows[file];
                let texts = self.header_text.borrow();
                let offset = texts.iter().find(|h| h.sticky && h.row == row).and_then(|h| h.offset_at(p)).unwrap_or(0);
                return Some(TextPos { row, offset: offset as u32 });
            }
        }
        let y = (ly.clamp(0., self.viewport_height() - 1.) + self.scroll_y()).clamp(0., self.shown.layout.total() - 0.5);
        let mut row = self.shown.layout.row_at(y);
        if self.one_file {
            let span = crate::diff_pane::file_span(doc, self.shown.view_file);
            row = row.clamp(span.start, span.end - 1);
        }
        row = self.row_on_side(row, side, y)?;
        let r = doc.rows[row];
        let offset = match r.kind {
            RowKind::FileHeader => {
                let texts = self.header_text.borrow();
                match texts.iter().find(|h| !h.sticky && h.row == row as u32).and_then(|h| h.offset_at(p)) {
                    Some(o) => o,
                    None if lx > self.area_w / 2. => doc.diff.files[r.file as usize].path().len(),
                    None => 0,
                }
            }
            RowKind::Line => match row_text(doc, row, side) {
                Some(text) => {
                    let m = metrics();
                    let file = r.file as usize;
                    let x0 = self.code_left(file, side);
                    let mut x = (lx - x0).max(0.) + self.file_x(file);
                    let (shown, map) = crate::diff_pane::expand_tabs(text);
                    // Of a wrapped line, the row of it under the pointer.
                    let mut part = 0..shown.len();
                    if let Some(cols) = self.file_wrap_cols(file) {
                        let cuts = side_line(doc, row, side).map_or_else(Vec::new, |l| crate::diff_pane::line_breaks(doc, l as usize, cols));
                        let k = (((y - self.shown.layout.top(row)) / m.line_h).floor().max(0.) as usize).min(cuts.len());
                        part = if k == 0 { 0 } else { cuts[k - 1] }..cuts.get(k).copied().unwrap_or(shown.len());
                        if k > 0 {
                            x = (x - crate::wrap::hang(&shown, cols) as f32 * m.char_w).max(0.);
                        }
                    }
                    let piece = &shown[part.clone()];
                    match &self.text_system {
                        // Where characters of other widths are, only the text system knows.
                        Some(ts) if !piece.is_ascii() => {
                            let run = gpui::TextRun { len: piece.len(), font: crate::theme::code_font(), ..Default::default() };
                            let line = ts.shape_line(piece.to_owned().into(), gpui::px(m.code), &[run], None);
                            unexpanded(text, map.as_deref(), part.start + line.closest_index_for_x(gpui::px(x)))
                        }
                        _ => {
                            let col = |at: usize| crate::wrap::columns(&shown[..at]) as f32;
                            offset_at_col(text, (col(part.start) + x / m.char_w).min(col(part.end)))
                        }
                    }
                }
                None => 0,
            },
            RowKind::Read => {
                // From where its text begins, beside the numbers.
                let x = lx - self.code_left(r.file as usize, side);
                self.read_offset_at(row, side, x, y - self.shown.layout.top(row))
            }
            _ => 0,
        };
        Some(TextPos { row: row as u32, offset: offset as u32 })
    }

    /// A press in the diff: starts a selection (shift extends it; a double click selects a
    /// word, a triple click a line).
    pub fn select_press(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        self.clear_card_selection();
        let keep_side = ev.modifiers.shift && self.shown.text_sel.is_some();
        let side = match self.shown.text_sel {
            Some(s) if keep_side => s.side,
            _ => self.side_at(f32::from(ev.position.x)),
        };
        let Some(pos) = self.pos_at(ev.position, side, true) else { return };
        let Some(doc) = &self.shown.doc else { return };
        // A header folds where it isn't its path: a press there only clears the selection.
        if !keep_side && doc.rows[pos.row as usize].kind == RowKind::FileHeader && !self.on_header_text(ev.position) {
            if self.clear_selection() {
                cx.notify();
            }
            return;
        }
        let text = row_text(doc, pos.row as usize, side).unwrap_or("");
        let sel = match ev.click_count {
            2 => {
                let w = word_at(text, pos.offset as usize);
                let at = |o: usize| TextPos { row: pos.row, offset: o as u32 };
                TextSelection::new(doc, at(w.start), at(w.end), side)
            }
            n if n >= 3 => {
                TextSelection::new(doc, TextPos { row: pos.row, offset: 0 }, TextPos { row: pos.row, offset: text.len() as u32 }, side)
            }
            _ => match self.shown.text_sel {
                Some(s) if keep_side => s.with_head(doc, pos),
                _ => {
                    let at = f32::from(ev.position.x - self.diff_scroll.bounds().origin.x);
                    let on_number = matches!(doc.rows[pos.row as usize].kind, RowKind::Line | RowKind::Read) && at < self.code_left(doc.rows[pos.row as usize].file as usize, side);
                    TextSelection { whole: on_number, ..TextSelection::new(doc, pos, pos, side) }
                }
            },
        };
        self.shown.text_sel = Some(sel);
        // The keys are about what is selected now.
        self.comments.held = None;
        self.shown.selecting = ev.click_count <= 1;
        self.sel_pointer = ev.position;
        cx.notify();
    }

    /// The pointer moved with the button down: the selection's head follows it.
    pub fn select_drag(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.shown.selecting {
            return;
        }
        self.sel_pointer = p;
        self.update_head();
        cx.notify();
    }

    fn update_head(&mut self) {
        let Some(sel) = self.shown.text_sel else { return };
        // Selecting in the pinned header's path stays there; otherwise a drag up past the top
        // selects the rows under it.
        let in_header = self.shown.doc.as_ref().is_some_and(|d| {
            !d.rows.is_empty() && sel.anchor.row == d.file_rows[self.sticky_header().0]
        });
        let Some(pos) = self.pos_at(self.sel_pointer, sel.side, in_header) else { return };
        if let Some(doc) = &self.shown.doc {
            self.shown.text_sel = Some(sel.with_head(doc, pos));
        }
    }

    pub fn select_release(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.shown.selecting) {
            if self.shown.text_sel.is_some_and(|s| s.is_empty()) {
                self.shown.text_sel = None;
            }
            cx.notify();
        }
    }

    /// While dragging above or below the diff, scrolls toward the pointer, faster the
    /// farther out it is (called each frame; the speed doesn't depend on the frame rate).
    pub fn drag_autoscroll(&mut self) -> bool {
        thread_local! {
            static LAST: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
        }
        let b = self.diff_scroll.bounds();
        let ly = f32::from(self.sel_pointer.y - b.origin.y);
        let h = self.viewport_height();
        let d = match ly {
            _ if !self.shown.selecting => 0.,
            ly if ly < 0. => ly,
            ly if ly > h => ly - h,
            _ => 0.,
        };
        let now = std::time::Instant::now();
        let last = LAST.replace((d != 0.).then_some(now));
        if d == 0. {
            return false;
        }
        // From the first frame out to 1/60 s; at most a frame's worth after a stall.
        let dt = last.map_or(1. / 60., |t| now.duration_since(t).as_secs_f32().min(0.05));
        let y = self.scroll_y();
        self.set_scroll_y(y + d.clamp(-100., 100.) * AUTOSCROLL_RATE * dt);
        self.update_head();
        true
    }

    pub fn clear_selection(&mut self) -> bool {
        self.shown.selecting = false;
        self.shown.text_sel.take().is_some()
    }

    /// The selected text, if any.
    pub fn selection_text(&self) -> Option<String> {
        let sel = self.shown.text_sel.filter(|s| !s.is_empty())?;
        Some(selected_text(self.shown.doc.as_ref()?, &sel))
    }

    /// The selection, if it is more than spaces and within one row.
    pub fn selected_in_line(&self) -> Option<Selected> {
        let (doc, sel) = (self.shown.doc.as_ref()?, self.shown.text_sel?);
        let ((s, e), row) = (sel.ordered(), sel.head.row as usize);
        let (start, end) = (s.offset, e.offset);
        let text = row_text(doc, row, sel.side).filter(|_| s.row == e.row)?;
        let end = end.min(text.len() as u32);
        let text = text.get(start as usize..end as usize)?;
        let at = side_line(doc, row, sel.side).map(|line| Match { line, start, end });
        (!text.trim().is_empty()).then(|| Selected { text: text.to_owned(), row, at })
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        if let Some(text) = self.card_selection_text().or_else(|| self.selection_text()) {
            crate::menus::copy(text, cx);
        }
    }

    /// Selects the current file's text (⌘A).
    pub fn select_file(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.current_file() {
            self.select_file_at(file, cx);
        }
    }

    /// Selects `file`'s text: its new side in split view (the old side of a deleted file).
    pub fn select_file_at(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(doc) = &self.shown.doc else { return };
        let span = crate::diff_pane::file_span(doc, file);
        let side = match doc.layout() {
            DocLayout::Unified => SelSide::Unified,
            _ if doc.diff.files[file].status == dv_core::model::FileStatus::Deleted => SelSide::Old,
            _ => SelSide::New,
        };
        let has_text = |r: usize| doc.rows[r].kind == RowKind::Line || doc.said(r, side == SelSide::New).is_some();
        // Up to the last part of a file shown as it reads: what is left out under it says nothing.
        let last = if doc.rows[span.end - 1].kind == RowKind::Read { span.clone().rfind(|&r| has_text(r)).unwrap_or(span.end - 1) } else { span.end - 1 };
        let len = row_text(doc, last, side).map_or(0, str::len);
        // From the first line: the path isn't part of the file's text.
        let Some(first) = span.clone().find(|&r| has_text(r)) else {
            self.clear_selection();
            return cx.notify();
        };
        self.shown.text_sel = Some(TextSelection::new(
            doc,
            TextPos { row: first as u32, offset: 0 },
            TextPos { row: last as u32, offset: len as u32 },
            side,
        ));
        self.comments.held = None;
        cx.notify();
    }

    /// The rows changed (folding, more lines shown, another layout): find the selection's
    /// ends again, or drop it.
    pub fn remap_selection(&mut self) {
        let (Some(sel), Some(doc)) = (self.shown.text_sel, self.shown.doc.as_ref()) else { return };
        let unified = doc.layout() == DocLayout::Unified;
        let find = |key: RowKey| match key {
            RowKey::Line(l) => doc.line_row(l),
            RowKey::Header(f) => doc.file_rows.get(f as usize).copied().filter(|&r| r != dv_core::doc::NO_ROW),
            RowKey::Passage { file, base, block } => doc.block_row(file as usize, base, block).map(|r| r as u32),
            RowKey::Other => None,
        };
        let same_kind = (sel.side == SelSide::Unified) == unified;
        // One file at a time, what was selected in another one can't be seen.
        let seen = |r: u32| !self.one_file || doc.rows[r as usize].file as usize == self.shown.view_file;
        match (find(sel.keys[0]), find(sel.keys[1])) {
            (Some(a), Some(h)) if same_kind && seen(a) && seen(h) => {
                self.shown.text_sel = Some(TextSelection {
                    anchor: TextPos { row: a, ..sel.anchor },
                    head: TextPos { row: h, ..sel.head },
                    ..sel
                });
            }
            _ => self.shown.text_sel = None,
        }
    }

    /// The selected part of `row` on `side` (byte range of its shown text), and whether the
    /// selection continues past its end.
    pub fn selected_in_row(&self, row: usize, side: SelSide) -> Option<(Range<usize>, bool)> {
        let sel = self.shown.text_sel.as_ref()?;
        let doc = self.shown.doc.as_ref()?;
        let r = doc.rows.get(row)?;
        // Headers and one-column rows belong to both sides.
        let both = r.kind == RowKind::FileHeader || !doc.split_file(r.file as usize);
        if !both && sel.side != side {
            return None;
        }
        sel.in_row(row, row_text(doc, row, sel.side)?.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@
 fn main() {
-    old();
+    new_call();
 }
diff --git a/b.txt b/b.txt
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-one
+two
";

    fn doc(layout: DocLayout) -> DiffDocument {
        let mut d = DiffDocument::new(dv_core::parse::parse(SRC.as_bytes()).unwrap());
        d.set_layout(layout);
        d
    }

    fn row_of(d: &DiffDocument, kind: RowKind, file: u32, nth: usize) -> u32 {
        d.rows.iter().enumerate().filter(|(_, r)| r.kind == kind && r.file == file).nth(nth).unwrap().0 as u32
    }

    #[test]
    fn columns_map_to_the_nearest_character() {
        assert_eq!(offset_at_col("abc", 0.), 0);
        assert_eq!(offset_at_col("abc", 0.6), 1);
        assert_eq!(offset_at_col("abc", 1.4), 1);
        assert_eq!(offset_at_col("abc", 9.), 3);
        // A tab takes four columns: its far half is after it.
        assert_eq!(offset_at_col("\tx", 1.9), 0);
        assert_eq!(offset_at_col("\tx", 2.1), 1);
        assert_eq!(offset_at_col("\tx", 4.4), 1);
        assert_eq!(offset_at_col("éa", 1.), 2, "byte offsets of characters");
    }

    #[test]
    fn words_are_runs_of_identifier_characters() {
        let t = "let new_call = f(x);";
        assert_eq!(&t[word_at(t, 5)], "new_call");
        assert_eq!(&t[word_at(t, 4)], "new_call", "at its start");
        assert_eq!(&t[word_at(t, 12)], "new_call", "at its end");
        assert_eq!(&t[word_at(t, 13)], "=", "on punctuation: the character");
        assert_eq!(&t[word_at(t, 14)], " ", "between punctuation and space: the character");
        assert_eq!(&t[word_at(t, 16)], "f", "after a word: the word");
        assert_eq!(&t[word_at(t, t.len())], ";", "past the end: the last character");
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn copying_takes_the_selected_side_and_skips_hunk_headers() {
        let d = doc(DocLayout::Unified);
        let main = row_of(&d, RowKind::Line, 0, 0);
        let close = row_of(&d, RowKind::Line, 0, 3);
        // From "main" to the end of the file's last line: removed and added lines both.
        let sel = TextSelection::new(&d, TextPos { row: main, offset: 3 }, TextPos { row: close, offset: 1 }, SelSide::Unified);
        assert_eq!(selected_text(&d, &sel), "main() {\n    old();\n    new_call();\n}");
        // Backwards gives the same text.
        let back = TextSelection::new(&d, sel.head, sel.anchor, SelSide::Unified);
        assert_eq!(selected_text(&d, &back), selected_text(&d, &sel));
        // Across files: the next file's path is a line of its own; its hunk header is not.
        let two = row_of(&d, RowKind::Line, 1, 1);
        let sel = TextSelection::new(&d, TextPos { row: close, offset: 0 }, TextPos { row: two, offset: 3 }, SelSide::Unified);
        assert_eq!(selected_text(&d, &sel), "}\nb.txt\none\ntwo");
    }

    #[test]
    fn split_selections_stay_on_one_side() {
        let d = doc(DocLayout::Split);
        let first = row_of(&d, RowKind::Line, 0, 0);
        let last = row_of(&d, RowKind::Line, 0, 2);
        let new = TextSelection::new(&d, TextPos { row: first, offset: 0 }, TextPos { row: last, offset: 1 }, SelSide::New);
        assert_eq!(selected_text(&d, &new), "fn main() {\n    new_call();\n}");
        let old = TextSelection { side: SelSide::Old, ..new };
        assert_eq!(selected_text(&d, &old), "fn main() {\n    old();\n}");
    }

    #[test]
    fn one_column_rows_in_split_view_belong_to_both_sides() {
        // c.txt only adds lines: one column even in split view.
        let src = format!("{SRC}diff --git a/c.txt b/c.txt\n--- a/c.txt\n+++ b/c.txt\n@@ -1 +1,2 @@\n keep\n+added\n");
        let mut d = DiffDocument::new(dv_core::parse::parse(src.as_bytes()).unwrap());
        d.set_layout(DocLayout::Split);
        let two = row_of(&d, RowKind::Line, 1, 0);
        let added = row_of(&d, RowKind::Line, 2, 1);
        for side in [SelSide::Old, SelSide::New] {
            assert_eq!(row_text(&d, added as usize, side), Some("added"));
            let sel = TextSelection::new(&d, TextPos { row: two, offset: 0 }, TextPos { row: added, offset: 5 }, side);
            let b = if side == SelSide::Old { "one" } else { "two" };
            assert_eq!(selected_text(&d, &sel), format!("{b}\nc.txt\nkeep\nadded"));
        }
    }

    #[test]
    fn rows_report_their_selected_part() {
        let d = doc(DocLayout::Unified);
        let a = row_of(&d, RowKind::Line, 0, 1);
        let b = row_of(&d, RowKind::Line, 0, 2);
        let sel = TextSelection::new(&d, TextPos { row: b, offset: 6 }, TextPos { row: a, offset: 4 }, SelSide::Unified);
        assert_eq!(sel.in_row(a as usize, 10), Some((4..10, true)));
        assert_eq!(sel.in_row(b as usize, 15), Some((0..6, false)));
        assert_eq!(sel.in_row(b as usize + 1, 15), None);
        let empty = TextSelection::new(&d, sel.anchor, sel.anchor, SelSide::Unified);
        assert_eq!(empty.in_row(b as usize, 15), None);
    }
}

//! How review comments look in the diff: a card under its line, a resolved one folded to a
//! single line, the composer, and that of a comment being written on a file that isn't in the diff
//! any more. Heights are measured before anything is laid out, so nothing moves once it is drawn.

use crate::comments::{CardId, Draft, DraftOn, NewOn, Reveal, Shown, earlier};
use crate::diff_pane::{CARD_FOOT, CARD_GAP, CARD_INSET, CARD_RADIUS, H_EXPAND, HBAR_H, TOOLS_BOTTOM, TOOLS_CLEAR, eid};
use crate::flash::Flash;
use crate::glass;
use crate::review::{Review, app_icon};
use crate::sideways::{CodeBar, CodeOf, sideways_first};
use crate::theme::*;
use crate::ui::{TipExt, inner_button, main_button, quiet_button, tag, text_button};
use dv_core::comments::{Message, Side};
use dv_core::follow::{CodeLine, Place};
use dv_core::when::short as age;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Pixels,
    Point, SharedString, StatefulInteractiveElement, Styled, StyledImage, TextRun, Window, div, font, img, prelude::FluentBuilder, px,
};
use gpui_component::input::Textarea;
use gpui_component::{Icon, IconName};
use std::collections::HashMap;
use std::rc::Rc;

/// A card's height until it is measured (before it is first drawn).
pub const GUESS_H: f32 = 140.;
/// The widest a card gets.
const CARD_W: f32 = 760.;
/// A card narrower than this takes the gutter's space too.
const NARROW: f32 = 320.;
/// A card narrower than this leaves out who resolved it when folded, and the commit it was written on
/// when open.
const FOLDED_NARROW: f32 = 440.;

// Heights, at an interface font of 13 px.
/// Above and below a card, and a folded one.
const MARGIN: f32 = 14.;
const FOLDED_MARGIN: f32 = 6.;
const FOLDED_H: f32 = 28.;
const HEAD_H: f32 = 36.;
const FOOT_H: f32 = 44.;
/// The line that shows the earlier messages.
const EARLIER_H: f32 = 32.;
/// The button that folds a card without a line over its messages.
const FOLD: f32 = 22.;
const SNIPPET_PAD: f32 = 6.;
/// Between a line's number and its text, and after that.
const SNIPPET_GAP: f32 = 12.;
const MESSAGE_PAD: f32 = 10.;
const TEXT_H: f32 = 19.;
const AVATAR: f32 = 22.;
/// The buttons under a message being edited.
const EDIT_BUTTONS_H: f32 = 36.;
/// Around the composer's field, and inside it (the field's own padding).
const FIELD_MARGIN: f32 = 12.;
const FIELD_PAD_X: f32 = 10.;
const FIELD_PAD_Y: f32 = 8.;
/// Rows of text a field shows before it scrolls.
const FIELD_ROWS: (usize, usize) = (3, 14);

/// Rows `text` takes at `width`, `size` large.
pub fn text_rows(text: SharedString, runs: &[TextRun], width: f32, size: gpui::Pixels, window: &Window) -> usize {
    let lines = window.text_system().shape_text(text, size, runs, Some(px(width.max(1.))), None);
    lines.map_or(1, |l| l.iter().map(|l| l.wrap_boundaries().len() + 1).sum())
}

/// Beside the messages of a card in the diff.
const MESSAGE_PAD_X: f32 = 14.;

/// Width of a message's text in a card `w` wide, `pad` beside it.
pub(crate) fn message_w(w: f32, pad: f32) -> f32 {
    // Whole, as the text in it is laid out.
    (w - 2. - 2. * pad - ux(AVATAR) - 10.).floor()
}

/// Where a card goes in its row: from the row's content edge, and its width.
#[derive(Clone, Copy)]
struct Span {
    x: f32,
    w: f32,
}

/// What a card tells about its lines, if they aren't as they were.
fn tag_of(s: &Shown) -> Option<&'static str> {
    let many = s.thread.start != s.thread.end;
    match s.at.place {
        Some(Place::Removed { .. }) => Some(if many { "Lines removed" } else { "Line removed" }),
        Some(Place::Lines { changed: true, .. }) => Some(if many { "Lines changed" } else { "Line changed" }),
        _ => None,
    }
}

/// A comment's lines: as they are, or were.
pub fn lines_of(s: &Shown) -> (u32, u32) {
    match s.at.place {
        Some(Place::Lines { start, end, .. }) => (start, end),
        _ => (s.thread.start, s.thread.end),
    }
}

fn author(agent: Option<&str>) -> SharedString {
    agent.map_or("You".into(), |a| a.to_owned().into())
}

/// The picture of who wrote something, `size` large: a registered agent's, or an initial.
pub fn avatar(agent: Option<&str>, size: f32, cx: &gpui::App) -> gpui::Div {
    let round = div().size(px(size)).flex_none();
    if let Some(image) = agent.and_then(|name| crate::agents::avatar(name, cx)) {
        return round.child(img(image).size_full().rounded_full().object_fit(ObjectFit::Cover));
    }
    round
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(if agent.is_some() { AGENT } else { ACCENT }))
        .text_color(c(ON_ACCENT))
        .text_size(px(size / 2.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(author(agent).chars().next().unwrap_or('?').to_uppercase().to_string())
}

/// What a comment is called, "#3": what one refers to it by.
pub fn number_tag(number: impl IntoElement) -> gpui::Div {
    tag(number, FG_MUTED, NUMBER_BG).font_family(mono_font()).font_weight(FontWeight::SEMIBOLD)
}

/// About how wide a tag saying `says` is: a little more, rather than less.
fn tag_w(says: &str, mono: bool) -> f32 {
    says.chars().count() as f32 * ux(if mono { 7.2 } else { 6.6 }) + 10.
}

/// Asks whether to delete a message, or a comment `with_replies`: a click on it does.
pub(crate) fn delete_pill(id: gpui::ElementId, with_replies: bool) -> gpui::Stateful<gpui::Div> {
    crate::ui::pill(id, c(ERROR_FG), ca(CLEAR))
        .border_color(ca(ERROR_BORDER))
        .text_size(tx(SECONDARY))
        .cursor_pointer()
        .hover(|s| s.bg(ca(HOVER_STRONG)))
        .child(if with_replies { "Delete with replies" } else { "Delete" })
}

/// What became of a comment's lines.
pub fn tag_pill(label: &'static str) -> gpui::Div {
    tag(label, OUTDATED_FG, OUTDATED_BG)
}

fn check() -> Icon {
    app_icon("circle-check").size(px(ux(15.))).flex_none().text_color(c(RESOLVED))
}

/// A card's box: what is on it doesn't reach the diff under it, but the wheel does.
fn card_box(id: gpui::ElementId, at: Span, margin: f32, h: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .mt(px(margin))
        .mb(px(margin))
        .ml(px(at.x))
        .w(px(at.w))
        .h(px(h))
        .flex_none()
        .rounded(px(glass::ROW_RADIUS))
        .border_1()
        .border_color(c(NOTE_BORDER))
        .bg(c(NOTE_BG))
        .overflow_hidden()
        .cursor_default()
        .text_size(tx(TEXT))
        .block_mouse_except_scroll()
}

/// The lines of code in a card as they fit in it: wrapped as the diff's are, or as wide as they are.
struct Snippet {
    number_w: f32,
    /// From after the numbers to the card's edge.
    view_w: f32,
    /// The columns its lines wrap at.
    cols: Option<usize>,
    /// Its widest line, with the room after it.
    content_w: f32,
    /// Each line's text, and where its rows after the first start.
    lines: Vec<(SharedString, Vec<usize>)>,
}

impl Snippet {
    /// `lines` in a card `w` wide, with `room` left at the end of the rows.
    fn new(lines: &[CodeLine], w: f32, room: f32, wrap: bool) -> Snippet {
        let m = metrics();
        let digits = lines.iter().map(|l| l.no.max(1).ilog10() + 1).max().unwrap_or(1) as f32;
        let number_w = (14. + digits * m.char_w).max(32.);
        let view_w = w - 2. - number_w - SNIPPET_GAP;
        let after = SNIPPET_GAP + room;
        let cols = wrap.then(|| ((view_w - after) / m.char_w).floor().max(2.) as usize);
        let text = |l: &CodeLine| {
            let text = crate::diff_pane::expand_tabs(&l.text[..l.text.floor_char_boundary(dv_core::doc::MAX_DISPLAY_BYTES)]).0.into_owned();
            let cuts = cols.map(|cols| crate::wrap::breaks(&text, cols)).unwrap_or_default();
            (text.into(), cuts)
        };
        let lines: Vec<(SharedString, _)> = lines.iter().map(text).collect();
        let widest = if wrap { 0 } else { lines.iter().map(|l| crate::wrap::columns(&l.0)).max().unwrap_or(0) };
        Snippet { number_w, view_w, cols, content_w: (widest as f32 * m.char_w + after).max(view_w), lines }
    }

    fn is_wider(&self) -> bool {
        self.content_w > self.view_w
    }

    fn h(&self) -> f32 {
        let rows: usize = self.lines.iter().map(|l| l.1.len() + 1).sum();
        // The bar goes under the lines.
        rows as f32 * metrics().line_h + snap(SNIPPET_PAD) + snap(if self.is_wider() { HBAR_H } else { SNIPPET_PAD })
    }

    fn bar(&self, id: u32) -> CodeBar {
        CodeBar::new(CodeOf::Comment(id), self.number_w + SNIPPET_GAP, self.view_w, self.content_w)
    }

    /// The code of comment `id`, `lines`, scrolled sideways by `x`; the commented lines are marked.
    fn render(&self, id: u32, lines: &[CodeLine], x: f32) -> gpui::Div {
        let m = metrics();
        let rows = self.lines.iter().zip(lines).enumerate().map(|(i, ((text, cuts), l))| {
            let hang = self.cols.map_or(0, |cols| crate::wrap::hang(text, cols)) as f32 * m.char_w;
            let ends = cuts.iter().copied().chain([text.len()]);
            let parts = [0].into_iter().chain(cuts.iter().copied()).zip(ends).enumerate();
            let parts = parts.map(|(k, (from, to))| {
                div().h(px(m.line_h)).flex().items_center().when(k > 0, |d| d.pl(px(hang))).child(SharedString::from(text[from..to].to_owned()))
            });
            div()
                .flex()
                .when(l.commented, |d| d.bg(ca(COMMENTED_BG)))
                .child(
                    div()
                        .debug_selector(move || format!("comment-number-{id}-{i}"))
                        .w(px(self.number_w))
                        .h(px(m.line_h))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_end()
                        .text_color(c(FG_LINE_NO))
                        .child(l.no.to_string()),
                )
                .child(
                    div().w(px(self.view_w)).flex_none().ml(px(SNIPPET_GAP)).overflow_hidden().flex().child(
                        div()
                            .debug_selector(move || format!("comment-text-{id}-{i}"))
                            .flex_none()
                            .relative()
                            .left(px(-x))
                            .text_color(c(if l.commented { FG_CODE } else { FG_MUTED }))
                            .children(parts),
                    ),
                )
        });
        div()
            .debug_selector(move || format!("comment-code-{id}"))
            .relative()
            .flex_none()
            .h(px(self.h()))
            .pt(px(SNIPPET_PAD))
            .bg(c(WINDOW_BG))
            .in_code_font()
            .text_size(px(m.code))
            .whitespace_nowrap()
            .children(rows)
    }
}

/// The lines a card shows: what was commented on when that changed, or the lines themselves
/// when the diff doesn't show them.
fn snippet_lines(s: &Shown, off: bool) -> &[CodeLine] {
    if tag_of(s).is_some() {
        &s.at.written
    } else if off {
        &s.at.now
    } else {
        &[]
    }
}

/// The room for the button that folds a card without a line over its messages.
fn fold_room(s: &Shown) -> f32 {
    if has_head(s) { 0. } else { ux(FOLD) }
}

impl Review {
    /// Where cards on `side` of `file` go.
    fn card_span(&self, file: Option<usize>, side: Side) -> Span {
        let m = metrics();
        let split = file.is_some_and(|f| self.split_file(f));
        let half = (self.row_w() - 1.) / 2.;
        let (x, w, code) = match (split, side) {
            (false, _) => (0., self.row_w(), self.numbers_w() + m.sign_w),
            (true, Side::Old) => (0., half, m.gutter_w + m.sign_w),
            (true, Side::New) => (half + 1., half, m.gutter_w + m.sign_w),
        };
        let room = w - code - 14.;
        if room < NARROW {
            return Span { x: x + 10., w: (w - 20.).clamp(120., ux(CARD_W)) };
        }
        Span { x: x + code, w: room.min(ux(CARD_W)) }
    }

    // ---- heights ---------------------------------------------------------------------

    /// Measures the cards when something they depend on changed, and moves the rows
    /// accordingly; then scrolls to the one asked for. Before a frame is laid out.
    pub fn measure_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.area_w <= 0. && !(self.comments.slots.is_empty() && self.comments.end.is_empty()) {
            // The area's width is known once it was drawn.
            window.request_animation_frame();
        }
        self.follow_mentions(cx);
        let key = |r: &Review| (r.comments.serial, r.area_w.to_bits(), metrics(), (r.split, r.wrap));
        if self.area_w > 0. && self.comments.measured != Some(key(self)) {
            let mut heights = HashMap::new();
            for s in &self.comments.slots {
                let file = self.shown.doc.as_ref().map(|d| d.rows[s.row as usize].file as usize);
                for &card in &s.cards {
                    heights.insert(card, self.card_h(card, file, window, cx));
                }
            }
            for &card in &self.comments.end {
                heights.insert(card, self.end_card_h(card, window, cx));
            }
            if heights != self.comments.heights {
                self.comments.heights = heights;
                self.heights_changed();
            }
            self.comments.measured = Some(key(self));
        }
        // Nor do files fold any more for being viewed, or passages turn out higher than guessed.
        let settled = (self.file.is_some() || self.views_known()) && self.shown.previews.are_laid();
        if self.area_w > 0. && self.comments.placed && !self.comments.stale && settled {
            self.settle_hold();
        }
        if let Some((card, how)) = self.comments.reveal
            && self.viewport_height() > 1.
        {
            let there = self.comments.heights.contains_key(&card);
            // Not there yet: being read. Else it is nowhere, and isn't waited for.
            if there && self.reveal_card(card, how, window, cx) || !there && self.comments.placed && !self.comments.stale {
                self.comments.reveal = None;
            }
        }
    }

    /// Height of a card in the diff with the space around it.
    fn card_h(&self, card: CardId, file: Option<usize>, window: &Window, cx: &Context<Self>) -> f32 {
        let at = self.card_span(file, self.comments.side(card));
        match card {
            CardId::Draft(id) => self.comments.draft(id).map_or(0., |d| self.composer_h(d, at.w, window, cx) + 2. * ux(MARGIN)),
            CardId::Thread(id) => self.comments.thread(id).map_or(0., |s| self.thread_h(s, at.w, window, cx)),
        }
    }

    fn thread_h(&self, s: &Shown, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        if !self.comments.expanded(s) {
            return ux(FOLDED_H) + 2. * ux(FOLDED_MARGIN);
        }
        let off = self.comments.off_lines.contains(&CardId::Thread(s.thread.id));
        let lines = snippet_lines(s, off);
        let mut h = 2. * (hairline_w() + ux(MARGIN));
        if has_head(s) {
            h += ux(HEAD_H);
        }
        if !lines.is_empty() {
            h += Snippet::new(lines, w, fold_room(s), self.wrap).h();
        }
        if earlier(&s.thread.messages) > 0 {
            h += ux(EARLIER_H);
        }
        let shown = &s.thread.messages[self.comments.first_shown(&s.thread)..];
        h += shown.iter().map(|m| self.message_h(s.thread.id, m, message_w(w, MESSAGE_PAD_X), window, cx)).sum::<f32>();
        h + self.thread_foot_h(s.thread.id, w, window, cx)
    }

    /// What is under a comment's messages: the answer being written, and the buttons.
    fn thread_foot_h(&self, thread: u32, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        ux(FOOT_H) + self.comments.reply_to(thread).map_or(0., |d| self.field_h(d, w, window, cx) + snap(FIELD_MARGIN))
    }

    /// Height of a message, its text `w` wide.
    pub(crate) fn message_h(&self, thread: u32, m: &Message, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        let frame = 2. * ux(MESSAGE_PAD) + ux(TEXT_H);
        if let Some(d) = self.comments.edit_of(thread, m.id) {
            return frame + snap(4.) + self.field_rows_h(d, w, window, cx) + ux(EDIT_BUTTONS_H);
        }
        frame + crate::markdown::read(&m.text).height(w, window.text_system())
    }

    fn composer_h(&self, d: &Draft, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        2. * hairline_w() + snap(FIELD_MARGIN) + self.field_h(d, w, window, cx) + ux(FOOT_H)
    }

    /// Height of a draft's field in a card `w` wide.
    fn field_h(&self, d: &Draft, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        self.field_rows_h(d, w - 2. - 2. * FIELD_MARGIN, window, cx)
    }

    /// Height of a draft's field `w` wide: it grows with its text.
    pub(crate) fn field_rows_h(&self, d: &Draft, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        let text = d.input.read(cx).value();
        let run = TextRun { len: text.len(), font: font(ui_font()), color: c(FG), background_color: None, underline: None, strikethrough: None };
        // The caret needs a little room at the end of a row.
        let rows = text_rows(text, &[run], w - 2. - 2. * FIELD_PAD_X - 4., tx(13.), window);
        let h = rows.clamp(FIELD_ROWS.0, FIELD_ROWS.1) as f32 * ux(TEXT_H) + 2. * (snap(FIELD_PAD_Y) + hairline_w());
        self.comments.fields.borrow_mut().insert(d.id, h);
        h
    }

    /// Height of a card after the diff, with the gap above it.
    fn end_card_h(&self, card: CardId, window: &Window, cx: &Context<Self>) -> f32 {
        snap(CARD_GAP) + metrics().file_h + 2. * hairline_w() + snap(CARD_FOOT) + self.card_h(card, None, window, cx)
    }

    // ---- scrolling -------------------------------------------------------------------

    /// Height of the cards after the diff, where they are shown.
    pub fn end_height(&self) -> f32 {
        let last = self.shown.doc.as_ref().and_then(|d| d.order.last()).map(|&f| f as usize);
        if self.comments.end.is_empty() || self.one_file && last.is_some_and(|f| f != self.shown.view_file) { 0. } else { self.hidden_message_h() + self.comments.end_h }
    }

    /// With every file hidden, the message comes before the cards in the same scroll area.
    pub fn hidden_message_h(&self) -> f32 {
        if self.shown.doc.as_ref().is_some_and(|d| d.order.is_empty() && !d.diff.files.is_empty()) { ux(120.) } else { 0. }
    }

    /// Where the cards under row `ix` start: over the strip and the foot the row may have.
    fn slot_top(&self, ix: usize, h: f32) -> f32 {
        let Some(doc) = &self.shown.doc else { return 0. };
        let trailing = if self.shown.trailing.binary_search(&(ix as u32)).is_ok() { snap(H_EXPAND) } else { 0. };
        let foot = if crate::diff_pane::ends_card(doc, ix) { snap(CARD_FOOT) } else { 0. };
        self.shown.layout.top(ix) + self.shown.layout.height(ix) - foot - trailing - h
    }

    /// Where a card is in the diff's content (without the space around it), and its height.
    pub fn card_top(&self, card: CardId) -> Option<(f32, f32)> {
        let c = &self.comments;
        let h = |card: &CardId| c.heights.get(card).copied().unwrap_or(GUESS_H);
        let after = |cards: &[CardId]| cards.iter().position(|&x| x == card).map(|i| cards[..i].iter().map(h).sum::<f32>());
        if let Some(s) = c.slots.iter().find(|s| s.cards.contains(&card)) {
            let (row, side) = (s.row as usize, c.side(card));
            let (top, y) = match self.cell_bounds(row, side.into()) {
                Some((dy, high)) => {
                    let same: Vec<CardId> = s.cards.iter().copied().filter(|&x| c.side(x) == side).collect();
                    (self.shown.layout.top(row) + dy + high, after(&same)?)
                }
                None => (self.slot_top(row, s.h), after(&s.cards)?),
            };
            return Some((top + y + ux(FOLDED_MARGIN), h(&card) - 2. * ux(FOLDED_MARGIN)));
        }
        after(&c.end).map(|y| (self.shown.layout.total() + self.hidden_message_h() + y + snap(CARD_GAP), h(&card) - snap(CARD_GAP)))
    }

    /// Whether comment `id`'s card is on screen, or part of it: once the view is where it goes.
    pub fn comment_in_view(&self, id: u32, cx: &gpui::App) -> bool {
        if self.comments.away.contains(&id) {
            let (y, view) = self.list_view();
            return self.lists_comments(cx) && self.is_opened_here(id) && self.listed_at(id).is_some_and(|(top, h)| top < y + view && top + h > y);
        }
        matches!(self.comments.reveal, Some((CardId::Thread(to), _)) if to == id) || self.card_at(id, self.nav_y()).is_some()
    }

    /// Where comment `id`'s card is ([`Self::card_top`]), if part of it is in the view at `y`.
    fn card_at(&self, id: u32, y: f32) -> Option<(f32, f32)> {
        let card = CardId::Thread(id);
        let hidden = self.one_file
            && self.comments.slots.iter().find(|s| s.cards.contains(&card)).zip(self.shown.doc.as_ref()).is_some_and(|(s, d)| d.rows[s.row as usize].file as usize != self.shown.view_file);
        self.card_top(card).filter(|&(top, h)| !hidden && top < y + self.viewport_height() && top + h > y + self.header_cover_at(y))
    }

    /// The comment whose card window point `p` is on.
    pub fn comment_at(&self, p: Point<Pixels>) -> Option<u32> {
        let b = self.diff_scroll.bounds();
        let (x, y) = (f32::from(p.x - b.origin.x) - self.row_x0(), f32::from(p.y - b.origin.y));
        let at = self.scroll_y();
        if !b.contains(&p) || y < self.header_cover_at(at) {
            return None;
        }
        self.comments.shown.iter().map(|s| s.thread.id).find(|&id| {
            let card = CardId::Thread(id);
            let span = self.card_span(self.comments.files.get(&id).copied(), self.comments.side(card));
            self.card_at(id, at).is_some_and(|(top, h)| (top..top + h).contains(&(y + at)) && (span.x..span.x + span.w).contains(&x))
        })
    }

    /// Where each message of comment `thread` is in the diff's content, its top and its end, as
    /// [`Self::part_of`] measures them: none while its card is folded or not placed.
    pub(crate) fn message_spans(&self, thread: u32, window: &Window, cx: &Context<Self>) -> Option<Vec<(u32, f32, f32)>> {
        let s = self.comments.thread(thread).filter(|s| self.comments.expanded(s))?;
        let card = CardId::Thread(thread);
        let (top, h) = self.card_top(card)?;
        let w = self.card_w(s);
        // From its end up: its margin, border and foot, then each message.
        let mut end = top + h + ux(FOLDED_MARGIN) - hairline_w() - ux(MARGIN) - self.thread_foot_h(thread, w, window, cx);
        let mut spans: Vec<(u32, f32, f32)> = s
            .thread
            .messages
            .iter()
            .rev()
            .map(|m| {
                let h = self.message_h(thread, m, message_w(w, MESSAGE_PAD_X), window, cx);
                end -= h;
                (m.id, end, end + h)
            })
            .collect();
        spans.reverse();
        Some(spans)
    }

    /// Of comment `thread` gone to at its message `message`, while it has answers not seen yet:
    /// where the first of that message and those answers starts, where the buttons under its last
    /// message end, and where `message` ends.
    fn with_new_answers(&self, thread: u32, message: u32, window: &Window, cx: &Context<Self>) -> Option<(f32, f32, f32)> {
        let &to = self.unseen.get(&thread)?;
        let spans = self.message_spans(thread, window, cx)?;
        let &(_, first, _) = spans.iter().find(|&&(id, _, _)| id > to)?;
        let &(_, top, end) = spans.iter().find(|&&(id, _, _)| id == message)?;
        let s = self.comments.thread(thread)?;
        let foot = self.thread_foot_h(thread, self.card_w(s), window, cx);
        Some((top.min(first), spans.last()?.2 + foot, end))
    }

    /// The part of `card` that `how` is about: the space under it, and its height. None if that
    /// is all of it.
    fn part_of(&self, card: CardId, how: Reveal, window: &Window, cx: &Context<Self>) -> Option<(f32, f32)> {
        let CardId::Thread(thread) = card else { return None };
        // Of a message gone to that is the last one, the buttons under it too.
        let (message, with_foot) = match how {
            Reveal::Nearest => return None,
            Reveal::Go(message) => (Some(message), true),
            Reveal::Writing(draft) => match *self.comments.draft(draft)?.on() {
                DraftOn::Edit { message, .. } => (Some(message), false),
                _ => (None, false),
            },
        };
        let s = self.comments.thread(thread).filter(|s| self.comments.expanded(s))?;
        let w = self.card_w(s);
        let foot = self.thread_foot_h(thread, w, window, cx);
        let (under, h) = match message {
            None => (0., foot),
            Some(message) => {
                let messages = &s.thread.messages;
                let i = messages.iter().position(|m| m.id == message)?;
                let h = |m: &Message| self.message_h(thread, m, message_w(w, MESSAGE_PAD_X), window, cx);
                let under = messages[i + 1..].iter().map(h).sum::<f32>();
                if with_foot && i + 1 == messages.len() { (0., h(&messages[i]) + foot) } else { (foot + under, h(&messages[i])) }
            }
        };
        Some((under + hairline_w() + ux(MARGIN), h))
    }

    /// Scrolls so that `card` is in view; whether it is in the diff.
    fn reveal_card(&mut self, card: CardId, how: Reveal, window: &Window, cx: &Context<Self>) -> bool {
        // In one-file mode, its file; after the diff, the last one.
        let row = self.comments.slots.iter().find(|s| s.cards.contains(&card)).map(|s| s.row as usize);
        if let Some(row) = row {
            self.show_file_of_row(row);
        } else if self.one_file
            && self.comments.end.contains(&card)
            && let Some(last) = self.shown.doc.as_ref().and_then(|d| d.order.last()).map(|&f| f as usize)
            && last != self.shown.view_file
        {
            self.shown.view_file = last;
            self.rows_changed();
        }
        let Some((mut top, mut h)) = self.card_top(card) else { return false };
        let card_top = top;
        let (y, view) = (self.nav_y(), self.viewport_height());
        let head = self.head_h();
        // Buttons in it aren't to be under the diff's own.
        let writing = matches!(how, Reveal::Writing(_));
        let clear = if how == Reveal::Nearest { 0. } else { TOOLS_CLEAR };
        if let Some((under, part)) = self.part_of(card, how, window, cx) {
            let end = top + h + if row.is_some() { ux(FOLDED_MARGIN) } else { 0. };
            (top, h) = (end - under - part, part);
        }
        if let Reveal::Go(message) = how
            && let CardId::Thread(thread) = card
        {
            self.shown.flash = Some(Flash::message(thread, message));
            // Its answers not seen yet too: they are seen once on screen, from the first on.
            if let Some((first, end, message_end)) = self.with_new_answers(thread, message, window, cx) {
                if end - first + clear + 10. <= view - head {
                    // All of them, and the buttons under the last: placed as one.
                    (top, h) = (first, end - first);
                } else {
                    // Too tall for that: as many as fit from the first, just under the header, as
                    // long as the message gone to is in view with them.
                    let from_first = |y: f32| first >= y + self.header_cover_at(y) && message_end <= y + view;
                    let at = self.scroll_for_top(first);
                    if from_first(y) {
                        return true;
                    }
                    if from_first(at) {
                        self.glide_to(at);
                        return true;
                    }
                }
            }
        }
        // With the lines it is about, a third down, or higher if its end needs the room. Short of
        // room for that over the diff's buttons, the card's foot is beside them: only its number is there.
        let third = (view - head) / 3.;
        let with_lines = if matches!(how, Reveal::Go(_)) {
            let line = self.comments.first_rows.get(&card).map_or(card_top, |&r| {
                let top = self.shown.layout.top(r as usize) + self.block_offset(r as usize, self.comments.side(card) == Side::Old);
                top.max(card_top - view / 3.)
            });
            let at_top = self.scroll_for_top(line - 10.);
            [clear, TOOLS_BOTTOM].into_iter().find_map(|clear| {
                let to = self.scroll_for_top(line - third).max(top + h + clear - view);
                (to <= at_top).then_some((at_top, to, clear))
            })
        } else {
            None
        };
        let clear = with_lines.map_or(clear, |(_, _, clear)| clear);
        let fits = |y: f32| top >= y + self.header_cover_at(y) && top + h + clear <= y + view;
        if fits(y) && with_lines.is_none_or(|(at_top, ..)| y <= at_top) {
            return true;
        }
        match how {
            Reveal::Nearest | Reveal::Writing(_) => {
                let foot = clear.max(10.);
                let down = y + (top + h + foot - (y + view)).max(0.);
                // Of text too tall for the view, its end: that is where it is typed.
                let too_tall = h + 10. + foot > view - head;
                let up = if too_tall && writing { top + h + foot - view } else { self.scroll_for_top(top - 10.) };
                self.glide_to(down.min(up));
            }
            Reveal::Go(_) => {
                // Without room for both, what is gone to alone, likewise; too tall for the view, from
                // its start.
                let alone = || self.scroll_for_top(top - third).max(top + h + clear - view).min(self.scroll_for_top(top - 10.));
                self.glide_to(with_lines.map_or_else(alone, |(_, to, _)| to));
            }
        }
        true
    }

    // ---- drawing ---------------------------------------------------------------------

    /// The plus that comments on a line, over its sign: shown while the pointer is on the row.
    pub fn plus_button(&self, row: usize, side: crate::selection::SelSide, x: f32, group: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let m = metrics();
        div()
            .id(eid(if side == crate::selection::SelSide::Old { "plus-old" } else { "plus" }, row))
            .debug_selector(move || format!("plus-{row}"))
            .absolute()
            .left(px(x + (m.sign_w - 20.) / 2.))
            .top(px((m.line_h - 18.) / 2.))
            .w(px(20.))
            .h(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .bg(c(ACCENT))
            .text_color(c(ON_ACCENT))
            .cursor_pointer()
            .invisible()
            .group_hover(group, |s| s.visible())
            .child(Icon::new(IconName::Plus).size(px(13.)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if let Some((file, side, start, end)) = this.plus_lines(row, side) {
                    this.comment_on(file, side, start, end, window, cx);
                }
            }))
            .into_any_element()
    }

    /// The cards under a row.
    pub fn render_slot(&self, cards: &[CardId], file: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        cards
            .iter()
            .filter_map(|&card| {
                let at = self.card_span(Some(file), self.comments.side(card));
                let h = self.comments.heights.get(&card).copied()?;
                Some(match card {
                    CardId::Thread(id) => self.thread_card(self.comments.thread(id)?, at, h, cx),
                    CardId::Draft(id) => self.composer_card(self.comments.draft(id)?, at, h, cx),
                })
            })
            .collect()
    }

    /// The cards of comments being written on files that aren't in the diff.
    pub fn render_end_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let at = self.card_span(None, Side::New);
        let cards = self.comments.end.clone();
        cards
            .iter()
            .filter_map(|&card| {
                let h = self.comments.heights.get(&card).copied()?;
                let CardId::Draft(id) = card else { return None };
                let d = self.comments.draft(id)?;
                let DraftOn::New(on) = d.on() else { return None };
                let path = on.at.path.clone();
                let body = self.composer_card(d, at, h - snap(CARD_GAP) - metrics().file_h - 2. * hairline_w() - snap(CARD_FOOT), cx);
                let (dir, name) = path.rfind('/').map_or(("", path.as_str()), |i| path.split_at(i + 1));
                let head = div()
                    .h(px(metrics().file_h))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .bg(c(FILE_HEADER_BG))
                    .rounded_t(px(CARD_RADIUS - 1.))
                    .border_b_1()
                    .border_color(ca(HAIRLINE))
                    .text_size(tx(TEXT))
                    .whitespace_nowrap()
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .text_color(c(FG_DIM))
                            .child(dir.to_owned())
                            .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(name.to_owned())),
                    )
;
                Some(
                    div()
                        .h(px(h - snap(CARD_GAP)))
                        .mt(px(CARD_GAP))
                        .mx(px(CARD_INSET))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .rounded(px(CARD_RADIUS))
                        .border_1()
                        .border_color(ca(HAIRLINE))
                        .bg(c(WINDOW_BG))
                        .shadow(glass::card_shadow())
                        .child(head)
                        .child(body)
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// A comment `h` high with the space around it.
    fn thread_card(&self, s: &Shown, at: Span, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = &s.thread;
        let id = t.id;
        let off = self.comments.off_lines.contains(&CardId::Thread(id));
        let tag = tag_of(s);
        let name = "comment";
        // The one the keys are about is outlined.
        let is_held = self.held_comment() == Some(id);
        let moved = cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| this.let_go_of_comment(ev.position, cx));
        let held = |d: gpui::Stateful<gpui::Div>| d.when(is_held, |d| d.border_color(c(ACCENT))).on_mouse_move(moved);
        if !self.comments.expanded(s) {
            // Who resolved it, or spoke last.
            let last = &t.messages[t.messages.len() - 1];
            let (by, time) = t.resolved.as_ref().map_or((last.agent.as_deref(), last.time), |r| (r.agent.as_deref(), r.time));
            let margin = ux(FOLDED_MARGIN);
            let new = self.new_answers(id, cx.background_executor().now());
            // Too narrow for all of it, what became of its lines gives way first, then its number;
            // the tag of its new answers and the chevron stay.
            let number = format!("#{id}");
            let needs = |number: Option<&str>, pill: Option<&str>| {
                let parts = [Some(ux(15.)), number.map(|n| tag_w(n, true)), Some(0.), new.map(|(n, _)| tag_w(&crate::ui::new_tag_says(n), false)), pill.map(|p| tag_w(p, false)), Some(14.)];
                let parts: Vec<f32> = parts.into_iter().flatten().collect();
                22. + parts.iter().sum::<f32>() + 8. * (parts.len() - 1) as f32
            };
            let pill = tag.filter(|&p| needs(Some(&number), Some(p)) <= at.w);
            let numbered = pill.is_some() || needs(Some(&number), None) <= at.w;
            return card_box(eid(name, id as usize), at, margin, h - 2. * margin)
                .map(held)
                .debug_selector(move || format!("comment-{id}"))
                .rounded(px(glass::ROW_RADIUS))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .text_size(tx(TEXT))
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|s| s.bg(c(FILE_HEADER_HOVER)))
                .child(match t.begun_by() {
                    _ if !t.is_open() => check().into_any_element(),
                    None => app_icon("message-square").size(px(ux(15.))).flex_none().text_color(c(NOTE_COUNT)).into_any_element(),
                    agent => avatar(agent, ux(15.), cx).debug_selector(move || format!("folded-agent-{id}")).into_any_element(),
                })
                .when(numbered, |d| d.child(number_tag(number)))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG_MUTED)).child(crate::markdown::read(&t.messages[0].text).title()))
                // Answers not seen yet: before the tag of its lines, which stays where it is as this
                // one comes and goes.
                .children(new.map(|(n, shows)| crate::ui::fading(crate::ui::new_tag(n).debug_selector(move || format!("folded-unseen-{id}")), shows)))
                .children(pill.map(|t| tag_pill(t).debug_selector(move || format!("folded-tag-{id}"))))
                .when(at.w >= ux(FOLDED_NARROW), |d| d.child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(format!("{} · {}", author(by), age(time)))))
                .child(div().flex_none().debug_selector(move || format!("folded-chevron-{id}")).child(Icon::new(IconName::ChevronRight).size(px(14.)).text_color(c(FG_DIM))))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_comment(id, window, cx)))
                .into_any_element();
        }
        let margin = ux(MARGIN);
        let lines = snippet_lines(s, off);
        let line = |d: gpui::Div| d.border_color(ca(HAIRLINE)).border_b_1();
        let mut card = card_box(eid(name, id as usize), at, margin, h - 2. * margin).map(held).debug_selector(move || format!("comment-{id}")).flex().flex_col();
        if has_head(s) {
            let resolved = t.resolved.as_ref().map(|r| format!("Resolved by {}", r.agent.as_deref().unwrap_or("you")));
            card = card.child(
                line(div())
                    .h(px(ux(HEAD_H)))
                    .flex_none()
                    .child(
                        div()
                            .id(eid("comment-head", id as usize))
                            .debug_selector(move || format!("comment-fold-{id}"))
                            .size_full()
                            .rounded_t(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(12.))
                            .whitespace_nowrap()
                            .when_some(resolved, |d, r| d.child(check()).child(div().min_w_0().overflow_hidden().text_ellipsis().child(r)))
                            .children(tag.map(tag_pill))
                            .child(div().flex_1())
                            .when(tag.is_some() && at.w >= ux(FOLDED_NARROW), |d| d.child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(on_commit(&t.commit))))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(FILE_HEADER_HOVER)))
                            .child(Icon::new(IconName::ChevronDown).size(px(14.)).flex_none().text_color(c(FG_DIM)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_comment(id, window, cx))),
                    ),
            );
        }
        if !lines.is_empty() {
            let code = Snippet::new(lines, at.w, fold_room(s), self.wrap);
            let bar = code.bar(id);
            let el = code.render(id, lines, if code.is_wider() { self.code_x_in(bar) } else { 0. });
            card = card.child(el.when(code.is_wider(), |d| d.child(sideways_first(cx.entity().downgrade(), bar)).child(self.code_bar(bar, cx))));
        }
        let (earlier, first) = (earlier(&t.messages), self.comments.first_shown(t));
        let headless = !has_head(s);
        if earlier > 0 {
            let whole = self.comments.is_whole(id);
            card = card.child(
                div()
                    .id(eid("comment-earlier", id as usize))
                    .debug_selector(move || format!("comment-earlier-{id}"))
                    .h(px(ux(EARLIER_H)))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .when(!lines.is_empty(), |d| d.border_t_1().border_color(ca(HAIRLINE)))
                    .when(headless && lines.is_empty(), |d| d.rounded_t(px(9.)))
                    .text_size(tx(SECONDARY))
                    .text_color(c(FG_DIM))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(FILE_HEADER_HOVER)))
                    .child(
                        div().w(px(ux(AVATAR))).flex_none().flex().justify_center().child(Icon::new(if whole { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(14.))),
                    )
                    .child(if earlier == 1 { "1 earlier message".to_owned() } else { format!("{earlier} earlier messages") })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_earlier(id, cx))),
            );
        }
        for (i, m) in t.messages.iter().enumerate().skip(first) {
            // The button that folds the card is over its first line.
            let room = if headless && lines.is_empty() && earlier == 0 && i == first { ux(FOLD) } else { 0. };
            card = card.child(self.message(s, m, i > first || earlier > 0 || !lines.is_empty(), room, (message_w(at.w, MESSAGE_PAD_X), MESSAGE_PAD_X), cx));
        }
        let fold = |name: &'static str, icon: IconName| {
            inner_button(eid(name, id as usize), Icon::new(icon))
                .debug_selector(move || format!("{name}-{id}"))
                .tip("Fold")
        };
        if headless {
            let top = if lines.is_empty() { (ux(EARLIER_H) - ux(FOLD)) / 2. } else { SNIPPET_PAD };
            card = card.child(
                fold("comment-fold", IconName::ChevronDown)
                    .absolute()
                    .top(px(top))
                    .right(px(8.))
                    .occlude()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_comment(id, window, cx))),
            );
        }
        // At the end of a card taller than the view, the one at its top is out of sight.
        let fold_end = (h > self.viewport_height() - self.head_h()).then(|| {
            fold("comment-fold-end", IconName::ChevronUp)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_comment(id, window, cx)))
        });
        let (start, end) = lines_of(s);
        let at_lines = match (start == end, off) {
            (true, false) => None,
            (true, true) => Some(format!("Line {start}")),
            (false, _) => Some(format!("Lines {start}–{end}")),
        };
        let number = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(tx(SECONDARY))
            .text_color(c(FG_DIM))
            .child(number_tag(format!("#{id}")))
            .children(at_lines);
        let foot = div().h(px(ux(FOOT_H))).flex_none().flex().items_center().gap(px(8.)).px(px(12.));
        card = match self.comments.reply_to(id) {
            Some(d) => card
                .child(div().flex_none().border_t_1().border_color(ca(HAIRLINE)).pt(px(snap(FIELD_MARGIN) - hairline_w())).px(px(FIELD_MARGIN)).child(self.field(d, at.w - 2. - 2. * FIELD_MARGIN, cx)))
                .child(foot.child(number).child(div().flex_1()).children(self.draft_buttons(d, "Reply", cx))),
            None => {
                let open = t.is_open();
                let toggle = text_button(eid("comment-toggle", id as usize), if open { "Resolve" } else { "Reopen" })
                    .debug_selector(move || format!("comment-toggle-{id}"))
                    .tip_keys(if open { "Resolve" } else { "Reopen" }, Some("⇧C"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| if open { this.be_done_with(id, cx) } else { this.reopen_comment(id, cx) }));
                card.child(
                    foot.border_t_1()
                        .border_color(ca(HAIRLINE))
                        .child(
                            text_button(eid("comment-reply", id as usize), "Reply")
                                .debug_selector(move || format!("comment-reply-{id}"))
                                .tip_keys("Reply", Some("C"))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.reply_to_comment(id, window, cx))),
                        )
                        .child(toggle)
                        .child(div().flex_1())
                        .child(number)
                        .children(fold_end),
                )
            }
        };
        card.into_any_element()
    }

    /// A message, with a `line` over it and `room` left at the end of its first line; its text `w`
    /// wide, with `pad` beside it.
    pub(crate) fn message(&self, s: &Shown, m: &Message, line: bool, room: f32, (w, pad): (f32, f32), cx: &Context<Self>) -> AnyElement {
        let (thread, message) = (s.thread.id, m.id);
        let edit = self.comments.edit_of(thread, message);
        let group = SharedString::from(format!("message-{thread}-{message}"));
        let key = thread as usize * 1000 + message as usize;
        let asked = self.comments.confirm_delete == Some((thread, message));
        let replies = s.thread.messages.len() - 1;
        let small = |id: &'static str, icon: &str| {
            inner_button(eid(id, key), app_icon(icon)).debug_selector(move || format!("{id}-{thread}-{message}"))
        };
        // Of the user's own, and to be rid of a comment an agent began; shown with the pointer on it.
        let (own, first) = (m.agent.is_none(), message == s.thread.messages[0].id);
        let actions = ((own || first) && edit.is_none()).then(|| {
            let delete = cx.listener(move |this, _: &ClickEvent, _, cx| this.delete_message(thread, message, cx));
            let row = div().flex_none().flex().items_center().gap(px(2.));
            if asked {
                // The first message takes the replies with it.
                return row.child(
                    delete_pill(eid("message-delete-now", key), first && replies > 0)
                        .debug_selector(move || format!("message-delete-now-{thread}-{message}"))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.comments.confirm_delete = None;
                            cx.notify();
                        }))
                        .on_click(delete),
                );
            }
            row.invisible()
                .group_hover(group.clone(), |s| s.visible())
                .when(own, |d| {
                    d.child(small("message-edit", "pencil").tip("Edit").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.edit_message(thread, message, window, cx))))
                })
                .child(small("message-delete", "trash").tip("Delete").on_click(delete))
        });
        let pictured = m.agent.as_deref().is_some_and(|name| crate::agents::avatar(name, cx).is_some());
        let avatar = avatar(m.agent.as_deref(), ux(AVATAR), cx).when(pictured, |d| d.debug_selector(move || format!("avatar-{thread}-{message}")));
        let edited = if m.edited.is_some() { " · edited" } else { "" };
        let body = match edit {
            Some(d) => {
                div().pt(px(4.)).child(self.field(d, w, cx)).child(
                    div().h(px(ux(EDIT_BUTTONS_H))).flex().items_end().justify_end().gap(px(8.)).children(self.draft_buttons(d, "Save", cx)),
                )
            }
            // Measured with it, so known by now.
            None => div().children(self.text_system.as_ref().map(|text| {
                let read = crate::markdown::read(&m.text);
                let files = read.paths().filter_map(|p| Some((p.clone(), self.mentioned(p)?))).collect();
                let review = cx.entity().downgrade();
                let go = move |file: &str, line: u32, whole: bool, cx: &mut gpui::App| {
                    review.update(cx, |r, cx| r.go_to_mention(file, line, whole, cx)).ok();
                };
                let revisions = read.revisions().filter_map(|name| Some((name.to_owned(), self.revision_named(name)?))).collect();
                let review = cx.entity().downgrade();
                let show = move |name: &str, own_tab: bool, cx: &mut gpui::App| {
                    review.update(cx, |r, cx| r.go_to_revision(name, own_tab, cx)).ok();
                };
                let leads = crate::markdown::Leads { files: Rc::new(files), go: Rc::new(go), revisions: Rc::new(revisions), show: Rc::new(show), follow: None };
                read.view(key, w, &leads, text)
            })),
        };
        div()
            .group(group)
            .debug_selector(move || format!("message-{thread}-{message}"))
            .relative()
            .flex_none()
            .flex()
            .gap(px(10.))
            .px(px(pad))
            .pt(px(ux(MESSAGE_PAD) - if line { hairline_w() } else { 0. }))
            .pb(px(ux(MESSAGE_PAD)))
            .when(line, |d| d.border_t_1().border_color(ca(HAIRLINE)))
            .children(self.shown.flash.as_ref().and_then(|f| f.around_message(thread, message)))
            .child(avatar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .h(px(ux(TEXT_H)))
                            .pr(px(room))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .whitespace_nowrap()
                            // Short of room, the time gives way first, then the name: a new answer's
                            // mark stays whole.
                            .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(author(m.agent.as_deref())))
                            .child({
                                let mut time = div().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG_DIM)).child(format!("· {}{edited}", age(m.time)));
                                time.style().flex_shrink = Some(100.);
                                time
                            })
                            .children(self.new_mark(thread, message, m.agent.is_some(), cx.background_executor().now()).map(|shows| {
                                crate::ui::fading(crate::ui::new_tag(1).ml(px(2.)).debug_selector(move || format!("unseen-{thread}-{message}")), shows)
                            }))
                            .child(div().flex_1())
                            .children(actions),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    /// The width of a comment's card, wherever it is.
    fn card_w(&self, s: &Shown) -> f32 {
        let card = CardId::Thread(s.thread.id);
        let file = self.comments.slots.iter().find(|x| x.cards.contains(&card)).and_then(|x| Some(self.shown.doc.as_ref()?.rows[x.row as usize].file as usize));
        self.card_span(file, s.thread.side).w
    }

    /// A comment being written.
    fn composer_card(&self, d: &Draft, at: Span, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let margin = ux(MARGIN);
        let place = match d.on() {
            DraftOn::New(NewOn { at, .. }) => {
                let name = at.path.rsplit('/').next().unwrap_or_default();
                match at.place {
                    Some(Place::Lines { start, end, .. }) if start != end => format!("{name}:{start}–{end}"),
                    Some(Place::Lines { start, .. }) => format!("{name}:{start}"),
                    _ => name.to_owned(),
                }
            }
            _ => String::new(),
        };
        let id = d.id;
        card_box(eid("composer", id as usize), at, margin, h - 2. * margin)
            .debug_selector(|| "composer".into())
            .flex()
            .flex_col()
            .child(div().flex_none().pt(px(FIELD_MARGIN)).px(px(FIELD_MARGIN)).child(self.field(d, at.w - 2. - 2. * FIELD_MARGIN, cx)))
            .child(
                div()
                    .h(px(ux(FOOT_H)))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(FIELD_MARGIN))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(place))
                    .children(self.draft_buttons(d, "Comment", cx)),
            )
            .into_any_element()
    }

    /// A draft's text field, `w` wide.
    pub(crate) fn field(&self, d: &Draft, w: f32, cx: &Context<Self>) -> AnyElement {
        let id = d.id;
        // As measured: what is left of its card's height is fixed.
        let h = self.comments.fields.borrow().get(&id).copied().unwrap_or_default();
        div()
            .id(eid("field", id as usize))
            .debug_selector(|| "draft-field".into())
            .w(px(w))
            .h(px(h))
            .flex_none()
            .rounded(px(glass::ROW_RADIUS))
            .border_1()
            .border_color(c(if self.comments.focused == Some(id) { ACCENT } else { NOTE_BORDER }))
            .bg(c(WINDOW_BG))
            // It has a menu of its own, not also that of what it is in.
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_action(cx.listener(move |this, _: &gpui_component::input::Escape, window, cx| this.cancel_draft(id, true, window, cx)))
            .child(crate::ui::faint_placeholder(&d.input))
            // What is sent is what was typed: not typed on while it is on its way.
            .child(Textarea::new(&d.input).appearance(false).readonly(d.saving).h(px(h - 2. * hairline_w())).text_size(tx(TEXT)).line_height(px(ux(TEXT_H))))
            .into_any_element()
    }

    /// Cancel and `save`.
    pub(crate) fn draft_buttons(&self, d: &Draft, save: &'static str, cx: &Context<Self>) -> [AnyElement; 2] {
        let id = d.id;
        let off = d.saving || d.input.read(cx).value().trim().is_empty();
        [
            quiet_button(eid("draft-cancel", id as usize), "Cancel")
                .debug_selector(|| "draft-cancel".into())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.cancel_draft(id, false, window, cx)))
                .into_any_element(),
            main_button(eid("draft-save", id as usize), save, !off)
                .debug_selector(|| "draft-save".into())
                .map(|b| {
                    let keys = div().text_size(tx(SMALL)).opacity(0.75).child(crate::system::keys().written("⌘↩"));
                    if d.saving { b.child(crate::ui::later(format!("draft-saving-{id}"), crate::ui::spinner()).after(keys)) } else { b.child(keys) }
                })
                .when(!off, |d| {
                    d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.save_draft(id, cx);
                        this.keys_to_diff(window, cx);
                    }))
                })
                .into_any_element(),
        ]
    }
}

/// Whether a card has a line over its messages: who resolved it, or what happened to its
/// lines.
fn has_head(s: &Shown) -> bool {
    !s.thread.is_open() || tag_of(s).is_some()
}

fn on_commit(sha: &str) -> String {
    format!("written on {}", dv_core::commits::short(sha))
}

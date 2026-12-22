//! How review comments look in the diff: a card under its line, a resolved one folded to a
//! single line, the composer, and cards for files that aren't in the diff any more. Heights
//! are measured before anything is laid out, so nothing moves once it is drawn.

use crate::comments::{CardId, Draft, DraftOn, Reveal, Shown, earlier};
use crate::diff_pane::{CARD_FOOT, CARD_GAP, CARD_INSET, CARD_RADIUS, H_EXPAND, eid};
use crate::flash::Flash;
use crate::glass;
use crate::review::{Review, app_icon};
use crate::theme::*;
use crate::ui::{TipExt, inner_button, main_button, quiet_button, tag, text_button};
use dv_core::comments::{Message, Side};
use dv_core::follow::{CodeLine, Place};
use dv_core::when::short as age;
use gpui::{
    AnyElement, ClickEvent, Context, Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Pixels,
    Point, SharedString, StatefulInteractiveElement, Styled, StyledImage, TextRun, Window, div, font, img, prelude::FluentBuilder, px,
};
use gpui_component::input::Textarea;
use gpui_component::{Icon, IconName};
use std::collections::HashMap;

/// A card's height until it is measured (before it is first drawn).
pub const GUESS_H: f32 = 140.;
/// The widest a card gets.
const CARD_W: f32 = 760.;
/// A card narrower than this takes the gutter's space too.
const NARROW: f32 = 320.;
/// A folded card narrower than this leaves out who resolved it.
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

/// Width of a message's text in a card `w` wide.
fn message_w(w: f32) -> f32 {
    // Whole, as the text in it is laid out.
    (w - 2. - 2. * 14. - ux(AVATAR) - 10.).floor()
}

/// Where a card goes in its row: from the row's content edge, and its width.
#[derive(Clone, Copy)]
struct Span {
    x: f32,
    w: f32,
}

/// What a card tells about its lines, if they aren't as they were.
fn tag_of(s: &Shown, in_diff: bool) -> Option<&'static str> {
    let many = s.thread.start != s.thread.end;
    match s.at.place {
        None => Some("File removed"),
        Some(_) if !in_diff => Some("Not in the diff"),
        Some(Place::Removed { .. }) => Some(if many { "Lines removed" } else { "Line removed" }),
        Some(Place::Lines { changed: true, .. }) => Some(if many { "Lines changed" } else { "Line changed" }),
        Some(Place::Lines { .. }) => None,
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
    tag(number, FG_MUTED, NUMBER_BG).font_family(MONO_FONT).font_weight(FontWeight::SEMIBOLD)
}

/// About how wide a tag saying `says` is: a little more, rather than less.
fn tag_w(says: &str, mono: bool) -> f32 {
    says.chars().count() as f32 * ux(if mono { 7.2 } else { 6.6 }) + 10.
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

/// Lines of code in a card, the commented ones marked: numbers in `number_w`, then `gap`.
fn snippet(lines: &[CodeLine], number_w: f32, gap: f32) -> gpui::Div {
    let m = metrics();
    div().flex_none().py(px(SNIPPET_PAD)).bg(c(WINDOW_BG)).in_code_font().text_size(px(m.code)).whitespace_nowrap().children(lines.iter().map(|l| {
        let (text, _) = crate::diff_pane::expand_tabs(&l.text[..l.text.floor_char_boundary(dv_core::doc::MAX_DISPLAY_BYTES)]);
        div()
            .h(px(m.line_h))
            .flex()
            .items_center()
            .overflow_hidden()
            .when(l.commented, |d| d.bg(ca(COMMENTED_BG)))
            .child(div().w(px(number_w)).flex_none().flex().justify_end().text_color(c(FG_LINE_NO)).child(l.no.to_string()))
            .child(div().min_w_0().ml(px(gap)).overflow_hidden().text_color(c(if l.commented { FG_CODE } else { FG_MUTED })).child(text.into_owned()))
    }))
}

/// How many digits the numbers of `lines` have at most.
fn digits(lines: &[CodeLine]) -> f32 {
    lines.iter().map(|l| l.no.max(1).ilog10() + 1).max().unwrap_or(1) as f32
}

fn snippet_h(lines: &[CodeLine]) -> f32 {
    lines.len() as f32 * metrics().line_h + 2. * SNIPPET_PAD
}

/// The lines a card shows: what was commented on when that changed, or the lines themselves
/// when the diff doesn't show them.
fn snippet_lines(s: &Shown, off: bool, in_diff: bool) -> &[CodeLine] {
    if tag_of(s, in_diff).is_some() {
        &s.at.written
    } else if off {
        &s.at.now
    } else {
        &[]
    }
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
        let focused = self.comments.drafts.iter().find(|d| d.input.read(cx).focus_handle(cx).is_focused(window)).map(|d| d.id);
        self.comments.focused = focused;
        let key = |r: &Review| (r.comments.serial, r.area_w.to_bits(), metrics(), r.split);
        if self.area_w > 0. && self.comments.measured != Some(key(self)) {
            let mut heights = HashMap::new();
            for s in &self.comments.slots {
                let file = self.doc.as_ref().map(|d| d.rows[s.row as usize].file as usize);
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
            self.follow_mentions(cx);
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
            CardId::Thread(id) => self.comments.thread(id).map_or(0., |s| self.thread_h(s, at.w, true, window, cx)),
        }
    }

    fn thread_h(&self, s: &Shown, w: f32, in_diff: bool, window: &Window, cx: &Context<Self>) -> f32 {
        if !self.comments.expanded(s) {
            return ux(FOLDED_H) + 2. * ux(FOLDED_MARGIN);
        }
        let off = self.comments.off_lines.contains(&CardId::Thread(s.thread.id));
        let lines = if in_diff { snippet_lines(s, off, true) } else { &[] };
        let mut h = 2. + 2. * ux(MARGIN);
        if has_head(s, in_diff) {
            h += ux(HEAD_H);
        }
        if !lines.is_empty() {
            h += snippet_h(lines);
        }
        if earlier(&s.thread.messages) > 0 {
            h += ux(EARLIER_H);
        }
        let shown = &s.thread.messages[self.comments.first_shown(&s.thread)..];
        h += shown.iter().map(|m| self.message_h(s.thread.id, m, w, window, cx)).sum::<f32>();
        h + self.thread_foot_h(s.thread.id, w, window, cx)
    }

    /// What is under a comment's messages: the answer being written, and the buttons.
    fn thread_foot_h(&self, thread: u32, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        ux(FOOT_H) + self.comments.reply_to(thread).map_or(0., |d| self.field_h(d, w, window, cx) + FIELD_MARGIN)
    }

    fn message_h(&self, thread: u32, m: &Message, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        let frame = 2. * ux(MESSAGE_PAD) + ux(TEXT_H);
        if let Some(d) = self.comments.edit_of(thread, m.id) {
            return frame + 4. + self.field_rows_h(d, message_w(w), window, cx) + ux(EDIT_BUTTONS_H);
        }
        frame + crate::markdown::read(&m.text).height(message_w(w), window.text_system())
    }

    fn composer_h(&self, d: &Draft, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        2. + FIELD_MARGIN + self.field_h(d, w, window, cx) + ux(FOOT_H)
    }

    /// Height of a draft's field in a card `w` wide.
    fn field_h(&self, d: &Draft, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        self.field_rows_h(d, w - 2. - 2. * FIELD_MARGIN, window, cx)
    }

    /// Height of a draft's field `w` wide: it grows with its text.
    fn field_rows_h(&self, d: &Draft, w: f32, window: &Window, cx: &Context<Self>) -> f32 {
        let text = d.input.read(cx).value();
        let run = TextRun { len: text.len(), font: font(UI_FONT), color: c(FG), background_color: None, underline: None, strikethrough: None };
        // The caret needs a little room at the end of a row.
        let rows = text_rows(text, &[run], w - 2. - 2. * FIELD_PAD_X - 4., tx(13.), window);
        let h = rows.clamp(FIELD_ROWS.0, FIELD_ROWS.1) as f32 * ux(TEXT_H) + 2. * FIELD_PAD_Y + 2.;
        self.comments.fields.borrow_mut().insert(d.id, h);
        h
    }

    /// Height of a card after the diff, with the gap above it.
    fn end_card_h(&self, card: CardId, window: &Window, cx: &Context<Self>) -> f32 {
        let at = self.card_span(None, Side::New);
        let head = CARD_GAP + metrics().file_h + 2. + CARD_FOOT;
        match card {
            CardId::Draft(id) => self.comments.draft(id).map_or(0., |d| head + self.composer_h(d, at.w, window, cx) + 2. * ux(MARGIN)),
            CardId::Thread(id) => self.comments.thread(id).map_or(0., |s| {
                let code = if self.comments.expanded(s) { snippet_h(&s.at.written) } else { 0. };
                head + code + self.thread_h(s, at.w, false, window, cx)
            }),
        }
    }

    // ---- scrolling -------------------------------------------------------------------

    /// Height of the cards after the diff, where they are shown.
    pub fn end_height(&self) -> f32 {
        let last = self.doc.as_ref().and_then(|d| d.order.last()).map(|&f| f as usize);
        if self.comments.end.is_empty() || self.one_file && last.is_some_and(|f| f != self.view_file) { 0. } else { self.hidden_message_h() + self.comments.end_h }
    }

    /// With every file hidden, the message comes before the cards in the same scroll area.
    pub fn hidden_message_h(&self) -> f32 {
        if self.doc.as_ref().is_some_and(|d| d.order.is_empty() && !d.diff.files.is_empty()) { ux(120.) } else { 0. }
    }

    /// Where the cards under row `ix` start: over the strip and the foot the row may have.
    fn slot_top(&self, ix: usize, h: f32) -> f32 {
        let Some(doc) = &self.doc else { return 0. };
        let trailing = if self.trailing.binary_search(&(ix as u32)).is_ok() { H_EXPAND } else { 0. };
        let foot = if crate::diff_pane::ends_card(doc, ix) { CARD_FOOT } else { 0. };
        self.layout.top(ix) + self.layout.height(ix) - foot - trailing - h
    }

    /// Where a card is in the diff's content (without the space around it), and its height.
    pub fn card_top(&self, card: CardId) -> Option<(f32, f32)> {
        let c = &self.comments;
        let h = |card: &CardId| c.heights.get(card).copied().unwrap_or(GUESS_H);
        let after = |cards: &[CardId]| cards.iter().position(|&x| x == card).map(|i| cards[..i].iter().map(h).sum::<f32>());
        if let Some((s, y)) = c.slots.iter().find_map(|s| Some((s, after(&s.cards)?))) {
            return Some((self.slot_top(s.row as usize, s.h) + y + ux(FOLDED_MARGIN), h(&card) - 2. * ux(FOLDED_MARGIN)));
        }
        after(&c.end).map(|y| (self.layout.total() + self.hidden_message_h() + y + CARD_GAP, h(&card) - CARD_GAP))
    }

    /// Whether comment `id`'s card is on screen, or part of it: once the view is where it goes.
    pub fn comment_in_view(&self, id: u32) -> bool {
        matches!(self.comments.reveal, Some((CardId::Thread(to), _)) if to == id) || self.card_at(id, self.nav_y()).is_some()
    }

    /// Where comment `id`'s card is ([`Self::card_top`]), if part of it is in the view at `y`.
    fn card_at(&self, id: u32, y: f32) -> Option<(f32, f32)> {
        let card = CardId::Thread(id);
        // Those after the diff are drawn with its last file only.
        if self.comments.end.contains(&card) && self.end_height() == 0. {
            return None;
        }
        let hidden = self.one_file
            && self.comments.slots.iter().find(|s| s.cards.contains(&card)).zip(self.doc.as_ref()).is_some_and(|(s, d)| d.rows[s.row as usize].file as usize != self.view_file);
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
        let after_diff = self.comments.end.contains(&card);
        let w = self.card_w(s);
        // From its end up: its margin, border and foot, then each message.
        let mut end = top + h + if after_diff { -CARD_FOOT } else { ux(FOLDED_MARGIN) } - 1. - ux(MARGIN) - self.thread_foot_h(thread, w, window, cx);
        let mut spans: Vec<(u32, f32, f32)> = s
            .thread
            .messages
            .iter()
            .rev()
            .map(|m| {
                let h = self.message_h(thread, m, w, window, cx);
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
                let h = |m: &Message| self.message_h(thread, m, w, window, cx);
                let under = messages[i + 1..].iter().map(h).sum::<f32>();
                if with_foot && i + 1 == messages.len() { (0., h(&messages[i]) + foot) } else { (foot + under, h(&messages[i])) }
            }
        };
        let after_diff = self.comments.end.contains(&card);
        Some((under + 1. + ux(MARGIN) + if after_diff { CARD_FOOT } else { 0. }, h))
    }

    /// Scrolls so that `card` is in view; whether it is in the diff.
    fn reveal_card(&mut self, card: CardId, how: Reveal, window: &Window, cx: &Context<Self>) -> bool {
        // In one-file mode, its file; after the diff, the last one.
        let row = self.comments.slots.iter().find(|s| s.cards.contains(&card)).map(|s| s.row as usize);
        if let Some(row) = row {
            self.show_file_of_row(row);
        } else if self.one_file
            && self.comments.end.contains(&card)
            && let Some(last) = self.doc.as_ref().and_then(|d| d.order.last()).map(|&f| f as usize)
            && last != self.view_file
        {
            self.view_file = last;
            self.rows_changed();
        }
        let Some((mut top, mut h)) = self.card_top(card) else { return false };
        let card_top = top;
        let (y, view) = (self.nav_y(), self.viewport_height());
        let head = self.head_h();
        let writing = matches!(how, Reveal::Writing(_));
        let clear = if how == Reveal::Nearest { 0. } else { 10. };
        if let Some((under, part)) = self.part_of(card, how, window, cx) {
            let end = top + h + if row.is_some() { ux(FOLDED_MARGIN) } else { 0. };
            (top, h) = (end - under - part, part);
        }
        if let Reveal::Go(message) = how
            && let CardId::Thread(thread) = card
        {
            self.flash = Some(Flash::message(thread, message));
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
        let fits = |y: f32| top >= y + self.header_cover_at(y) && top + h + clear <= y + view;
        // With the lines it is about, a third down, or higher if its end needs the room.
        let third = (view - head) / 3.;
        let with_lines = if matches!(how, Reveal::Go(_)) {
            let line = self.comments.first_rows.get(&card).map_or(card_top, |&r| self.layout.top(r as usize).max(card_top - view / 3.));
            let at_top = self.scroll_for_top(line - 10.);
            let to = self.scroll_for_top(line - third).max(top + h + clear - view);
            (to <= at_top).then_some((at_top, to))
        } else {
            None
        };
        if fits(y) && with_lines.is_none_or(|(at_top, _)| y <= at_top) {
            return true;
        }
        match how {
            Reveal::Nearest | Reveal::Writing(_) => {
                let foot = 10.;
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
                self.glide_to(with_lines.map_or_else(alone, |(_, to)| to));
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
                    CardId::Thread(id) => self.thread_card(self.comments.thread(id)?, at, h, true, cx),
                    CardId::Draft(id) => self.composer_card(self.comments.draft(id)?, at, h, cx),
                })
            })
            .collect()
    }

    /// The cards of files that aren't in the diff.
    pub fn render_end_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let at = self.card_span(None, Side::New);
        let cards = self.comments.end.clone();
        cards
            .iter()
            .filter_map(|&card| {
                let h = self.comments.heights.get(&card).copied()?;
                let (path, tag, commit, body, code) = match card {
                    CardId::Thread(id) => {
                        let s = self.comments.thread(id)?;
                        let code = if self.comments.expanded(s) { s.at.written.as_slice() } else { &[] };
                        let card_h = h - CARD_GAP - metrics().file_h - 2. - CARD_FOOT - if code.is_empty() { 0. } else { snippet_h(code) };
                        (s.at.path.clone(), tag_of(s, false), s.thread.commit.clone(), self.thread_card(s, at, card_h, false, cx), code)
                    }
                    CardId::Draft(id) => {
                        let d = self.comments.draft(id)?;
                        let DraftOn::New { at: located, .. } = d.on() else { return None };
                        let card_h = h - CARD_GAP - metrics().file_h - 2. - CARD_FOOT;
                        (located.path.clone(), None, String::new(), self.composer_card(d, at, card_h, cx), &[] as &[CodeLine])
                    }
                };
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
                    .children(tag.map(tag_pill))
                    .child(div().flex_1())
                    .when(!commit.is_empty(), |d| d.child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(on_commit(&commit))));
                Some(
                    div()
                        .h(px(h - CARD_GAP))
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
                        .when(!code.is_empty(), |d| d.child(snippet(code, self.numbers_w() - 8., metrics().sign_w + 8.)))
                        .child(body)
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// A comment `h` high with the space around it. Not `in_diff`: its file's header, over it,
    /// tells what became of it.
    fn thread_card(&self, s: &Shown, at: Span, h: f32, in_diff: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = &s.thread;
        let id = t.id;
        let off = self.comments.off_lines.contains(&CardId::Thread(id));
        let tag = tag_of(s, in_diff).filter(|_| in_diff);
        let name = if in_diff { "comment" } else { "comment-end" };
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
                .child(if t.is_open() { app_icon("message-square").size(px(ux(15.))).flex_none().text_color(c(NOTE_COUNT)) } else { check() })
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
        let lines = if in_diff { snippet_lines(s, off, true) } else { &[] };
        let line = |d: gpui::Div| d.border_color(ca(HAIRLINE)).border_b_1();
        let mut card = card_box(eid(name, id as usize), at, margin, h - 2. * margin).map(held).debug_selector(move || format!("comment-{id}")).flex().flex_col();
        if has_head(s, in_diff) {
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
                            .when(tag.is_some(), |d| d.child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(on_commit(&t.commit))))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(FILE_HEADER_HOVER)))
                            .child(Icon::new(IconName::ChevronDown).size(px(14.)).flex_none().text_color(c(FG_DIM)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_comment(id, window, cx))),
                    ),
            );
        }
        if !lines.is_empty() {
            card = card.child(snippet(lines, (14. + digits(lines) * metrics().char_w).max(32.), 12.));
        }
        let (earlier, first) = (earlier(&t.messages), self.comments.first_shown(t));
        let headless = !has_head(s, in_diff);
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
            card = card.child(self.message(s, i, m, i > first || earlier > 0 || !lines.is_empty(), room, cx));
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
        let at_lines = match (start == end, off || !in_diff) {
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
                .child(div().flex_none().border_t_1().border_color(ca(HAIRLINE)).pt(px(FIELD_MARGIN - 1.)).px(px(FIELD_MARGIN)).child(self.field(d, at.w - 2. - 2. * FIELD_MARGIN, cx)))
                .child(foot.child(number).child(div().flex_1()).children(self.draft_buttons(d, "Reply", cx))),
            None => {
                let open = t.is_open();
                let toggle = text_button(eid("comment-toggle", id as usize), if open { "Resolve" } else { "Reopen" })
                    .debug_selector(move || format!("comment-toggle-{id}"))
                    .tip_keys(if open { "Resolve" } else { "Reopen" }, Some("⇧C"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| if open { this.resolve_comment(id, cx) } else { this.reopen_comment(id, cx) }));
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

    /// The `i`th message, with a `line` over it and `room` left at the end of its first line.
    fn message(&self, s: &Shown, i: usize, m: &Message, line: bool, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let (thread, message) = (s.thread.id, m.id);
        let edit = self.comments.edit_of(thread, message);
        let group = SharedString::from(format!("message-{thread}-{message}"));
        let key = thread as usize * 1000 + message as usize;
        let asked = self.comments.confirm_delete == Some((thread, message));
        let replies = s.thread.messages.len() - 1;
        let small = |id: &'static str, icon: &str| {
            inner_button(eid(id, key), app_icon(icon)).debug_selector(move || format!("{id}-{thread}-{message}"))
        };
        // The user's own, shown with the pointer on it.
        let actions = (m.agent.is_none() && edit.is_none()).then(|| {
            let delete = cx.listener(move |this, _: &ClickEvent, _, cx| this.delete_message(thread, message, cx));
            let row = div().flex_none().flex().items_center().gap(px(2.));
            if asked {
                // The first message takes the replies with it.
                let label = if i == 0 && replies > 0 { "Delete with replies" } else { "Delete" };
                return row.child(
                    div()
                        .id(eid("message-delete-now", key))
                        .debug_selector(move || format!("message-delete-now-{thread}-{message}"))
                        .h(px(ux(20.)))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .border_1()
                        .border_color(ca(ERROR_BORDER))
                        .text_size(tx(SECONDARY))
                        .text_color(c(ERROR_FG))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER_STRONG)))
                        .child(label)
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.comments.confirm_delete = None;
                            cx.notify();
                        }))
                        .on_click(delete),
                );
            }
            row.invisible()
                .group_hover(group.clone(), |s| s.visible())
                .child(small("message-edit", "pencil").tip("Edit").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.edit_message(thread, message, window, cx))))
                .child(small("message-delete", "trash").tip("Delete").on_click(delete))
        });
        let pictured = m.agent.as_deref().is_some_and(|name| crate::agents::avatar(name, cx).is_some());
        let avatar = avatar(m.agent.as_deref(), ux(AVATAR), cx).when(pictured, |d| d.debug_selector(move || format!("avatar-{thread}-{message}")));
        let edited = if m.edited.is_some() { " · edited" } else { "" };
        let body = match edit {
            Some(d) => {
                let w = message_w(self.card_w(s));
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
                read.view(key, message_w(self.card_w(s)), &crate::markdown::Leads { files: std::rc::Rc::new(files), go: std::rc::Rc::new(go) }, text)
            })),
        };
        div()
            .group(group)
            .debug_selector(move || format!("message-{thread}-{message}"))
            .relative()
            .flex_none()
            .flex()
            .gap(px(10.))
            .px(px(14.))
            .pt(px(ux(MESSAGE_PAD) - if line { 1. } else { 0. }))
            .pb(px(ux(MESSAGE_PAD)))
            .when(line, |d| d.border_t_1().border_color(ca(HAIRLINE)))
            .children(self.flash.as_ref().and_then(|f| f.around_message(thread, message)))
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
        let file = self.comments.slots.iter().find(|x| x.cards.contains(&card)).and_then(|x| Some(self.doc.as_ref()?.rows[x.row as usize].file as usize));
        self.card_span(file, s.thread.side).w
    }

    /// A comment being written.
    fn composer_card(&self, d: &Draft, at: Span, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let margin = ux(MARGIN);
        let place = match d.on() {
            DraftOn::New { at, .. } => {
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
    fn field(&self, d: &Draft, w: f32, cx: &mut Context<Self>) -> AnyElement {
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
            .on_action(cx.listener(move |this, _: &gpui_component::input::Escape, window, cx| this.cancel_draft(id, true, window, cx)))
            .child(crate::ui::faint_placeholder(&d.input))
            // What is sent is what was typed: not typed on while it is on its way.
            .child(Textarea::new(&d.input).appearance(false).readonly(d.saving).h(px(h - 2.)).text_size(tx(TEXT)).line_height(px(ux(TEXT_H))))
            .into_any_element()
    }

    /// Cancel and `save`.
    fn draft_buttons(&self, d: &Draft, save: &'static str, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let id = d.id;
        let off = d.saving || d.input.read(cx).value().trim().is_empty();
        [
            quiet_button(eid("draft-cancel", id as usize), "Cancel")
                .debug_selector(|| "draft-cancel".into())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.cancel_draft(id, false, window, cx)))
                .into_any_element(),
            main_button(eid("draft-save", id as usize), save, !off)
                .debug_selector(|| "draft-save".into())
                .child(div().text_size(tx(SMALL)).opacity(0.75).child("⌘↩"))
                .when(!off, |d| {
                    d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.save_draft(id, cx);
                        window.focus(&this.diff_focus, cx);
                    }))
                })
                .into_any_element(),
        ]
    }
}

/// Whether a card has a line over its messages: who resolved it, or what happened to its
/// lines.
fn has_head(s: &Shown, in_diff: bool) -> bool {
    !s.thread.is_open() || in_diff && tag_of(s, true).is_some()
}

fn on_commit(sha: &str) -> String {
    format!("written on {}", crate::commits_view::short(sha))
}

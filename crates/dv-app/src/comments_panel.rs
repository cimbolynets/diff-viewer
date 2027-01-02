//! The Comments tab of the side panel: a search field over the branch's comments, each on a
//! card of its own: the open ones first, then the resolved ones, the latest first. Those that the
//! diff doesn't have are faded, and open here (`elsewhere.rs`).

use crate::comment_cards::{avatar, delete_pill, lines_of, number_tag, tag_pill, text_rows};
use crate::markdown::read;
use crate::comments::{Reveal, Shown};
use crate::commits_view::Panel;
use crate::diff_pane::eid;
use crate::file_filter::focus_whole;
use crate::glass;
use crate::menus::menu_on;
use crate::review::{MenuTarget, Review, app_icon, kbd};
use crate::side_panel::{clear_button, search_field};
use crate::theme::*;
use crate::vlist::Layout;
use crate::ui::{PANEL_GAP, PANEL_INSET, SMALL_ICON, note, tag};
use dv_core::comments::{Message, Side};
use dv_core::follow::Place;
use dv_core::search::{SearchOptions, matcher};
use dv_core::when::short;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, Window, div, font, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::{Icon, IconName};
use std::ops::Range;

// Heights, at an interface font of 13 px.
const H_SECTION: f32 = 32.;
/// Under the field that searches them: a section has some room over its text.
const UNDER_SEARCH: f32 = 4.;
pub(crate) const H_HEAD: f32 = 18.;
const H_TEXT: f32 = 18.;
const H_REPLY: f32 = 18.;
/// Between a comment and its answers: the line that unfolds them, or just a line.
const H_FOLD: f32 = 20.;
const H_LINE: f32 = 10.;
/// The picture of an agent before what it said, and the space after it.
const AVATAR: f32 = 16.;
const AVATAR_GAP: f32 = 6.;
/// Inside a card, above and below; between its parts; and between cards.
pub(crate) const PAD_Y: f32 = 7.;
const PART_GAP: f32 = 3.;
pub(crate) const CARD_GAP: f32 = 6.;
pub(crate) const PAD_X: f32 = 10.;
/// Beside the rows of a card, in their fill.
const ROW_PAD: f32 = 5.;
/// Rows of text an open comment shows at most.
const MAX_ROWS: usize = 2;
/// How much of a comment that the diff doesn't have shows, until it is pointed at.
const FADED: f32 = 0.66;
/// The most of a message that is laid out: more than fits in the widest panel.
const PREVIEW_BYTES: usize = 600;
/// Chars kept before a match that is too far in to be seen otherwise.
const BEFORE_HIT: usize = 12;
/// Chars sure to be seen in [`MAX_ROWS`] rows, and in one.
const ROOM: usize = 48;
/// The same beside an agent's picture.
const ROOM_BESIDE: usize = 40;
const ROOM_ROW: usize = 22;

type Text = (SharedString, Vec<TextRun>);
/// Where what is searched for is in a text.
type Hits<'a> = &'a dyn Fn(&str) -> Vec<Range<usize>>;

pub(crate) struct Card<'a> {
    pub(crate) s: &'a Shown,
    name: Text,
    /// ":12", or ":12–15".
    lines: Text,
    pub(crate) number: Text,
    text: Text,
    rows: usize,
    /// The answers listed under it: all of them, or the last one (the one found, in a search).
    replies: Vec<(&'a Message, Text)>,
    whole: bool,
    /// What the line over the answers says it unfolds, if it does.
    fold: Option<SharedString>,
    /// The message a click on the card goes to.
    to: u32,
}

/// A row of the list: over a section, or a comment (`at` in what is shown) and the message a click
/// on it goes to.
enum Row {
    Section { open: bool, n: usize, unfolded: bool },
    Card { at: usize, whole: bool, to: u32 },
}

/// What the list's rows depend on: the comments and how they are listed, the search, the room for
/// their text, and the sizes.
/// What the list was made for: the comments, what is searched, the width, the sizes, whether the
/// oldest come first, and what those opened in it show, if any is.
type ListedFor = (u64, String, u32, Metrics, bool, Option<u64>);

/// The comments listed and where; laid out again only when what that depends on changes, and of
/// them only the cards in view are made.
pub struct Listed {
    of: ListedFor,
    rows: Vec<Row>,
    layout: Layout,
}

impl Card<'_> {
    /// The file and the lines it is on.
    pub(crate) fn place(&self) -> gpui::Div {
        let id = self.s.thread.id;
        div()
            .min_w_0()
            .flex()
            .overflow_hidden()
            // Cut to its space as measured in the element's own weight.
            .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(self.name.1[0].font.weight).child(styled(&self.name)))
            .child(div().flex_none().debug_selector(move || format!("comment-lines-{id}")).child(styled(&self.lines)))
    }

    fn height(&self) -> f32 {
        let line = match &self.fold {
            Some(_) => snap(PART_GAP) + ux(H_FOLD),
            None if self.replies.is_empty() => 0.,
            None => snap(H_LINE),
        };
        2. * (hairline_w() + snap(PAD_Y)) + ux(H_HEAD) + snap(PART_GAP) + self.rows as f32 * ux(H_TEXT) + line + self.replies.len() as f32 * (ux(H_REPLY) + snap(PART_GAP))
    }
}

/// A small comment icon with how many comments are open, if any, in a round box; while some, open
/// or resolved, have answers not seen yet (`new`), the counter of those in its place.
pub fn comment_count(name: String, open: usize, new: usize, room: usize) -> gpui::Div {
    if new > 0 {
        return crate::ui::count_box(name, true, new.to_string(), true, room);
    }
    crate::ui::count_box(name, true, if open > 0 { open.to_string() } else { String::new() }, false, room).text_color(c(NOTE_COUNT))
}

/// `range` of a text's `runs`, with `marks` in it highlighted.
fn clip(runs: &[TextRun], range: Range<usize>, marks: &[Range<usize>]) -> Vec<TextRun> {
    let mut out = Vec::new();
    let mut at = 0;
    for run in runs {
        let (mut s, e) = (at.max(range.start), (at + run.len).min(range.end));
        at += run.len;
        while s < e {
            let (to, hit) = match marks.iter().find(|m| m.end > s) {
                Some(m) if m.start <= s => (m.end.min(e), true),
                Some(m) => (m.start.min(e), false),
                None => (e, false),
            };
            let mut part = TextRun { len: to - s, ..run.clone() };
            if hit {
                (part.color, part.background_color) = (c(MATCH_CURRENT_FG), Some(c(RESULT_MATCH_BG)));
            }
            out.push(part);
            s = to;
        }
    }
    out
}

/// The start of a message on one line, or the part around its first match when that is more
/// than `room` chars in.
fn preview(message: &str, color: Hsla, hits: Hits, room: usize) -> Text {
    let (text, code) = read(message).line();
    let run = |len: usize, code: bool| TextRun { len, font: font(ui_font()), color, background_color: code.then(|| ca(CODE_SPAN_BG)), underline: None, strikethrough: None };
    // Code is told by its background alone: text is cut to its space as if it were all in one font.
    let mut runs = Vec::new();
    let mut at = 0;
    for r in code {
        runs.extend([run(r.start - at, false), run(r.len(), true)]);
        at = r.end;
    }
    runs.push(run(text.len() - at, false));
    runs.retain(|r| r.len > 0);
    let marks = hits(&text);
    let from = match marks.first() {
        Some(m) if text[..m.end].chars().count() > room => text[..m.start].char_indices().rev().nth(BEFORE_HIT - 1).map_or(0, |(i, _)| i),
        _ => 0,
    };
    let to = text.floor_char_boundary(from + PREVIEW_BYTES);
    let mut shown = clip(&runs, from..to, &marks);
    let cut = if from > 0 { "…" } else { "" };
    if let Some(first) = runs.first().filter(|_| from > 0) {
        shown.insert(0, TextRun { len: cut.len(), background_color: None, ..first.clone() });
    }
    (format!("{cut}{}", &text[from..to]).into(), shown)
}

/// A comment as it is listed, with all its answers if `whole`; none if it has none of the `hits`
/// asked for. `new`: its first answer not seen yet, if it has one.
fn card<'a>(s: &'a Shown, whole: bool, new: Option<u32>, hits: Option<Hits>, width: f32, window: &Window) -> Option<Card<'a>> {
    let t = &s.thread;
    let open = t.is_open();
    let hits_in: Hits = hits.unwrap_or(&|_| Vec::new());
    let (start, end) = lines_of(s);
    let path = &s.at.path;
    let name = path.rfind('/').map_or(0, |i| i + 1);
    let place = if start == end { format!("{path}:{start}") } else { format!("{path}:{start}–{end}") };
    let number = format!("#{}", t.id);
    let (place_hits, number_hits) = (hits_in(&place), hits_in(&number));
    // The message looked for: the latest one.
    let found = hits.and_then(|hits| t.messages.iter().rev().find(|m| !hits(&read(&m.text).line().0).is_empty()));
    if hits.is_some() && found.is_none() && place_hits.is_empty() && number_hits.is_empty() {
        return None;
    }
    let last = &t.messages[t.messages.len() - 1];
    let answers = &t.messages[1..];
    let one = found.filter(|m| m.id != t.messages[0].id).or(answers.last().filter(|_| open));
    let fold = match (answers.len() - usize::from(one.is_some()), one) {
        (0, _) => None,
        (1, None) => Some("1 answer".into()),
        (n, None) => Some(format!("{n} answers").into()),
        (n, Some(m)) if m.id == last.id => Some(format!("{n} earlier").into()),
        (n, Some(_)) => Some(format!("{n} more").into()),
    };
    let run = |len: usize, weight: FontWeight, color: Tone| TextRun {
        len,
        font: gpui::Font { weight, ..font(ui_font()) },
        color: c(color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let (weight, fg, accent, text) = if open { (FontWeight::SEMIBOLD, FG, NOTE_COUNT, FG_MUTED) } else { (FontWeight::MEDIUM, FG_DIM, FG_DIM, FG_DIM) };
    let runs = [run(path.len(), weight, fg), run(place.len() - path.len(), weight, accent)];
    let part = |r: Range<usize>| (SharedString::from(place[r.clone()].to_owned()), clip(&runs, r, &place_hits));
    let (room, width) = if t.begun_by().is_some() { (ROOM_BESIDE, width - ux(AVATAR) - AVATAR_GAP) } else { (ROOM, width) };
    let text = preview(&t.messages[0].text, c(text), hits_in, if open { room } else { ROOM_ROW });
    Some(Card {
        s,
        name: part(name..path.len()),
        lines: part(path.len()..place.len()),
        number: (number.clone().into(), clip(&[TextRun { font: gpui::Font { weight: FontWeight::SEMIBOLD, ..font(mono_font()) }, ..run(number.len(), FontWeight::SEMIBOLD, if open { FG_MUTED } else { FG_DIM }) }], 0..number.len(), &number_hits)),
        rows: if open { text_rows(text.0.clone(), &text.1, width, tx(TEXT), window).clamp(1, MAX_ROWS) } else { 1 },
        text,
        replies: if whole { answers } else { one.map_or(&[][..], std::slice::from_ref) }
            .iter()
            .map(|m| (m, preview(&m.text, c(FG_DIM), hits_in, ROOM_ROW)))
            .collect(),
        whole,
        fold,
        // The message looked for, else where it is to be read from, else its end.
        to: found.map(|m| m.id).or(new).unwrap_or(last.id),
    })
}

pub(crate) fn styled((text, runs): &Text) -> StyledText {
    StyledText::new(text.clone()).with_runs(runs.clone())
}

fn hairline() -> gpui::Div {
    div().h(px(1.)).w_full().bg(ca(HAIRLINE))
}

/// What is searched for, as found in a text.
fn finder(query: &str) -> impl Fn(&str) -> Vec<Range<usize>> {
    let re = matcher(query.trim(), SearchOptions::default()).ok().flatten();
    move |text: &str| re.as_ref().map_or(Vec::new(), |re| re.find_iter(text).map(|m| m.range()).collect())
}

/// The room for a listed comment's text: the panel's border and the list's margins, then the card's.
pub(crate) fn text_width(cx: &gpui::App) -> f32 {
    crate::ui::panels(cx).side_w - glass::GAP - 2. - 2. * PANEL_INSET - 2. - 2. * PAD_X
}

/// When a comment was last answered, or resolved: the time on its card.
pub(crate) fn last_said(t: &dv_core::comments::Thread) -> i64 {
    t.resolved.as_ref().map_or_else(|| t.messages.last().map_or(0, |m| m.time), |r| r.time)
}

/// The open comments and the resolved ones (as places among `threads`), each by the time on their
/// cards, or where they are held: the newest first, unless `oldest`.
fn listing_order<'a>(threads: impl Iterator<Item = &'a dv_core::comments::Thread>, held: impl Fn(u32) -> Option<(bool, i64)>, oldest: bool) -> (Vec<usize>, Vec<usize>) {
    let mut keyed: Vec<(bool, (i64, u32), usize)> = threads
        .enumerate()
        .map(|(i, t)| {
            let (open, when) = held(t.id).unwrap_or_else(|| (t.is_open(), last_said(t)));
            (open, (when, t.id), i)
        })
        .collect();
    keyed.sort_by_key(|&(_, when, _)| when);
    if !oldest {
        keyed.reverse();
    }
    let (open, resolved): (Vec<_>, Vec<_>) = keyed.into_iter().partition(|&(open, ..)| open);
    let places = |v: Vec<(bool, (i64, u32), usize)>| v.into_iter().map(|(.., i)| i).collect();
    (places(open), places(resolved))
}

impl crate::comments::Comments {
    /// The open comments and the resolved ones, as places among those shown, in the order of the
    /// list. One opened there stays where it is while it is answered, or resolved.
    pub(crate) fn in_order(&self, oldest: bool) -> (Vec<usize>, Vec<usize>) {
        listing_order(self.shown.iter().map(|s| &s.thread), |id| self.held_at(id), oldest)
    }

    /// Where comment `id`, opened in the list, stays: its section and time.
    fn held_at(&self, id: u32) -> Option<(bool, i64)> {
        self.opened_here.get(&id).copied().filter(|_| self.away.contains(&id))
    }

    /// Whether `t` is listed among the open comments.
    pub(crate) fn listed_open(&self, t: &dv_core::comments::Thread) -> bool {
        self.held_at(t.id).map_or_else(|| t.is_open(), |(open, _)| open)
    }
}

impl Review {
    /// Where comment `id` is in the list, and how high its card.
    pub(crate) fn listed_at(&self, id: u32) -> Option<(f32, f32)> {
        let Listed { rows, layout, .. } = self.comments.listed.as_ref()?;
        let ix = rows.iter().position(|r| matches!(*r, Row::Card { at, .. } if self.comments.shown.get(at).is_some_and(|s| s.thread.id == id)))?;
        Some((layout.top(ix), layout.height(ix) - snap(CARD_GAP)))
    }

    /// Where the list is scrolled to, and how much of it is in view.
    pub(crate) fn list_view(&self) -> (f32, f32) {
        let y = self.comments.listed.as_ref().map_or(0., |l| crate::side_panel::scrolled_to(&self.side_scroll, &l.layout));
        (y, f32::from(self.side_scroll.bounds().size.height))
    }

    /// Lists the comments, under their sections: those searched for, or all of the unfolded ones.
    fn list_comments(&mut self, window: &Window, cx: &Context<Self>) {
        let width = text_width(cx);
        let oldest = crate::settings::settings(cx).oldest_comments_first;
        let opens = self.comments.away.iter().any(|&id| self.is_opened_here(id));
        let of = (self.comments.list_serial(), self.comments.query.clone(), width.to_bits(), metrics(), oldest, opens.then_some(self.comments.serial));
        if self.comments.listed.as_ref().is_some_and(|l| l.of == of) {
            return;
        }
        let find = finder(&self.comments.query);
        let searching = !self.comments.query.trim().is_empty();
        let hits: Option<Hits> = searching.then_some(&find as Hits);
        let shown = &self.comments.shown;
        let (open, resolved) = self.comments.in_order(oldest);
        let (mut rows, mut heights) = (Vec::new(), Vec::new());
        for (open, section) in [(true, open), (false, resolved)] {
            // What is searched for shows, folded or not.
            let unfolded = hits.is_some() || !self.comments.is_section_folded(open);
            let n = section.len();
            let cards: Vec<(Row, f32)> = if unfolded {
                section.into_iter().filter_map(|at| {
                    let id = shown[at].thread.id;
                    let whole = self.comments.is_listed_whole(id) && !self.comments.away.contains(&id);
                    let card = card(&shown[at], whole, self.first_unseen(id), hits, width, window)?;
                    let h = if self.is_opened_here(id) { self.opened_h(&shown[at], window, cx) } else { card.height() };
                    Some((Row::Card { at, whole, to: card.to }, h + snap(CARD_GAP)))
                }).collect()
            } else {
                Vec::new()
            };
            let n = if unfolded { cards.len() } else { n };
            if n > 0 {
                rows.push(Row::Section { open, n, unfolded });
                heights.push(ux(H_SECTION));
                for (row, h) in cards {
                    rows.push(row);
                    heights.push(h);
                }
            }
        }
        self.comments.listed = Some(Listed { of, rows, layout: Layout::new(heights) });
        #[cfg(feature = "dev-tools")]
        {
            self.comments.lists_made += 1;
        }
    }

    pub fn render_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let show_current = std::mem::take(&mut self.comments.show_current);
        self.list_comments(window, cx);
        if let Some((id, how)) = self.comments.reveal_listed.take() {
            if self.listed_at(id).is_none() && matches!(how, Reveal::Go(_) | Reveal::Writing(_)) && !self.comments.query.is_empty() {
                // Gone to, but not among those searched for.
                self.set_comment_query("", window, cx);
                self.list_comments(window, cx);
            }
            self.comments.reveal_listed = Some((id, how));
        }
        let footer = div()
            .flex()
            .px(px(16.))
            .py(px(9.))
            .border_t_1()
            .border_color(ca(HAIRLINE))
            .text_size(tx(SECONDARY))
            .text_color(c(FG_DIM))
            .child(div().flex().items_center().gap(px(5.)).child(kbd("C")).child("Comment on selection"));
        let field = (!self.comments.shown.is_empty()).then(|| {
            let clear = (!self.comments.query.is_empty())
                .then(|| clear_button("clear-comment-search").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.set_comment_query("", window, cx))));
            div()
                .px(px(PANEL_INSET))
                .pt(px(self.under_head()))
                .pb(px(UNDER_SEARCH))
                .flex()
                .gap(px(PANEL_INSET))
                .child(search_field(&self.comments_input, window, cx).debug_selector(|| "comment-search".into()).children(clear).flex_1().min_w_0())
                // What else there is to do with the list, as beside the files.
                .child(self.render_comment_order(cx))
        });
        let list = self.in_list_room(move |r, window, cx| r.render_comment_list(show_current, window, cx), cx);
        div().flex_1().min_h_0().flex().flex_col().children(field).child(list).child(footer).into_any_element()
    }

    /// `show_current`: the comment gone to last is to be in view.
    fn render_comment_list(&mut self, show_current: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some((id, how)) = self.comments.reveal_listed.take() {
            self.reveal_in_list(id, how, window, cx);
        }
        // A press elsewhere is a no, which isn't heard once its card is out of view.
        if let Some(id) = self.comments.confirm_listed && self.comments.reveal_listed.is_none() {
            let (y, view) = self.list_view();
            if self.listed_at(id).is_none_or(|(top, h)| top + h <= y || top >= y + view) {
                self.comments.confirm_listed = None;
            }
        }
        let writing = self.written_listed(window, cx);
        if writing.is_some_and(|id| self.listed_at(id).is_none()) {
            // Folded away, with what is written in it.
            cx.defer_in(window, |this, window, cx| this.keys_to_diff(window, cx));
        }
        let Some(Listed { rows, layout, .. }) = self.comments.listed.as_ref() else { return div().into_any_element() };
        if rows.is_empty() {
            let none = match (self.comments.placed, self.comments.shown.is_empty()) {
                (false, _) if self.comments_are_coming() => crate::ui::busy_note("comments-loading", "Loading…"),
                (false, _) => note(""),
                (_, true) => note("No comments"),
                _ => note("No matches"),
            };
            // As far under what is over it as in the other lists.
            let over = if self.comments.shown.is_empty() { self.under_head() } else { PANEL_GAP - UNDER_SEARCH };
            none.mt(px(over)).flex_1().min_h_0().into_any_element()
        } else {
            let shown = &self.comments.shown;
            let current = rows.iter().position(|r| matches!(*r, Row::Card { at, .. } if self.comments.current == Some(shown[at].thread.id)));
            if let Some(ix) = current.filter(|_| show_current) {
                let (top, bottom) = (layout.top(ix) - CARD_GAP, layout.top(ix) + layout.height(ix));
                let (y, view) = (f32::from(-self.side_scroll.offset().y), f32::from(self.side_scroll.bounds().size.height));
                self.side_scroll.set_offset(gpui::point(px(0.), px(-y.max(bottom - view).min(top).max(0.))));
            }
            // The cards in view, as they were measured.
            let find = finder(&self.comments.query);
            let hits: Option<Hits> = (!self.comments.query.trim().is_empty()).then_some(&find as Hits);
            let (width, window) = (text_width(cx), &*window);
            let y = self.list_view().0;
            let row = |ix: usize| match rows[ix] {
                Row::Section { open, n, unfolded } => self.comment_section(open, n, unfolded, cx),
                Row::Card { at, whole, .. } => match card(&shown[at], whole, self.first_unseen(shown[at].thread.id), hits, width, window) {
                    Some(card) if self.is_opened_here(card.s.thread.id) => self.opened_row(&card, layout.height(ix) - snap(CARD_GAP), y - layout.top(ix) - hairline_w(), window, cx),
                    Some(card) => self.comment_row(&card, cx),
                    None => div().into_any_element(),
                },
            };
            // The one typed in is there wherever the list is scrolled to: else the keys would go nowhere.
            let typed_in = writing.and_then(|id| rows.iter().position(|r| matches!(*r, Row::Card { at, .. } if shown[at].thread.id == id)));
            self.with_list_menu(self.side_list_keeping(layout, row, typed_in, window, cx), cx).into_any_element()
        }
    }

    /// Which come first: a menu under a button where the funnel is beside the files, its arrow
    /// as they are sorted.
    fn render_comment_order(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let oldest = crate::settings::settings(cx).oldest_comments_first;
        let icon = if oldest { "arrow-down-narrow-wide" } else { "arrow-down-wide-narrow" };
        let button = crate::ui::icon_button("comment-order", app_icon(icon)).debug_selector(|| "comment-order".into());
        crate::ui::MenuButton::new(button, "Sort").dropdown_menu_with_anchor(gpui::Anchor::TopRight, |menu, _, cx| {
            let oldest = crate::settings::settings(cx).oldest_comments_first;
            let choice = |label: &'static str, first: bool| {
                PopupMenuItem::new(label).checked(oldest == first).on_click(move |_, _, cx| crate::settings::update(cx, |s| s.oldest_comments_first = first))
            };
            menu.item(choice("Newest first", false)).item(choice("Oldest first", true))
        })
    }

    /// The line over a section: folds it, unless it lists what is searched for.
    fn comment_section(&self, open: bool, n: usize, unfolded: bool, cx: &Context<Self>) -> AnyElement {
        let (name, label, icon, tint, fg) =
            if open { ("comments-open", "Open", "message-square", NOTE_COUNT, FG_ACTIVE) } else { ("comments-resolved", "Resolved", "circle-check", RESOLVED, RESOLVED_FG) };
        let searching = !self.comments.query.trim().is_empty();
        div()
            .size_full()
            .pb(px(2.))
            .child(
                div()
                    .id(name)
                    .debug_selector(move || name.into())
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(PAD_X))
                    .rounded(px(glass::ROW_RADIUS))
                    .text_size(tx(TEXT))
                    .text_color(c(fg))
                    .child(app_icon(icon).size(px(ux(SMALL_ICON))).flex_none().text_color(c(tint)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(div().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(dv_core::doc::fmt_thousands(n as u64)))
                    .child(div().flex_1())
                    // Folded, the answers not seen yet its rows would tell of.
                    .children(self.new_in_section(open, cx.background_executor().now()).filter(|_| !unfolded).map(|(n, shows)| {
                        crate::ui::fading(crate::ui::new_tag(n).debug_selector(move || format!("{name}-new")), shows)
                    }))
                    .when(!searching, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(ca(HOVER)))
                            .child(Icon::new(if unfolded { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(SMALL_ICON)).text_color(c(FG_DIM)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.comments.fold_section(open, unfolded);
                                cx.notify();
                            }))
                    }),
            )
            .into_any_element()
    }

    fn comment_row(&self, card: &Card, cx: &Context<Self>) -> AnyElement {
        let s = card.s;
        let t = &s.thread;
        let id = t.id;
        let current = self.comments.current == Some(id);
        // A narrow panel keeps its room for the file's name.
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let away = self.comments.away.contains(&id);
        let became = match s.at.place {
            _ if away => Some(tag(if s.deleted { "File deleted" } else { "Not in this diff" }, FG_DIM, NUMBER_BG)),
            Some(Place::Removed { .. }) => Some(tag_pill("Removed")),
            Some(Place::Lines { changed: true, .. }) => Some(tag_pill("Changed")),
            _ => None,
        };
        let crowded = narrow && became.is_some();
        // One that the diff doesn't have is faded until it is pointed at, but for its new answers.
        let faded = away && !current;
        let group = SharedString::from(format!("comment-row-{id}"));
        let part = |d: gpui::Div| d.when(faded, |d| d.opacity(FADED).group_hover(group.clone(), |s| s.opacity(1.)));
        let time = last_said(t);
        // Asked in the menu to be deleted, it asks back where its tags and age are: which one it is
        // stays readable.
        let delete = self.delete_asked(t, cx);
        let told = !crowded && delete.is_none();
        let head = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(ux(H_HEAD)))
            .text_size(tx(SECONDARY))
            .text_color(c(FG_DIM))
            .whitespace_nowrap()
            .child(part(number_tag(styled(&card.number))).debug_selector(move || format!("comment-row-number-{id}")))
            .child(part(card.place()))
            .child(div().flex_1())
            // Answers not seen yet, kept also where who answered and when are left out: before the
            // tag of its lines, which stays where it is as this one comes and goes.
            .children(self.new_answers(id, cx.background_executor().now()).filter(|_| delete.is_none()).map(|(n, shows)| {
                crate::ui::fading(crate::ui::new_tag(n).debug_selector(move || format!("comment-row-unseen-{id}")), shows)
            }))
            .children(became.filter(|_| delete.is_none()).map(|t| part(t).debug_selector(move || format!("comment-row-tag-{id}"))))
            .children(delete)
            .when(told, |d| d.children(t.resolved.as_ref().map(|r| part(avatar(r.agent.as_deref(), ux(AVATAR), cx)).debug_selector(move || format!("comment-row-avatar-{id}")))))
            .when(told, |d| d.child(part(div()).flex_none().text_size(tx(SMALL)).debug_selector(move || format!("comment-row-time-{id}")).child(short(time))));
        let text = div().min_w_0().flex_1().line_height(px(ux(H_TEXT))).text_size(tx(TEXT)).text_ellipsis().child(styled(&card.text));
        let text = if card.rows > 1 { text.line_clamp(card.rows) } else { text.overflow_hidden().whitespace_nowrap() };
        let text = self
            .listed_message(card, &t.messages[0], cx)
            .h(px(card.rows as f32 * ux(H_TEXT)))
            .gap(px(AVATAR_GAP))
            // On its first line. One without is the user's.
            .children(t.begun_by().map(|agent| {
                part(div().h(px(ux(H_TEXT))).flex_none().flex().items_center())
                    .debug_selector(move || format!("comment-row-agent-{id}"))
                    .child(avatar(Some(agent), ux(AVATAR), cx))
            }))
            .child(part(div()).flex_1().min_w_0().flex().child(text));
        let line = match &card.fold {
            Some(says) => Some(self.messages_fold(card, says.clone(), cx)),
            None if card.replies.is_empty() => None,
            None => Some(div().h(px(H_LINE)).pt(px(5.)).child(hairline()).into_any_element()),
        };
        let replies: Vec<AnyElement> = card
            .replies
            .iter()
            .map(|(m, said)| {
                self.listed_message(card, m, cx)
                    .h(px(ux(H_REPLY)))
                    .items_center()
                    .gap(px(AVATAR_GAP))
                    .text_size(tx(SECONDARY))
                    .text_color(c(FG_DIM))
                    .whitespace_nowrap()
                    .child(avatar(m.agent.as_deref(), ux(AVATAR), cx))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(styled(said)))
                    .into_any_element()
            })
            .collect();
        let click = self.click_on(card);
        let (fill, edge, hover) = match (current, t.is_open()) {
            (true, _) => (SELECTION, ACTIVE_BORDER, SELECTION),
            (_, true) if away => (CLEAR, HAIRLINE, LISTED_HOVER),
            (_, true) => (LISTED_BG, GLASS_BUTTON_EDGE, LISTED_HOVER),
            _ => (CLEAR, HAIRLINE, HOVER),
        };
        div()
            .size_full()
            .pb(px(CARD_GAP))
            .child(
                menu_on(div(), MenuTarget::Comment { id, message: None }, cx)
                    .id(eid("comment-row", id as usize))
                    .debug_selector(move || format!("comment-row-{id}"))
                    .group(group.clone())
                    .size_full()
                    .px(px(PAD_X))
                    .py(px(PAD_Y))
                    .rounded(px(glass::ROW_RADIUS))
                    .border_1()
                    .when(faded, |d| d.border_dashed())
                    .border_color(ca(edge))
                    .bg(ca(fill))
                    .hover(|s| s.bg(ca(hover)))
                    .cursor_pointer()
                    .child(head)
                    .child(text)
                    .children(line.map(|l| part(div()).child(l)))
                    .children(replies.into_iter().map(|r| part(div()).child(r)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| click(this, cx))),
            )
            .into_any_element()
    }

    /// What a click on a listed comment does: goes to it, or opens it here where the diff doesn't
    /// have it.
    fn click_on(&self, card: &Card) -> impl Fn(&mut Review, &mut Context<Review>) + use<> {
        let (id, to) = (card.s.thread.id, card.to);
        let away = self.comments.away.contains(&id);
        // All of it as it is, unless something of it is looked for, or new.
        let sought = !self.comments.query.trim().is_empty() || self.unseen.contains_key(&id);
        move |this, cx| match away && this.comments.placed {
            true => this.open_here(id, if sought { Reveal::Go(to) } else { Reveal::Nearest }, cx),
            false => this.jump_to_message(id, to, cx),
        }
    }

    /// A row with a message of a listed comment. Once all of them are listed, a click on one
    /// goes to it.
    fn listed_message(&self, card: &Card, m: &Message, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (id, message) = (card.s.thread.id, m.id);
        let current = self.comments.current == Some(id) && self.comments.current_message == Some(message);
        menu_on(div(), MenuTarget::Comment { id, message: Some(message) }, cx)
            .id(eid("comment-row-message", id as usize * 1000 + message as usize))
            .debug_selector(move || format!("comment-row-message-{id}-{message}"))
            // Its fill reaches out of the text's column.
            .mx(px(-ROW_PAD))
            .px(px(ROW_PAD))
            .mt(px(PART_GAP))
            .flex()
            .rounded(px(glass::ROW_RADIUS))
            .when(card.whole, |d| {
                d.when(current, |d| d.bg(ca(HOVER_STRONG)))
                    .hover(|s| s.bg(ca(HOVER_STRONG)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.jump_to_message(id, message, cx)))
            })
    }

    /// The line between a comment and its answers that lists all of them, under it.
    fn messages_fold(&self, card: &Card, says: SharedString, cx: &Context<Self>) -> AnyElement {
        let (id, whole) = (card.s.thread.id, card.whole);
        let open = self.comments.away.contains(&id).then(|| self.click_on(card));
        div()
            .id(eid("comment-row-more", id as usize))
            .debug_selector(move || format!("comment-row-more-{id}"))
            .h(px(ux(H_FOLD)))
            .mt(px(PART_GAP))
            .flex()
            .items_center()
            .gap(px(AVATAR_GAP))
            .text_size(tx(SMALL))
            .whitespace_nowrap()
            .text_color(c(FG_DIM))
            .hover(|s| s.text_color(c(FG)))
            // Over the pictures of who answered.
            .child(div().w(px(ux(AVATAR))).flex_none().flex().justify_center().child(Icon::new(if whole { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(ux(SMALL_ICON)))))
            .child(says)
            .child(div().flex_1().child(hairline()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                match &open {
                    Some(open) => open(this, cx),
                    None => this.comments.toggle_listed_whole(id),
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// Goes to a message from the list. Where that is in the list, the diff stays as it is.
    pub(crate) fn jump_to_message(&mut self, id: u32, message: u32, cx: &mut Context<Self>) {
        if self.comments.placed && !self.comments.away.contains(&id) {
            cx.emit(crate::review::ReviewEvent::Jump(self.look()));
        }
        self.go_to_message(id, message, cx);
    }

    // ---- the menu of a comment in the list ---------------------------------------------

    /// Whether an answer to comment `id` is written, or on its way: it comes before the comment is
    /// resolved or opened again, as in its card. One with nothing in it yet doesn't.
    pub(crate) fn is_answering(&self, id: u32, cx: &gpui::App) -> bool {
        self.comments.reply_to(id).is_some_and(|d| d.saving || !d.input.read(cx).value().trim().is_empty())
    }

    /// Closes the answer to comment `id` that has nothing in it, if there is one.
    fn drop_empty_answer(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(empty) = self.comments.reply_to(id).map(|d| d.id).filter(|_| !self.is_answering(id, cx)) {
            self.cancel_draft(empty, false, window, cx);
        }
    }

    /// Resolves comment `id`, which was `open` and said up to message `last`, or opens it again. The
    /// diff stays where it is.
    pub(crate) fn toggle_listed(&mut self, id: u32, open: bool, last: u32, window: &mut Window, cx: &mut Context<Self>) {
        // An agent can have done it while the menu was there.
        if self.comments.thread(id).is_none_or(|s| s.thread.is_open() != open) || self.is_answering(id, cx) {
            return;
        }
        self.drop_empty_answer(id, window, cx);
        if !open {
            return self.reopen_comment(id, cx);
        }
        // Done with: its answers aren't waited to be read any more, but for one that came meanwhile.
        self.see_comment(id, last, cx);
        self.resolve_comment(id, cx);
    }

    /// Goes to comment `id`, and answers it there.
    pub(crate) fn reply_from_list(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.comments.thread(id).and_then(|s| s.thread.messages.last()).map(|m| m.id) else { return };
        let placed = self.comments.placed;
        self.jump_to_message(id, last, cx);
        if placed {
            // Once its tab is in front, which takes the keys: the list can be beside a file.
            cx.defer_in(window, move |this, window, cx| this.reply_to_comment(id, window, cx));
        } else {
            self.comments.answer_going = Some(id);
        }
    }

    /// The file of comment `id` in the diff and the line it is on there now, if that can be opened in
    /// the editor.
    pub(crate) fn commented_line(&self, id: u32) -> Option<(usize, u32)> {
        let (doc, s) = (self.shown.doc.as_ref()?, self.comments.thread(id)?);
        let old = s.thread.side == Side::Old;
        let file = self.file_of(&s.at.path, old).filter(|&f| self.editor_path(f).is_some())?;
        let line = match s.at.place? {
            Place::Lines { start, .. } => start,
            Place::Removed { after } => after.max(1),
        };
        Some((file, if old { dv_core::doc::now_at(&doc.diff, file, line) } else { line }))
    }

    /// Opens the file of comment `id` in the editor, at its lines.
    pub(crate) fn edit_commented(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some((file, line)) = self.commented_line(id) {
            self.open_in_editor(file, Some(line), cx);
        }
    }

    /// Asks on comment `id`'s card whether to delete it: at its top, which is brought into view.
    pub(crate) fn ask_to_delete(&mut self, id: u32, window: &Window, cx: &mut Context<Self>) {
        let y = self.list_view().0;
        let above = match self.listed_messages(id, window, cx) {
            // Opened there, its head stays over its messages.
            Some(at) => at.messages.last().is_some_and(|&(.., end)| at.from > end),
            None => self.listed_at(id).is_some_and(|(top, _)| top < y),
        };
        if above {
            self.comments.reveal_listed = Some((id, Reveal::Nearest));
        }
        self.comments.confirm_listed = Some(id);
        cx.notify();
    }

    /// The button that deletes comment `t`, once its menu was asked to: a press anywhere else is a no.
    pub(crate) fn delete_asked(&self, t: &dv_core::comments::Thread, cx: &Context<Self>) -> Option<AnyElement> {
        let (id, first) = (t.id, t.messages[0].id);
        // A narrow panel keeps its room for the file's name: its answers are listed there anyway.
        let with_replies = t.messages.len() > 1 && crate::ui::panels(cx).side_w >= ux(360.);
        (self.comments.confirm_listed == Some(id)).then(|| {
            delete_pill(eid("comment-delete-now", id as usize), with_replies)
                .debug_selector(move || format!("comment-delete-now-{id}"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.comments.confirm_listed = None;
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.drop_empty_answer(id, window, cx);
                    this.delete_now(id, first, cx);
                }))
                .into_any_element()
        })
    }

    // ---- search ----------------------------------------------------------------------

    pub fn on_comment_search(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let query = input.read(cx).value().to_string();
                self.comment_query_changed(query, cx);
            }
            InputEvent::PressEnter { shift, .. } => self.step_comment(!*shift, window, cx),
            _ => {}
        }
    }

    fn set_comment_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Setting the field's value emits no change.
        self.comments_input.update(cx, |s, cx| s.set_value(query, window, cx));
        self.comment_query_changed(query.to_owned(), cx);
    }

    fn comment_query_changed(&mut self, query: String, cx: &mut Context<Self>) {
        if query != self.comments.query {
            self.comments.query = query;
            self.side_scroll.to_top();
            cx.notify();
        }
    }

    /// Goes to the next comment listed, or the one before; from the last to the first.
    fn step_comment(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.list_comments(window, cx);
        let Some(listed) = &self.comments.listed else { return };
        let shown = &self.comments.shown;
        let found: Vec<(u32, u32)> = listed.rows.iter().filter_map(|r| if let Row::Card { at, to, .. } = *r { Some((shown[at].thread.id, to)) } else { None }).collect();
        let n = found.len();
        if n == 0 {
            return;
        }
        let next = match (found.iter().position(|&(id, _)| self.comments.current == Some(id)), forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => 0,
            (None, false) => n - 1,
        };
        self.comments.show_current = true;
        let (id, message) = found[next];
        self.jump_to_message(id, message, cx);
    }

    /// M: goes to the next open comment that the diff has, or the one before: from the one last gone
    /// to, else from where the view is.
    pub fn next_comment(&mut self, forward: bool, cx: &mut Context<Self>) {
        use dv_core::follow::Place;
        let Some(doc) = &self.shown.doc else { return };
        let in_commit = matches!(self.shown.sel, crate::commits_view::Selection::Commit(_));
        let mut found: Vec<_> = self.comments.shown.iter().filter(|s| s.thread.is_open() && (!in_commit || s.at.unchanged())).filter_map(|s| {
            let file = self.file_of(&s.at.path, s.thread.side == dv_core::comments::Side::Old)?;
            let line = match s.at.place? {
                Place::Lines { start, .. } => start,
                Place::Removed { after } => after,
            };
            Some(((doc.position[file], line, s.thread.id), file, s.thread.messages.last()?.id))
        }).collect();
        if found.is_empty() {
            let elsewhere = self.comments.open_count() > 0;
            return self.say_done(if elsewhere { "No open comments in this diff" } else { "No open comments" }.into(), cx);
        }
        found.sort_unstable();
        let top = |&((_, _, id), file, _): &((u32, u32, u32), usize, u32)| {
            let header = || Some(self.shown.layout.top(doc.file_rows[file] as usize));
            self.card_top(crate::comments::CardId::Thread(id)).map(|(y, _)| y).or_else(header).unwrap_or(f32::MAX)
        };
        let (n, y) = (found.len(), self.nav_y());
        let next = match (found.iter().position(|f| self.comments.current == Some(f.0.2)), forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => found.iter().position(|f| top(f) >= y).unwrap_or(0),
            (None, false) => found.iter().rposition(|f| top(f) < y).unwrap_or(n - 1),
        };
        self.comments.show_current = true;
        let ((_, _, id), _, message) = found[next];
        self.jump_to_message(id, message, cx);
    }

    /// Whether the comments' search field is there.
    pub fn has_comment_search(&self) -> bool {
        self.panel == Panel::Comments && !self.comments.shown.is_empty()
    }

    pub fn focus_comment_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_comment_search() {
            focus_whole(&self.comments_input.clone(), window, cx);
        }
    }

    /// Whether the keys go to a field of the side panel.
    pub fn types_in_panel(&self, window: &Window, cx: &Context<Self>) -> bool {
        let list = self.list_beside(cx);
        std::iter::once(self).chain(list.as_ref().map(|l| l.read(cx))).any(|r| {
            [&r.search_input, &r.filter_input, &r.comments_input].iter().any(|f| f.focus_handle(cx).is_focused(window)) || r.written_listed(window, cx).is_some()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_are_listed_by_the_time_on_their_cards() {
        // Written at `made`, answered at `answered`, resolved at `resolved`.
        let thread = |id: u32, made: i64, answered: Option<i64>, resolved: Option<i64>| {
            let mut messages = vec![serde_json::json!({"id": 1, "text": "c", "time": made})];
            messages.extend(answered.map(|time| serde_json::json!({"id": 2, "text": "r", "time": time})));
            let last_message = messages.len();
            let mut t = serde_json::json!({"id": id, "branch": "b", "commit": "c", "path": "p", "side": "new", "start": 1, "end": 1, "saved": "s", "last_message": last_message, "messages": messages});
            if let Some(time) = resolved {
                t["resolved"] = serde_json::json!({ "time": time });
            }
            serde_json::from_value::<dv_core::comments::Thread>(t).unwrap()
        };
        // 1 answered last, 3 and 6 written in the same second, 4 and 5 resolved.
        let threads = [
            thread(1, 100, Some(400), None),
            thread(2, 200, None, None),
            thread(3, 300, None, None),
            thread(4, 150, None, Some(250)),
            thread(5, 160, None, Some(350)),
            thread(6, 300, None, None),
        ];
        let ids = |(open, resolved): (Vec<usize>, Vec<usize>)| (open.iter().map(|&i| threads[i].id).collect::<Vec<_>>(), resolved.iter().map(|&i| threads[i].id).collect::<Vec<_>>());
        assert_eq!(ids(listing_order(threads.iter(), |_| None, false)), (vec![1, 6, 3, 2], vec![5, 4]));
        assert_eq!(ids(listing_order(threads.iter(), |_| None, true)), (vec![2, 3, 6, 1], vec![4, 5]));
        // One held where it was before its answer.
        assert_eq!(ids(listing_order(threads.iter(), |id| (id == 1).then_some((true, 100)), false)), (vec![6, 3, 2, 1], vec![5, 4]));
        // And one before it was resolved.
        assert_eq!(ids(listing_order(threads.iter(), |id| (id == 5).then_some((true, 160)), false)), (vec![1, 6, 3, 2, 5], vec![4]));
    }

    fn find(query: &'static str) -> impl Fn(&str) -> Vec<Range<usize>> {
        move |text| text.match_indices(query).map(|(i, m)| i..i + m.len()).collect()
    }

    /// What `preview` shows, and the parts it marks.
    fn shown(message: &str, query: &'static str, room: usize) -> (String, Vec<String>) {
        let (text, runs) = preview(message, c(FG), &find(query), room);
        let mut at = 0;
        let mut marked = Vec::new();
        for r in &runs {
            if r.background_color == Some(c(RESULT_MATCH_BG)) {
                marked.push(text[at..at + r.len].to_owned());
            }
            at += r.len;
        }
        assert_eq!(at, text.len(), "runs cover the text");
        (text.to_string(), marked)
    }

    #[test]
    fn a_preview_is_one_line_with_its_matches_marked() {
        assert_eq!(shown("Use `findMany`\nwith ids", "findMany", 48), ("Use findMany with ids".into(), vec!["findMany".into()]));
        assert_eq!(shown("ab ab", "ab", 48).1, ["ab", "ab"]);
        // Across the end of a piece of code: each font's part.
        assert_eq!(shown("a `bc` d", "c d", 48).1, ["c", " d"]);
    }

    #[test]
    fn a_match_far_in_is_shown() {
        let far = format!("{} needle here", "é".repeat(900));
        let (text, marked) = shown(&far, "needle", 48);
        assert_eq!((text.as_str(), marked), ("…ééééééééééé needle here", vec!["needle".to_owned()]));
        let (text, marked) = shown(&far, "other", 48);
        assert!(text.starts_with("éé") && text.len() <= PREVIEW_BYTES && marked.is_empty());
        assert_eq!(shown("", "x", 48), (String::new(), vec![]));
    }
}

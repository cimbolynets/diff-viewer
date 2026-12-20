//! The Comments tab of the side panel: a search field over the branch's comments, each on a
//! card of its own: the open ones first, then the resolved ones, the latest first.

use crate::comment_cards::{avatar, lines_of, message_text, tag_pill, text_rows};
use crate::comments::{CardId, Shown};
use crate::commits_view::Panel;
use crate::diff_pane::eid;
use crate::file_filter::focus_whole;
use crate::glass;
use crate::review::{Review, app_icon, kbd};
use crate::side_panel::{clear_button, search_field};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::follow::Place;
use dv_core::search::{SearchOptions, matcher};
use dv_core::when::short;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, Window, div, font, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::ops::Range;

// Heights, at an interface font of 13 px.
const H_SECTION: f32 = 32.;
const H_HEAD: f32 = 18.;
const H_TEXT: f32 = 18.;
const H_REPLY: f32 = 18.;
/// Inside a card, above and below; between its parts; and between cards.
const PAD_Y: f32 = 7.;
const PART_GAP: f32 = 3.;
const CARD_GAP: f32 = 6.;
const PAD_X: f32 = 10.;
/// Beside the cards, within the list's own margins: as wide as the search field, and clear of
/// the scrollbar.
const INSET: f32 = 4.;
/// Rows of text an open comment shows at most.
const MAX_ROWS: usize = 2;
/// The most of a message that is laid out: more than fits in the widest panel.
const PREVIEW_BYTES: usize = 600;
/// Chars kept before a match that is too far in to be seen otherwise.
const BEFORE_HIT: usize = 12;
/// Chars sure to be seen in [`MAX_ROWS`] rows, and in one.
const ROOM: usize = 48;
const ROOM_ROW: usize = 22;

type Text = (SharedString, Vec<TextRun>);
/// Where what is searched for is in a text.
type Hits<'a> = &'a dyn Fn(&str) -> Vec<Range<usize>>;

struct Card<'a> {
    s: &'a Shown,
    name: Text,
    /// ":12", or ":12–15".
    lines: Text,
    number: Text,
    text: Text,
    rows: usize,
    /// Who wrote the message shown under it, and that.
    reply: Option<(Option<&'a str>, Text)>,
}

enum Row<'a> {
    Section { open: bool, n: usize, unfolded: bool },
    Card(Box<Card<'a>>),
}

impl Card<'_> {
    fn height(&self) -> f32 {
        let reply = if self.reply.is_some() { ux(H_REPLY) + PART_GAP } else { 0. };
        2. + 2. * PAD_Y + ux(H_HEAD) + PART_GAP + self.rows as f32 * ux(H_TEXT) + reply
    }
}

/// A small comment icon with a number.
pub fn comment_count(n: usize) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(3.))
        .text_size(tx(11.))
        .text_color(c(NOTE_COUNT))
        .child(app_icon("message-square").size(px(12.)))
        .child(n.to_string())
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
    let (text, mut runs) = message_text(message);
    let text = text.replace('\n', " ");
    // Code is told by its background alone: text is cut to its space as if it were all in one font.
    runs.iter_mut().for_each(|r| (r.color, r.font) = (color, font(UI_FONT)));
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

/// A comment as it is listed; none if it has none of the `hits` asked for.
fn card<'a>(s: &'a Shown, hits: Option<Hits>, width: f32, window: &Window) -> Option<Card<'a>> {
    let t = &s.thread;
    let open = t.is_open();
    let hits_in: Hits = hits.unwrap_or(&|_| Vec::new());
    let (start, end) = lines_of(s);
    let name = s.at.path.rsplit('/').next().unwrap_or_default();
    let place = if start == end { format!("{name}:{start}") } else { format!("{name}:{start}–{end}") };
    let number = format!("#{}", t.id);
    let (place_hits, number_hits) = (hits_in(&place), hits_in(&number));
    // The answer looked for, or the last one.
    let found = hits.and_then(|hits| t.messages.iter().skip(1).rev().find(|m| !hits(&message_text(&m.text).0.replace('\n', " ")).is_empty()));
    if let Some(hits) = hits
        && found.is_none()
        && place_hits.is_empty()
        && number_hits.is_empty()
        && hits(&message_text(&t.messages[0].text).0.replace('\n', " ")).is_empty()
    {
        return None;
    }
    let run = |len: usize, weight: FontWeight, color: Tone| TextRun {
        len,
        font: gpui::Font { weight, ..font(UI_FONT) },
        color: c(color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let (weight, fg, accent, text) = if open { (FontWeight::SEMIBOLD, FG, NOTE_COUNT, FG_MUTED) } else { (FontWeight::MEDIUM, FG_FAINT, FG_DIM, FG_DIM) };
    let runs = [run(name.len(), weight, fg), run(place.len() - name.len(), weight, accent)];
    let part = |r: Range<usize>| (SharedString::from(place[r.clone()].to_owned()), clip(&runs, r, &place_hits));
    let text = preview(&t.messages[0].text, c(text), hits_in, if open { ROOM } else { ROOM_ROW });
    let last = t.messages.last().filter(|_| open && t.messages.len() > 1);
    Some(Card {
        s,
        name: part(0..name.len()),
        lines: part(name.len()..place.len()),
        number: (number.clone().into(), clip(&[run(number.len(), FontWeight::NORMAL, FG_DIM)], 0..number.len(), &number_hits)),
        rows: if open { text_rows(text.0.clone(), &text.1, width, tx(12.5), window).clamp(1, MAX_ROWS) } else { 1 },
        text,
        reply: found.or(last).map(|m| (m.agent.as_deref(), preview(&m.text, c(FG_DIM), hits_in, ROOM_ROW))),
    })
}

fn styled((text, runs): &Text) -> StyledText {
    StyledText::new(text.clone()).with_runs(runs.clone())
}

impl Review {
    /// The comments listed, under their sections: those searched for, or all of the unfolded ones.
    fn comment_rows(&self, window: &Window, cx: &Context<Self>) -> Vec<Row<'_>> {
        let re = matcher(self.comments.query.trim(), SearchOptions::default()).ok().flatten();
        let find = |text: &str| re.as_ref().map_or(Vec::new(), |re| re.find_iter(text).map(|m| m.range()).collect());
        let hits: Option<Hits> = re.as_ref().map(|_| &find as Hits);
        // The panel's border and the list's margins, then the card's.
        let width = crate::ui::panels(cx).side_w - glass::GAP - 2. - 2. * (6. + INSET) - 2. - 2. * PAD_X;
        let (open, mut resolved): (Vec<&Shown>, Vec<&Shown>) = self.comments.shown.iter().partition(|s| s.thread.is_open());
        resolved.sort_by_key(|s| std::cmp::Reverse((s.thread.resolved.as_ref().map(|r| r.time), s.thread.id)));
        let mut rows = Vec::new();
        for (open, section) in [(true, open), (false, resolved)] {
            // What is searched for shows, folded or not.
            let unfolded = hits.is_some() || !self.comments.is_section_folded(open);
            let n = section.len();
            let cards: Vec<Card> = if unfolded { section.into_iter().filter_map(|s| card(s, hits, width, window)).collect() } else { Vec::new() };
            let n = if unfolded { cards.len() } else { n };
            if n > 0 {
                rows.push(Row::Section { open, n, unfolded });
                rows.extend(cards.into_iter().map(|card| Row::Card(Box::new(card))));
            }
        }
        rows
    }

    pub fn render_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let show_current = std::mem::take(&mut self.comments.show_current);
        let rows = self.comment_rows(window, cx);
        let list: AnyElement = if rows.is_empty() {
            // Nothing is said before they are read.
            let none = match (self.comments.placed, self.comments.shown.is_empty()) {
                (false, _) => "",
                (_, true) => "No comments",
                _ => "No matches",
            };
            div().flex_1().min_h_0().px(px(16.)).py(px(10.)).text_size(tx(12.5)).text_color(c(FG_FAINT)).child(none).into_any_element()
        } else {
            let layout = Layout::new(rows.iter().map(|r| match r {
                Row::Section { .. } => ux(H_SECTION),
                Row::Card(card) => card.height() + CARD_GAP,
            }));
            let current = rows.iter().position(|r| matches!(r, Row::Card(card) if self.comments.current == Some(card.s.thread.id)));
            if let Some(ix) = current.filter(|_| show_current) {
                let (top, bottom) = (layout.top(ix) - CARD_GAP, layout.top(ix) + layout.height(ix));
                let (y, view) = (f32::from(-self.side_scroll.offset().y), f32::from(self.side_scroll.bounds().size.height));
                self.side_scroll.set_offset(gpui::point(px(0.), px(-y.max(bottom - view).min(top).max(0.))));
            }
            let row = |ix: usize| match &rows[ix] {
                &Row::Section { open, n, unfolded } => self.comment_section(open, n, unfolded, cx),
                Row::Card(card) => self.comment_row(card, cx),
            };
            self.side_list(&layout, row, cx).into_any_element()
        };
        let footer = div()
            .flex()
            .px(px(16.))
            .py(px(9.))
            .border_t_1()
            .border_color(ca(HAIRLINE))
            .text_size(tx(11.5))
            .text_color(c(FG_FAINT))
            .child(div().flex().items_center().gap(px(5.)).child(kbd("C")).child("Comment on selection"));
        let field = (!self.comments.shown.is_empty()).then(|| {
            let clear = (!self.comments.query.is_empty())
                .then(|| clear_button("clear-comment-search").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.set_comment_query("", window, cx))));
            div().px(px(10.)).pt(px(10.)).pb(px(4.)).child(search_field(&self.comments_input, window, cx).debug_selector(|| "comment-search".into()).children(clear))
        });
        div().flex_1().min_h_0().flex().flex_col().children(field).child(list).child(footer).into_any_element()
    }

    /// The line over a section: folds it, unless it lists what is searched for.
    fn comment_section(&self, open: bool, n: usize, unfolded: bool, cx: &Context<Self>) -> AnyElement {
        let (name, label, icon, tint, fg) =
            if open { ("comments-open", "Open", "message-square", NOTE_COUNT, FG_ACTIVE) } else { ("comments-resolved", "Resolved", "circle-check", RESOLVED, RESOLVED_FG) };
        let searching = !self.comments.query.trim().is_empty();
        div()
            .size_full()
            .px(px(INSET))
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
                    .rounded(px(9.))
                    .text_size(tx(12.5))
                    .text_color(c(fg))
                    .child(app_icon(icon).size(px(ux(15.))).flex_none().text_color(c(tint)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(div().text_size(tx(11.5)).text_color(c(FG_DIM)).child(dv_core::doc::fmt_thousands(n as u64)))
                    .child(div().flex_1())
                    .when(!searching, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(ca(HOVER)))
                            .child(Icon::new(if unfolded { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(14.)).text_color(c(FG_DIM)))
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
        let tag = match s.at.place {
            None => Some(if narrow { "Removed" } else { "File removed" }),
            Some(Place::Removed { .. }) => Some("Removed"),
            Some(Place::Lines { changed: true, .. }) => Some("Changed"),
            Some(Place::Lines { .. }) if self.comments.end.contains(&CardId::Thread(id)) => Some("Not in the diff"),
            Some(Place::Lines { .. }) => None,
        };
        let crowded = narrow && tag.is_some();
        let time = t.resolved.as_ref().map_or_else(|| t.messages[t.messages.len() - 1].time, |r| r.time);
        let replies = t.messages.len() - 1;
        let head = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(ux(H_HEAD)))
            .text_size(tx(11.5))
            .text_color(c(FG_DIM))
            .whitespace_nowrap()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    // Cut to its space as measured in the element's own weight.
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(card.name.1[0].font.weight).child(styled(&card.name)))
                    .child(div().flex_none().child(styled(&card.lines))),
            )
            .when(!crowded, |d| d.child(div().flex_none().child(styled(&card.number))))
            .child(div().flex_1())
            .children(tag.map(tag_pill))
            .when(!crowded, |d| {
                d.children(t.resolved.as_ref().map(|r| avatar(r.agent.as_deref(), ux(15.), cx)))
                    .child(div().flex_none().text_size(tx(11.)).debug_selector(move || format!("comment-row-time-{id}")).child(short(time)))
            });
        let text = div().mt(px(PART_GAP)).h(px(card.rows as f32 * ux(H_TEXT))).line_height(px(ux(H_TEXT))).text_size(tx(12.5)).text_ellipsis();
        let text = if card.rows > 1 { text.line_clamp(card.rows) } else { text.overflow_hidden().whitespace_nowrap() };
        let reply = card.reply.as_ref().map(|(agent, said)| {
            div()
                .debug_selector(move || format!("comment-row-reply-{id}"))
                .mt(px(PART_GAP))
                .h(px(ux(H_REPLY)))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(tx(11.5))
                .text_color(c(FG_DIM))
                .whitespace_nowrap()
                .child(avatar(*agent, ux(16.), cx))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(styled(said)))
                .when(replies > 1, |d| d.child(div().flex_none().text_size(tx(11.)).child(replies.to_string())))
        });
        let (fill, edge, hover) = match (current, t.is_open()) {
            (true, _) => (SELECTION, ACTIVE_BORDER, SELECTION),
            (_, true) => (LISTED_BG, GLASS_BUTTON_EDGE, LISTED_HOVER),
            _ => (CLEAR, HAIRLINE, HOVER_FAINT),
        };
        div()
            .size_full()
            .px(px(INSET))
            .pb(px(CARD_GAP))
            .child(
                div()
                    .id(eid("comment-row", id as usize))
                    .debug_selector(move || format!("comment-row-{id}"))
                    .size_full()
                    .px(px(PAD_X))
                    .py(px(PAD_Y))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(ca(edge))
                    .bg(ca(fill))
                    .hover(|s| s.bg(ca(hover)))
                    .cursor_pointer()
                    .child(head)
                    .child(text.child(styled(&card.text)))
                    .children(reply)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_comment(id, cx))),
            )
            .into_any_element()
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
            self.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
            cx.notify();
        }
    }

    /// Goes to the next comment listed, or the one before; from the last to the first.
    fn step_comment(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.comment_rows(window, cx);
        let ids: Vec<u32> = rows.iter().filter_map(|r| if let Row::Card(card) = r { Some(card.s.thread.id) } else { None }).collect();
        let n = ids.len();
        if n == 0 {
            return;
        }
        let next = match (ids.iter().position(|&id| self.comments.current == Some(id)), forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => 0,
            (None, false) => n - 1,
        };
        self.comments.show_current = true;
        self.go_to_comment(ids[next], cx);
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

    pub fn comment_search_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.comments_input.focus_handle(cx).is_focused(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

//! The Comments tab of the side panel: the branch's comments, open ones first, then the
//! resolved ones, the latest first.

use crate::comment_cards::{first_line, lines_of, tag_pill};
use crate::comments::{CardId, Shown};
use crate::diff_pane::eid;
use crate::glass::Glass;
use crate::review::{Review, app_icon, kbd};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::follow::Place;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};

const H_GROUP: f32 = 30.;
const H_COMMENT: f32 = 48.;

enum Row<'a> {
    Group(&'static str),
    Comment(&'a Shown),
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

impl Review {
    pub fn render_comments(&self, cx: &mut Context<Self>) -> AnyElement {
        let (open, mut resolved): (Vec<&Shown>, Vec<&Shown>) = self.comments.shown.iter().partition(|s| s.thread.is_open());
        resolved.sort_by_key(|s| std::cmp::Reverse((s.thread.resolved.as_ref().map(|r| r.time), s.thread.id)));
        let mut rows = Vec::new();
        for (label, group) in [("Open", open), ("Resolved", resolved)] {
            if !group.is_empty() {
                rows.push(Row::Group(label));
                rows.extend(group.into_iter().map(Row::Comment));
            }
        }
        let list: AnyElement = if rows.is_empty() {
            // Nothing is said before they are read.
            let none = if self.comments.placed { "No comments" } else { "" };
            div().flex_1().min_h_0().px(px(16.)).py(px(10.)).text_size(tx(12.5)).text_color(c(FG_FAINT)).child(none).into_any_element()
        } else {
            let layout = Layout::new(rows.iter().map(|r| if matches!(r, Row::Group(_)) { ux(H_GROUP) } else { ux(H_COMMENT) }));
            let row = |ix: usize| match rows[ix] {
                Row::Group(label) => div()
                    .size_full()
                    .flex()
                    .items_end()
                    .px(px(10.))
                    .pb(px(6.))
                    .text_size(tx(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG_FAINT))
                    .child(label)
                    .into_any_element(),
                Row::Comment(s) => self.comment_row(s, cx),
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
        div().flex_1().min_h_0().pt(px(4.)).flex().flex_col().child(list).child(footer).into_any_element()
    }

    fn comment_row(&self, s: &Shown, cx: &Context<Self>) -> AnyElement {
        let t = &s.thread;
        let id = t.id;
        let name = s.at.path.rsplit('/').next().unwrap_or_default();
        let (start, end) = lines_of(s);
        let place = if start == end { format!("{name}:{start}") } else { format!("{name}:{start}–{end}") };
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
        let replies = t.messages.len() - 1;
        div()
            .id(eid("comment-row", id as usize))
            .debug_selector(move || format!("comment-row-{id}"))
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(3.))
            .px(px(10.))
            .glass_row(current)
            .when(!current, |d| d.hover(|s| s.bg(ca(HOVER_FAINT))))
            .cursor_pointer()
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(px(ux(18.)))
                    .text_size(tx(11.5))
                    .text_color(c(FG_DIM))
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(FontWeight::MEDIUM).text_color(c(FG)).child(place))
                    .child(div().flex_none().child(format!("#{id}")))
                    .child(div().flex_1())
                    .children(tag.map(tag_pill))
                    .when(replies > 0 && !(narrow && tag.is_some()), |d| d.child(comment_count(t.messages.len()).text_color(c(FG_FAINT)))),
            )
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(tx(12.5))
                    .text_color(c(if t.is_open() { FG } else { FG_FAINT }))
                    .child(first_line(&t.messages[0].text)),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_comment(id, cx)))
            .into_any_element()
    }
}

//! What every pop-up to find something in is made of: a search field, rows under labels, and the
//! keys. Escape closes each of them.

use crate::actions::PALETTE;
use crate::review::kbd;
use crate::smooth::{self, Smooth};
use crate::theme::*;
use crate::ui::RowExt;
use crate::vlist::Layout;
use gpui::{
    AnyElement, Context, Div, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement, Styled, div, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{Icon, IconName};

/// Of one in the middle of the window.
pub const WIDTH: f32 = 640.;
/// Where that starts, below the title bar.
pub const TOP: f32 = 24.;
pub const ROW_H: f32 = 30.;
pub const LABEL_H: f32 = 30.;
/// A menu over the side panel is at the panel's size: its rows, what they say, and their counts.
pub const MENU_ROW_H: f32 = 28.;
pub const MENU_TEXT: f32 = 12.5;
pub const MENU_ASIDE: f32 = 11.5;
/// Around the rows.
const PAD: f32 = 6.;

/// The box, to be given its keys and its parts. Its field keeps the keys, wherever it is clicked.
pub fn frame(id: &'static str, width: f32) -> Stateful<Div> {
    div().on_any_mouse_down(|_, window, _| window.prevent_default()).id(id).debug_selector(move || id.into()).occlude().w(px(width)).flex().flex_col().overflow_hidden().key_context(PALETTE).text_size(tx(TEXT))
}

/// The field, with room for a control of its own after the text.
pub fn search(input: &Entity<InputState>, mono: bool, control: Option<AnyElement>) -> Div {
    let field = Input::new(input).appearance(false).text_size(tx(if mono { TEXT } else { TITLE })).when(mono, |i| i.font_family(mono_font()));
    head(42., 15., input, field, control)
}

/// That of a menu over the side panel, as the panel's own field says things.
pub fn menu_search(input: &Entity<InputState>, control: Option<AnyElement>) -> Div {
    head(36., 13., input, Input::new(input).appearance(false).text_size(tx(SECONDARY)).font_family(mono_font()), control)
}

/// A field `h` high, its magnifier `icon` wide.
fn head(h: f32, icon: f32, input: &Entity<InputState>, field: Input, control: Option<AnyElement>) -> Div {
    div()
        .h(px(ux(h)))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(PAD + 10.))
        .border_b_1()
        .border_color(ca(HAIRLINE))
        .child(Icon::new(IconName::Search).size(px(icon)).flex_none().text_color(c(FG_DIM)))
        .child(crate::ui::faint_placeholder(input))
        .child(div().flex_1().min_w_0().child(field))
        .children(control)
        .child(kbd("esc"))
}

/// Says what the rows below it are, and how many there are.
pub fn label(text: impl Into<SharedString>, count: usize) -> Div {
    div()
        .size_full()
        .px(px(10.))
        .pb(px(5.))
        .flex()
        .items_end()
        .whitespace_nowrap()
        .text_size(tx(SECONDARY))
        .text_color(c(FG_DIM))
        .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(text.into()))
        .child(dv_core::doc::fmt_thousands(count as u64))
}

pub fn row(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .size_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .list_row(selected)
        .whitespace_nowrap()
        .overflow_hidden()
}

/// Before what a row says: room for the icon of any.
pub fn mark() -> Div {
    div().w(px(16.)).flex_none().flex().justify_center()
}

/// What is said of a row, at its end.
pub fn aside(text: impl Into<SharedString>) -> Div {
    div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(text.into())
}

/// What is going on, at the end of the field.
pub fn busy(id: &'static str, says: &'static str) -> AnyElement {
    div().flex_none().text_size(tx(SECONDARY)).child(crate::ui::busy(id, says)).into_any_element()
}

/// In place of the rows.
pub fn note(text: impl Into<SharedString>) -> Div {
    in_place().text_color(c(FG_DIM)).child(text.into())
}

/// What is going on, there.
pub fn busy_note(id: &'static str, says: &'static str) -> Div {
    in_place().child(crate::ui::busy(id, says))
}

fn in_place() -> Div {
    div().px(px(PAD + 10.)).py(px(10.))
}

/// The rows that are in view of those that `layout` places, `height` of them at a time.
pub fn rows<V: 'static>(
    id: &'static str,
    (layout, height): (&Layout, f32),
    scroll: &ScrollHandle,
    wheel: fn(&mut V) -> Option<&mut Smooth>,
    cx: &mut Context<V>,
    mut row: impl FnMut(usize, &mut Context<V>) -> AnyElement,
) -> Div {
    let y = crate::vlist::scroll_top(f32::from(scroll.offset().y), layout.total(), height);
    let shown: Vec<_> = layout
        .visible(y, height, 1)
        .map(|ix| div().absolute().top(px(layout.top(ix))).left_0().right_0().h(px(layout.height(ix))).child(row(ix, cx)))
        .collect();
    div()
        .relative()
        .flex_none()
        .h(px(height + 2. * snap(PAD)))
        .child(
            div()
                .id(id)
                .size_full()
                .p(px(PAD))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(smooth::content(div(), cx.entity_id(), cx, wheel).relative().w_full().h(px(layout.total())).children(shown)),
        )
        .child(crate::ui::scrollbar(id, scroll))
}

/// Scrolls as far as it takes to see rows `from` to `to` whole.
pub fn reveal(scroll: &ScrollHandle, layout: &Layout, from: usize, to: usize) {
    let (top, bottom) = (layout.top(from), layout.top(to) + layout.height(to) + 2. * snap(PAD));
    let (y, h) = (f32::from(-scroll.offset().y), f32::from(scroll.bounds().size.height));
    if top < y {
        scroll.set_offset(point(px(0.), px(-top)));
    } else if h > 0. && bottom > y + h {
        scroll.set_offset(point(px(0.), px(h - bottom)));
    }
}

/// What the keys do.
pub fn foot(keys: &[(&'static str, &'static str)]) -> Div {
    div()
        .h(px(ux(34.)))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(PAD + 10.))
        .border_t_1()
        .border_color(ca(HAIRLINE))
        .text_size(tx(SECONDARY))
        .text_color(c(FG_DIM))
        .whitespace_nowrap()
        .children(keys.iter().map(|(key, does)| div().flex().items_center().gap(px(6.)).child(kbd(key)).child(*does)))
}

//! The small pictures by which the settings offer themes and backgrounds.

use crate::backdrop::{self, Background};
use crate::glass::SURFACE_RADIUS;
use crate::patterns::Clearness;
use crate::theme::*;
use crate::themes::{Behind, ColorTheme, Roles};
use crate::ui::TAG_RADIUS;
use dv_core::highlight::Style;
use gpui::{App, Bounds, Corners, Div, IntoElement, ParentElement, Pixels, RenderImage, Size, Styled, Window, canvas, div, prelude::FluentBuilder, px, size};
use std::sync::Arc;

/// How high that of a theme is.
const HEIGHT: f32 = 104.;
/// The least and the most of a background's width over its height.
const SHAPES: [f32; 2] = [1.4, 2.4];
/// How many times smaller than the window's its corners are.
const SMALLER: f32 = 3.;
const LINE_H: f32 = 11.;
/// How much of the code's own ground lies over the background behind it, for it to look as it does there.
fn veil(light: bool, by: Clearness) -> f32 {
    if light { by.of([0.7, 0.6, 0.53]) } else { 0.68 }
}

/// A line of the change: whether it is removed or added, its parts, and which of them is the word that
/// changed.
type Line = (Option<bool>, &'static [(&'static str, Option<Style>)], Option<usize>);

const CHANGE: [Line; 6] = [
    (None, &[("fn ", Some(Style::Keyword)), ("total", Some(Style::Function)), ("(cart) {", None)], None),
    (Some(false), &[("  let ", Some(Style::Keyword)), ("sum = ", None), ("0", Some(Style::Constant)), (";", None)], Some(2)),
    (Some(true), &[("  let ", Some(Style::Keyword)), ("sum = ", None), ("cart.sum()", Some(Style::Function)), (";", None)], Some(2)),
    (None, &[("  // with tax", Some(Style::Comment))], None),
    (None, &[("  sum * ", None), ("1.2", Some(Style::Constant))], None),
    (None, &[("}", None)], None),
];

/// `theme` over `background`, by a change in a card, large enough to be read.
pub fn of_theme(theme: ColorTheme, light: bool, background: &Background, cx: &App) -> Div {
    let (r, by) = (theme.roles(light), background.clearness());
    let card = card(r, by).top(px(15.)).left(px(13.)).right(px(13.)).bottom(px(13.)).children(CHANGE.iter().map(|line| code(line, r, by)));
    picture(r, light, background, cx).child(card)
}

/// `background` in `theme`, by itself, and as much of it as `window` shows, where that has it.
pub fn of_background(theme: ColorTheme, light: bool, background: &Background, window: &Window, cx: &App) -> Div {
    picture(theme.roles(light), light, background, cx).h_auto().aspect_ratio(shape(window))
}

/// The width of a small picture of `window` over its height: the window's own. Of a window too high or too
/// low for a tile, it shows the top, or what is under it too.
pub fn shape(window: &Window) -> f32 {
    let size = crate::ui::inside(window).size;
    (size.width / size.height).clamp(SHAPES[0], SHAPES[1])
}

/// The window, drawn as wide as `tile` from its top.
fn in_small(tile: Bounds<Pixels>, window: Size<Pixels>) -> Bounds<Pixels> {
    Bounds::new(tile.origin, size(tile.size.width, window.height * (tile.size.width / window.width)))
}

fn picture(r: &Roles, light: bool, background: &Background, cx: &App) -> Div {
    let image = backdrop::thumb(background, light, cx).flatten();
    let pattern = matches!(background, Background::Pattern(_));
    div()
        .relative()
        .w_full()
        .h(px(ux(HEIGHT)))
        .overflow_hidden()
        .rounded(px(TAG_RADIUS))
        .bg(c(r.ground))
        .children(image.map(|image| seen(image, pattern, r.look.behind == Behind::Grey)))
}

fn card(r: &Roles, by: Clearness) -> Div {
    let page = if r.look.behind == Behind::Mural { ca(r.base << 8 | (veil(r.light, by) * 255.) as u32) } else { c(r.base) };
    let round = r.look.round.map_or(SURFACE_RADIUS, |[_, most]| SURFACE_RADIUS.min(most)) / SMALLER;
    div().absolute().flex().flex_col().justify_center().overflow_hidden().rounded(px(round)).border_1().border_color(ca(HAIRLINE.of(r))).bg(page)
}

/// The background, where the window has it.
fn seen(image: Arc<RenderImage>, pattern: bool, grey: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = backdrop::cover_in(in_small(bounds, crate::ui::inside(window).size), &image, pattern);
            let _ = window.paint_image(bounds, at, Corners::all(px(TAG_RADIUS)), image, 0, grey);
        },
    )
    .absolute()
    .inset_0()
}

/// A line of the card, with what marks it as changed.
fn row(change: Option<bool>, r: &Roles, by: Clearness) -> Div {
    let marks = change.map(|added| (tints(r, added, by)[0], if added { r.add } else { r.del }));
    div().relative().h(px(ux(LINE_H))).flex_none().flex().items_center().when_some(marks, |d, (tint, sign)| {
        d.bg(ca(tint)).when(r.look.marks.bar, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(c(sign))))
    })
}

/// The colour of a part of it.
fn colour(change: Option<bool>, style: Option<Style>, r: &Roles) -> u32 {
    match r.look.marks.unchanged {
        Some([text, comment]) if change.is_none() => if style == Some(Style::Comment) { comment } else { text },
        _ => style.map_or(r.look.code.fg, |s| r.look.code.of(s)),
    }
}

fn code(&(change, parts, changed): &Line, r: &Roles, by: Clearness) -> Div {
    let sign = change.map_or("", |added| if added { "+" } else { "−" });
    let sign_color = if change == Some(true) { r.add } else { r.del };
    row(change, r, by)
        .in_code_font()
        .text_size(px(ux(8.)))
        .line_height(px(ux(LINE_H)))
        .whitespace_nowrap()
        .child(div().w(px(ux(11.))).flex_none().text_center().text_color(c(sign_color)).child(sign))
        .children(parts.iter().enumerate().map(|(i, &(text, style))| {
            // Spaces at the start would be lost.
            let text = text.replace(' ', "\u{a0}");
            div().flex_none().text_color(c(colour(change, style, r))).when(changed == Some(i), |d| d.bg(ca(tints(r, change == Some(true), by)[2]))).child(text)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    /// Whatever the window's size, each point of the background is as far along the tile as along the window.
    #[test]
    fn a_background_is_placed_as_in_the_window() {
        let image = RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(160, 100))]);
        let tile = Bounds::new(point(px(20.), px(30.)), size(px(180.), px(90.)));
        for (w, h) in [(1920., 972.), (1440., 900.), (960., 1100.), (2560., 900.)] {
            for pattern in [true, false] {
                let window = Bounds::new(point(px(0.), px(0.)), size(px(w), px(h)));
                let (large, small) = (backdrop::cover_in(window, &image, pattern), backdrop::cover_in(in_small(tile, window.size), &image, pattern));
                let scale = tile.size.width / window.size.width;
                let near = |a: Pixels, b: Pixels| assert!((a - b).abs() < px(0.01), "{w}x{h}: {a:?} and {b:?}");
                near(small.left() - tile.left(), large.left() * scale);
                near(small.top() - tile.top(), large.top() * scale);
                near(small.size.width, large.size.width * scale);
                near(small.size.height, large.size.height * scale);
            }
        }
    }
}

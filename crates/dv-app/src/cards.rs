//! The cards that the diff lies on, each as far as it is in view. Where the view ends in a card, that is its edge,
//! with round corners: what is in the card is cut to them.
//!
//! A card's shadow is wider than the gaps around the card. All the shadows are painted before the panels, which
//! cover what falls on them: cut off anywhere, a shadow would show as a line on the background.

use crate::backdrop;
use crate::diff_pane::{CARD_GAP, CARD_RADIUS};
use crate::glass;
use crate::theme::*;
use gpui::{
    AnyElement, App, BorderStyle, Bounds, ContentMask, Corners, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, Pixels,
    Styled, Window, canvas, fill, outline, point, px,
};
use std::cell::RefCell;
use std::rc::Rc;

/// What of a card is in view.
#[derive(Clone, Copy)]
struct Seen {
    bounds: Bounds<Pixels>,
    file: Option<usize>,
}

/// The cards as they were drawn last.
#[derive(Clone, Default)]
pub struct Cards(Rc<RefCell<Vec<Seen>>>);

/// A line around the card of a file of the diff, `out` outside of its edge.
pub struct Line {
    pub file: usize,
    pub out: f32,
    pub width: f32,
    pub color: Hsla,
}

impl Cards {
    /// They are drawn anew.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    #[cfg(test)]
    pub fn seen(&self) -> Vec<Bounds<Pixels>> {
        self.0.borrow().iter().map(|s| s.bounds).collect()
    }

    /// `el` is a card, of a `file` of the diff if it is one of those.
    pub fn card(&self, el: impl IntoElement, file: Option<usize>) -> Card {
        Card { cards: self.clone(), file, child: el.into_any_element() }
    }

    /// Their shadows, in all that is between the bars.
    pub fn shadows(&self) -> impl IntoElement {
        let cards = self.clone();
        canvas(
            |_, _, _| (),
            move |room, _, window, cx| {
                for Seen { bounds, .. } in cards.0.borrow().iter() {
                    let round = radius(CARD_RADIUS);
                    // Over the desktop, the head of a card and the lower bar are see-through, and all of a card is while
                    // it fades in: they cover nothing.
                    let covers = backdrop::shown(cx).is_some() && window.element_opacity() == 1.;
                    let parts = match covers {
                        true => around(*bounds, round, room.bottom(), window).into(),
                        false => glass::outside(*bounds, round, window.scale_factor()),
                    };
                    let corners = Corners::all(round.min(bounds.size.height / 2.));
                    for part in parts {
                        window.with_content_mask(Some(ContentMask { bounds: part }), |window| window.paint_drop_shadows(*bounds, corners, &glass::card_shadow()));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }

    /// Their edges, and `lines` around some of them: over the view that they are in.
    pub fn edges(&self, lines: Vec<Line>) -> impl IntoElement {
        let cards = self.clone();
        canvas(
            |_, _, _| (),
            move |view, _, window, _| {
                // A line around a card that the view ends in is out of the view.
                let room = Bounds::from_corners(view.origin - point(px(0.), px(PANEL_FOOT)), view.bottom_right() + point(px(0.), px(PANEL_FOOT)));
                window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
                    for Seen { bounds, file } in cards.0.borrow().iter() {
                        paint_line(*bounds, 0., 1., ca(HAIRLINE), window);
                        for line in lines.iter().filter(|l| Some(l.file) == *file) {
                            paint_line(*bounds, line.out, line.width, line.color, window);
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

/// Where the shadow of `card` can be seen: four strips along its sides, which go in as far as the round corners do
/// and meet at whole pixels, for none to be in two. To the left they go as far as the round corners of the panel
/// there, and down to `lowest`. The card, the panel and the lower bar cover the rest, which is most of the shadow
/// and would cost as much to draw.
fn around(card: Bounds<Pixels>, round: Pixels, lowest: Pixels, window: &Window) -> [Bounds<Pixels>; 4] {
    let (far, middle) = (card.dilate(glass::FAR), window.pixel_snap_bounds(card.inset(round.min(card.size.height / 2.))));
    let (left, bottom) = (card.left() - px(CARD_GAP + CARD_RADIUS), far.bottom().min(lowest).max(middle.bottom()));
    let part = |left, top, right, bottom| Bounds::from_corners(point(left, top), point(right, bottom));
    [
        part(left, far.top(), far.right(), middle.top()),
        part(left, middle.bottom(), far.right(), bottom),
        part(left, middle.top(), middle.left(), middle.bottom()),
        part(middle.right(), middle.top(), far.right(), middle.bottom()),
    ]
}

fn paint_line(card: Bounds<Pixels>, out: f32, width: f32, color: Hsla, window: &mut Window) {
    let round = radius(CARD_RADIUS) + px(out);
    glass::rounded(card.dilate(px(out)), round, window, |bounds, window| {
        window.paint_quad(outline(bounds, color, BorderStyle::Solid).border_widths(px(width)).corner_radii(round));
    });
}

/// The plain page that code lies on, in a card as large as this, under its `head`. None where a picture is behind it.
pub fn page(head: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let round = radius(CARD_RADIUS);
            let (top, corners) = (bounds.top() + px(head), bounds.bottom() - round);
            // A plain box hides what is under it, which then costs nothing: as much of it as can be is one.
            let part = |top, bottom| Bounds::from_corners(point(bounds.left(), top), point(bounds.right(), bottom));
            if corners > top {
                window.paint_quad(fill(part(top, corners), ca(PAGE)));
            }
            window.with_content_mask(Some(ContentMask { bounds: part(corners.max(top), bounds.bottom()) }), |window| window.paint_quad(fill(bounds, ca(PAGE)).corner_radii(round)));
        },
    )
    .absolute()
    .inset_0()
}

/// What goes to the lower end of a card, or of a view that the card goes on below: cut to the corners there. The
/// card is `aside` in from its sides.
pub fn cut_below(el: impl IntoElement, aside: f32) -> Cut {
    Cut { below: true, aside: px(aside), up: px(0.), round: radius(CARD_RADIUS), child: el.into_any_element() }
}

/// The same inside of the line around the card.
pub fn cut_below_in_line(el: impl IntoElement, aside: f32) -> Cut {
    let line = hairline_w();
    Cut { up: px(line), round: inner_radius(), ..cut_below(el, aside + line) }
}

/// What fills a card to its lower end, inside of its border.
pub fn cut_to_border(el: impl IntoElement) -> Cut {
    Cut { round: inner_radius(), ..cut_below(el, 0.) }
}

/// What goes to the upper end of a view that the card goes on above.
pub fn cut_above(el: impl IntoElement, aside: f32) -> Cut {
    Cut { below: false, ..cut_below(el, aside) }
}

fn inner_radius() -> Pixels {
    (radius(CARD_RADIUS) - px(hairline_w())).max(px(0.))
}

/// Tells where its child is. It takes no part in the layout: it is its child's box.
pub struct Card {
    cards: Cards,
    file: Option<usize>,
    child: AnyElement,
}

/// Paints its child inside of two round corners only, at its lower or its upper end. In the layout, it is its
/// child's box too.
pub struct Cut {
    below: bool,
    /// How far in the corners are from the child's sides, and from its lower end.
    aside: Pixels,
    up: Pixels,
    round: Pixels,
    child: AnyElement,
}

impl Element for Card {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let bounds = bounds.intersect(&window.content_mask().bounds);
        if !bounds.is_empty() {
            self.cards.0.borrow_mut().push(Seen { bounds, file: self.file });
        }
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}

impl Element for Cut {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let [left, right] = [bounds.left() + self.aside, bounds.right() - self.aside];
        // However low the child is: it can be cut at both ends, by two of these.
        let high = bounds.size.height.max(self.round * 2.);
        let (top, round) = match self.below {
            true => (bounds.bottom() - self.up - high, Corners { bottom_left: self.round, bottom_right: self.round, ..Corners::default() }),
            false => (bounds.top(), Corners { top_left: self.round, top_right: self.round, ..Corners::default() }),
        };
        let cut = Bounds::from_corners(point(left, top), point(right, top + high));
        window.with_rounded_mask(cut, round, |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_render::{Painted, Renderer, drawn_by, renderers};
    use gpui::{AppContext, BoxShadow, ParentElement, RenderImage, UnderlineStyle, black, div, hsla, linear_color_stop, linear_gradient, size, white};
    use image::RgbaImage;
    use std::sync::Arc;

    type Paint = fn(Bounds<Pixels>, &mut Window, &mut App);

    const WINDOW: [f32; 2] = [140., 100.];

    /// Where the mask of the tests is, not on whole pixels: its corners are of four sizes.
    fn mask() -> (Bounds<Pixels>, Corners<Pixels>) {
        (Bounds::new(point(px(20.3), px(11.6)), size(px(93.), px(71.))), Corners { top_left: px(14.), top_right: px(0.), bottom_right: px(33.), bottom_left: px(9.5) })
    }

    fn picture() -> Arc<RenderImage> {
        let image = RgbaImage::from_fn(64, 64, |x, y| image::Rgba([(x * 4) as u8, (y * 4) as u8, ((x / 8 + y / 8) % 2 * 200) as u8, 255]));
        Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
    }

    /// Lines of it, none over another.
    fn text(says: &str, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        for row in 0..5 {
            let run = gpui::TextRun { len: says.len(), font: window.text_style().font(), color: hsla(0.1, 0.9, 0.4, 1.), background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(says.to_owned().into(), px(12.), &[run], None);
            let _ = line.paint(bounds.origin + point(px(0.), px(row as f32 * 15. - 1.)), px(15.), gpui::TextAlign::Left, None, window, cx);
        }
    }

    /// All that can be painted, over as much as the mask has: each by itself.
    const CONTENT: [(&str, Paint); 9] = [
        ("a plain box", |b, window, _| window.paint_quad(fill(b, hsla(0.6, 0.8, 0.4, 0.5)))),
        ("a gradient", |b, window, _| window.paint_quad(fill(b, linear_gradient(30., linear_color_stop(gpui::red(), 0.), linear_color_stop(gpui::blue(), 1.))))),
        ("a box with round corners and a border", |b, window, _| {
            window.paint_quad(outline(b.inset(px(2.)), hsla(0.3, 1., 0.3, 1.), BorderStyle::Dashed).border_widths(px(5.)).corner_radii(px(8.)));
        }),
        ("a shadow", |b, window, _| {
            let shadow = BoxShadow { color: hsla(0., 0., 0., 0.7), offset: point(px(3.), px(5.)), blur_radius: px(6.), spread_radius: px(-12.), inset: false };
            window.paint_drop_shadows(b, Corners::all(px(8.)), &[shadow]);
        }),
        ("underlines", |b, window, _| {
            for (k, wavy) in [true, false, true, false, true, false].into_iter().enumerate() {
                window.paint_underline(b.origin + point(px(0.), px(k as f32 * 12. + 2.)), b.size.width, &UnderlineStyle { thickness: px(2.), color: Some(gpui::red()), wavy });
            }
        }),
        ("a path", |b, window, _| {
            let mut path = gpui::PathBuilder::stroke(px(9.));
            path.move_to(b.origin);
            path.line_to(b.bottom_right());
            path.line_to(b.top_right());
            path.line_to(b.bottom_left());
            window.paint_path(path.build().unwrap(), gpui::blue());
        }),
        ("an image", |b, window, _| {
            let _ = window.paint_image(b, b, Corners::default(), picture(), 0, false);
        }),
        ("letters", |b, window, cx| text("WM@#WM@#WM@#", b, window, cx)),
        ("pictures in a text", |b, window, cx| text("\u{1F600}\u{1F680}\u{1F600}\u{1F680}\u{1F600}\u{1F680}\u{1F600}", b, window, cx)),
    ];

    /// The whole window in `color`.
    fn all(color: Hsla, window: &Window) -> gpui::PaintQuad {
        fill(Bounds::new(point(px(0.), px(0.)), window.viewport_size()), color)
    }

    /// What `paint` paints on white.
    fn drawn(renderer: Renderer, paint: impl Fn(&mut Window, &mut App) + Clone + 'static) -> RgbaImage {
        let on_white = move |window: &mut Window, cx: &mut App| {
            window.paint_quad(all(white(), window));
            paint(window, cx);
        };
        drawn_by(renderer, WINDOW[0], WINDOW[1], |_| (), |_, _| Painted(on_white)).0
    }

    /// How much of each pixel is inside of the mask, as the renderer draws a box with such corners.
    fn inside(renderer: Renderer) -> Vec<f32> {
        let (bounds, round) = mask();
        let white = drawn(renderer, move |window, _| {
            window.paint_quad(all(black(), window));
            window.paint_quad(fill(bounds, white()).corner_radii(round));
        });
        white.pixels().map(|p| f32::from(p.0[0]) / 255.).collect()
    }

    /// The furthest that `cut` is, at any place, from `whole` seen through `inside` over white.
    fn off(cut: &RgbaImage, whole: &RgbaImage, inside: &[f32]) -> (f32, usize) {
        let at = |(k, (cut, whole)): (usize, (&image::Rgba<u8>, &image::Rgba<u8>))| {
            let of = |c: usize| (255. + (f32::from(whole.0[c]) - 255.) * inside[k] - f32::from(cut.0[c])).abs();
            (of(0).max(of(1)).max(of(2)), k)
        };
        cut.pixels().zip(whole.pixels()).enumerate().map(at).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
    }

    /// Everything that is painted in a mask is as it is without it, seen through a box with such corners: no
    /// pixel is missing, and none painted twice.
    #[test]
    fn what_is_in_a_mask_is_cut_as_a_box_with_such_corners_is_drawn() {
        for (which, renderer) in renderers().into_iter().enumerate() {
            let inside = inside(renderer);
            assert!(inside.iter().any(|&i| i > 0.1 && i < 0.9) && inside.contains(&1.) && inside.contains(&0.));
            for (what, paint) in CONTENT {
                for fades in [false, true] {
                    let content = move |window: &mut Window, cx: &mut App| {
                        let bounds = mask().0;
                        match fades {
                            true => window.with_fading_ends(bounds, px(20.), px(30.), |window| paint(bounds, window, cx)),
                            false => paint(bounds, window, cx),
                        }
                    };
                    let whole = drawn(renderer, content);
                    let cut = drawn(renderer, move |window, cx| {
                        let (bounds, round) = mask();
                        window.with_rounded_mask(bounds, round, |window| content(window, cx));
                    });
                    assert!(whole.pixels().any(|p| p.0 != [255; 4]), "{what} is there");
                    let (by, at) = off(&cut, &whole, &inside);
                    // Colors are rounded in each of the two.
                    assert!(by <= 3., "renderer {which}: {what}, fading={fades}, is off by {by} at {}, {}", at % whole.width() as usize, at / whole.width() as usize);
                }
            }
        }
    }

    /// One in another shows what is inside of both, and after them nothing is cut.
    #[test]
    fn masks_add_up_and_end() {
        for renderer in renderers() {
            let [upper, lower] = [[0., 60.], [40., 100.]].map(|[a, b]| Bounds::from_corners(point(px(30.), px(a)), point(px(110.), px(b))));
            let round = Corners::all(px(20.));
            let one = |bounds: Bounds<Pixels>| drawn(renderer, move |window, _| {
                let quad = all(black(), window);
                window.with_rounded_mask(bounds, round, |window| window.paint_quad(quad));
            });
            let both = drawn(renderer, move |window, _| {
                let quad = all(black(), window);
                window.with_rounded_mask(upper, round, |window| window.with_rounded_mask(lower, round, |window| window.paint_quad(quad)));
            });
            for ((a, b), both) in one(upper).pixels().zip(one(lower).pixels()).zip(both.pixels()) {
                let darkness = |p: &image::Rgba<u8>| 1. - f32::from(p.0[0]) / 255.;
                assert!((darkness(a) * darkness(b) - darkness(both)).abs() < 0.02, "{a:?} and {b:?} are {both:?}");
            }
            let after = drawn(renderer, move |window, _| {
                window.with_rounded_mask(upper, round, |_| ());
                let quad = all(black(), window);
                window.paint_quad(quad);
            });
            assert!(after.pixels().all(|p| p.0 == [0, 0, 0, 255]));
        }
    }

    /// What a card is filled with, its edge and what is cut to it have the same outline, on any screen and however
    /// little of the card is in view.
    #[test]
    fn a_card_and_what_is_cut_to_it_have_one_outline() {
        struct Shown(bool, f32);
        impl gpui::Render for Shown {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                let Shown(cut, high) = *self;
                let card = div().absolute().left(px(10.)).right(px(10.)).top(px(7.3)).h(px(high));
                let all = div().relative().size_full().bg(white());
                let filled = || div().size_full().bg(black());
                match cut {
                    true => all.child(card.child(cut_above(cut_below(filled(), 0.), 0.))),
                    false => all.child(card.child(canvas(|_, _, _| (), |bounds, _, window, _| {
                        let round = radius(CARD_RADIUS);
                        glass::rounded(bounds, round, window, |bounds, window| window.paint_quad(fill(bounds, black()).corner_radii(round)));
                    }).size_full())),
                }
            }
        }
        for renderer in renderers() {
            let mut cx = crate::test_render::context(renderer);
            for (scale, high) in [1., 1.25, 1.5, 2.].into_iter().flat_map(|s| [2., 9.4, 20., 28., 31.7, 60.].map(|h| (s, h))) {
                let [cut, filled] = [true, false].map(|cut| {
                    let window = cx.open_window(size(px(WINDOW[0]), px(WINDOW[1])), |_, cx| cx.new(|_| Shown(cut, high))).unwrap();
                    cx.simulate_window_scale_factor_change(window.into(), scale);
                    cx.run_until_parked();
                    cx.capture_screenshot(window.into()).unwrap()
                });
                assert!(cut.pixels().any(|p| p.0[0] < 20), "{high} at {scale}: there is some of it");
                // Where a corner of each end goes through a pixel, as in the middle of a low card, less is left of it.
                let middle = (7.3 + high / 2.) * scale;
                let meet = |y: u32| high < 2. * CARD_RADIUS && (y as f32 + 0.5 - middle).abs() < 1.6;
                let off = |(x, y, a): (u32, u32, &image::Rgba<u8>)| (a.0[0].abs_diff(filled.get_pixel(x, y).0[0]) > if meet(y) { 64 } else { 2 }).then_some([x, y]);
                let off: Vec<_> = cut.enumerate_pixels().filter_map(off).collect();
                assert!(off.is_empty(), "{high} high at {scale} pixels to a point: not the same at {off:?}");
            }
        }
    }

    /// A card by itself over a gray background, as it fades in: with its shadow as that is painted here, with one that
    /// is painted whole, or with none.
    #[derive(Clone, Copy)]
    struct Shadowed {
        shadow: Option<Shadow>,
        card: Bounds<Pixels>,
        shows: f32,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Shadow {
        Here,
        Whole,
    }

    impl gpui::Render for Shadowed {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let Shadowed { shadow, card, shows } = *self;
            let all = |paint: fn(Bounds<Pixels>, &mut Window)| canvas(|_, _, _| (), move |_, _, window, _| paint(card, window)).absolute().inset_0();
            let faded = || div().absolute().inset_0().opacity(shows);
            let shadow = shadow.map(|s| match s {
                Shadow::Here => faded().child(Cards(Rc::new(RefCell::new(vec![Seen { bounds: card, file: None }]))).shadows()),
                Shadow::Whole => faded().child(all(|card, window| window.paint_drop_shadows(card, Corners::all(radius(CARD_RADIUS).min(card.size.height / 2.)), &glass::card_shadow()))),
            });
            let page = all(|card, window| {
                let round = radius(CARD_RADIUS);
                glass::rounded(card, round, window, |bounds, window| window.paint_quad(fill(bounds, gpui::blue()).corner_radii(round)));
            });
            div().relative().size_full().bg(hsla(0., 0., 0.9, 1.)).children(shadow).child(faded().child(page))
        }
    }

    /// Around a card there is as much of its shadow as if it was painted whole, and under the card, which can be seen
    /// through while it fades in, there is none: on any screen, and wherever the card is on its pixels.
    #[test]
    fn a_card_has_all_of_its_shadow_around_it_and_none_under_it() {
        let mut wrong = Vec::new();
        for (by, renderer) in renderers().into_iter().enumerate() {
            let mut cx = crate::test_render::context(renderer);
            cx.update(|cx| crate::backdrop::show_plain([230; 3], cx));
            for scale in [1., 1.25, 1.5, 1.75, 2.] {
                for (top, high) in [(30., 41.), (31., 64.), (34., 24.), (50., 9.)] {
                    let card = Bounds::new(point(px(40.), px(top)), size(px(70.), px(high))).map(|p| px((f32::from(p) * scale).round() / scale));
                    for shows in [1., 0.4] {
                        let [here, whole, without] = [Some(Shadow::Here), Some(Shadow::Whole), None].map(|shadow| {
                            let window = cx.open_window(size(px(160.), px(130.)), |_, cx| cx.new(|_| Shadowed { shadow, card, shows })).unwrap();
                            cx.simulate_window_scale_factor_change(window.into(), scale);
                            cx.run_until_parked();
                            cx.capture_screenshot(window.into()).unwrap()
                        });
                        let (mut around, mut off) = (0, Vec::new());
                        for (x, y, p) in here.enumerate_pixels() {
                            // To the left there is a panel beyond that.
                            if (x as f32) < (f32::from(card.left()) - CARD_GAP - CARD_RADIUS) * scale + 1. {
                                continue;
                            }
                            let [whole, without] = [&whole, &without].map(|i| i.get_pixel(x, y));
                            // The card's own color is blue alone, and where there is less of it is its edge.
                            let (card, beside) = (without.0[0], without.0[0] == without.0[2]);
                            let full = card <= ((1. - shows) * 230.).ceil() as u8;
                            let as_it_is_to_be = if beside { whole } else if full { without } else { continue };
                            around += usize::from(beside && whole != without);
                            if (0..3).any(|k| p.0[k].abs_diff(as_it_is_to_be.0[k]) > 1) {
                                off.push(format!("{x}, {y}: {p:?}, not {as_it_is_to_be:?}"));
                            }
                        }
                        assert!(around > 500, "there is a shadow: {around}");
                        if !off.is_empty() {
                            wrong.push(format!("renderer {by}, from {top} to {} at {scale} pixels to a point, shown {shows}: {} pixels are off, {:?}", top + high, off.len(), &off[..off.len().min(3)]));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// What no corner goes through costs nothing more, and a plain box at a corner neither.
    #[test]
    fn only_what_a_corner_goes_through_is_drawn_in_parts() {
        let quads = |paint: fn(&mut Window, Bounds<Pixels>)| {
            let mut cx = crate::test_render::context(crate::system::renderer);
            let count = |cx: &mut gpui::HeadlessAppContext, masked: bool| {
                let window = cx.open_window(size(px(WINDOW[0]), px(WINDOW[1])), |_, cx| cx.new(|_| Painted(move |window: &mut Window, _: &mut App| {
                    let (bounds, round) = mask();
                    match masked {
                        true => window.with_rounded_mask(bounds, round, |window| paint(window, bounds)),
                        false => window.with_content_mask(Some(ContentMask { bounds }), |window| paint(window, bounds)),
                    }
                }))).unwrap();
                cx.run_until_parked();
                cx.update(|cx| window.update(cx, |_, window, _| window.painted_quads().len())).unwrap()
            };
            [count(&mut cx, false), count(&mut cx, true)]
        };
        let [plain, cut] = quads(|window, b| (0..7).for_each(|row| window.paint_quad(fill(Bounds::new(b.origin + point(px(0.), px(row as f32 * 10.)), size(b.size.width, px(10.))), gpui::red()))));
        assert_eq!((plain, cut), (7, 7), "rows");
        let [plain, cut] = quads(|window, b| window.paint_quad(fill(b.inset(px(15.)), linear_gradient(0., linear_color_stop(gpui::red(), 0.), linear_color_stop(gpui::blue(), 1.)))));
        assert_eq!((plain, cut), (1, 1), "away from the corners");
        let [plain, cut] = quads(|window, b| window.paint_quad(fill(b, linear_gradient(0., linear_color_stop(gpui::red(), 0.), linear_color_stop(gpui::blue(), 1.)))));
        assert!(plain == 1 && cut < 400, "a gradient at the corners is in {cut} parts");
    }
}

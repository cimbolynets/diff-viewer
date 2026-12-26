//! The glass look: what the window's parts are made of. Over a background (`backdrop.rs`)
//! lie panes of glass: panels, dialogs, and the capsules of the bars' controls. A [`Pane`]
//! shows the background under a tint that keeps text readable: clear in panels and capsules,
//! blurred in what floats. Its rim is a lens, which bends what is behind it, and its edge is
//! lit from above. Code is on solid cards.
//!
//! With the desktop as the background the window is see-through instead, over a blur macOS
//! makes of it. Panels and controls are translucent then; what floats over the window is
//! solid: its own content can't be blurred, so text would show through.
//!
//! Glass hides nothing, so what scrolls under a pinned row is clipped there instead.

use crate::backdrop::{self, Images};
use crate::theme::*;
use gpui::{
    AnyElement, App, Background, BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Element, ElementId, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, ScrollHandle, Styled, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, outline, point, px, size, white,
};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Between the panels, the cards and the window's edges.
pub const GAP: f32 = 8.;
/// The corners of what lies or floats on the background, and of a row or a card in it.
pub const SURFACE_RADIUS: f32 = 14.;
pub const ROW_RADIUS: f32 = 9.;

/// macOS's "Reduce transparency", as of this frame: glass is solid then.
static SOLID: AtomicBool = AtomicBool::new(false);

/// What everything lies on, the size of the window.
pub fn ground(window: &Window, cx: &App) -> impl IntoElement {
    SOLID.store(crate::os::reduce_transparency(), Relaxed);
    let mut under = ca(GROUND);
    // In full screen there is no desktop behind the window.
    if window.is_fullscreen() || SOLID.load(Relaxed) || !over_desktop(cx) {
        under.a = 1.;
    }
    div().absolute().inset_0().bg(under).child(
        canvas(
            |_, _, _| (),
            |bounds, _, window, cx| {
                if let Some(Images { sharp, .. }) = backdrop::shown(cx) {
                    let (image, at) = (sharp.clone(), backdrop::cover(sharp, window, cx));
                    let _ = window.paint_image(bounds, at, Corners::default(), image, 0, false);
                }
            },
        )
        .size_full(),
    )
}

fn over_desktop(cx: &App) -> bool {
    *crate::settings::settings(cx).background(is_light()) == backdrop::Background::Desktop
}

fn shadow(y: f32, blur: f32, spread: f32, color: Tone) -> BoxShadow {
    BoxShadow { color: ca(color), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(spread), inset: false }
}

/// Light on the upper edge, inside.
fn shine(color: Tone) -> BoxShadow {
    BoxShadow { inset: true, ..shadow(1., 0., 0., color) }
}

/// Under the diff's cards.
pub fn card_shadow() -> Vec<BoxShadow> {
    vec![shadow(4., 16., -4., SHADOW_CARD)]
}

/// What a pane is for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Panel,
    /// Around a control on the background.
    Capsule,
    /// A capsule in a strip that scrolls: the strip would cut its shadow (see [`strip_shadows`]).
    Tab,
    /// Floats over the window: dialogs, menus, pickers.
    Popover,
    /// One row high, floating: the find bar, a tooltip.
    Bar,
    /// From one side of the window to the other.
    Strip,
    /// The head of a card, rounded where the card is: the card's code under it is solid.
    Head,
}

impl Kind {
    fn tint(self) -> Hsla {
        let mut tint = ca(match self {
            Kind::Panel => TINT_PANEL,
            Kind::Capsule | Kind::Tab | Kind::Head => TINT_CAPSULE,
            Kind::Popover | Kind::Bar => TINT_POPOVER,
            Kind::Strip => TINT_STRIP,
        });
        if SOLID.load(Relaxed) {
            tint.a = 1.;
        }
        tint
    }

    /// What is behind it is blurred.
    fn is_frosted(self) -> bool {
        matches!(self, Kind::Popover | Kind::Bar | Kind::Strip)
    }

    /// How wide the rim is that bends what is behind it. A head is too low and wide for one: all
    /// of it would be smeared.
    fn rim(self) -> f32 {
        match self {
            Kind::Capsule | Kind::Tab | Kind::Bar => 11.,
            Kind::Panel | Kind::Popover => 9.,
            Kind::Head | Kind::Strip => 0.,
        }
    }

    fn light(self) -> Light {
        let by = |dark: f32, light: f32| if is_light() { light } else { dark };
        let sheen = by(0.05, 0.2);
        match self {
            Kind::Capsule | Kind::Tab | Kind::Bar => Light { top: by(0.2, 1.), reach: 0.7, bottom: by(0.07, 0.95), glow: by(0.035, 0.5), sheen },
            // Fainter in the dark look: a long edge is seen more than a short one.
            Kind::Popover => Light { top: by(0.12, 1.), reach: by(0.5, 0.7), bottom: by(0.04, 0.95), glow: by(0.015, 0.5), sheen },
            Kind::Panel => Light { sheen: 0., ..Kind::Popover.light() },
            Kind::Head => Light { top: by(0.2, 1.), reach: 0.7, ..Light::default() },
            Kind::Strip => Light::default(),
        }
    }

    fn shadows(self) -> Vec<BoxShadow> {
        match self {
            Kind::Panel => vec![shadow(6., 20., -6., SHADOW_CARD)],
            Kind::Capsule => vec![shadow(2., 8., -1., SHADOW_CONTROL)],
            Kind::Popover => vec![shadow(2., 8., 0., SHADOW_CONTROL), shadow(20., 56., -10., SHADOW_POPOVER)],
            Kind::Bar => vec![shadow(3., 14., -2., SHADOW_POPOVER)],
            Kind::Strip | Kind::Tab | Kind::Head => Vec::new(),
        }
    }

    fn corners(self, bounds: &Bounds<Pixels>) -> Corners<Pixels> {
        match self {
            Kind::Panel | Kind::Popover => Corners::all(px(SURFACE_RADIUS)),
            Kind::Capsule | Kind::Tab | Kind::Bar => Corners::all(bounds.size.width.min(bounds.size.height) / 2.),
            Kind::Strip => Corners::all(px(0.)),
            Kind::Head => {
                let r = px(crate::diff_pane::CARD_RADIUS - 1.);
                Corners { top_left: r, top_right: r, bottom_right: px(0.), bottom_left: px(0.) }
            }
        }
    }

    fn radius(self, bounds: &Bounds<Pixels>) -> Pixels {
        self.corners(bounds).top_left
    }
}

/// The light on a pane: how white it makes it, from 0 to 1.
#[derive(Default)]
struct Light {
    /// Its outermost pixel, from above, and how far down that reaches.
    top: f32,
    reach: f32,
    /// The same pixel, from below.
    bottom: f32,
    /// Along the inside of the edge.
    glow: f32,
    /// Its upper part.
    sheen: f32,
}

/// Glass under an element, as large as it is.
pub struct Pane {
    kind: Kind,
    child: AnyElement,
}

/// A panel.
pub fn panel(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::Panel, child: edged(el).rounded(px(SURFACE_RADIUS)).into_any_element() }
}

/// Under a control that lies on the background, which keeps its own look.
pub fn capsule(el: impl IntoElement) -> Pane {
    Pane { kind: Kind::Capsule, child: el.into_any_element() }
}

/// A capsule in a strip that scrolls.
pub fn tab(el: impl IntoElement) -> Pane {
    Pane { kind: Kind::Tab, child: el.into_any_element() }
}

/// The shadows of the `n` capsules in the strip that `scroll` scrolls; goes behind the strip, which
/// cuts all that is in it to its box.
pub fn strip_shadows(scroll: &ScrollHandle, n: usize) -> impl IntoElement {
    let scroll = scroll.clone();
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            if backdrop::shown(cx).is_none() {
                return;
            }
            let (at, shadows) = (scroll.offset(), Kind::Capsule.shadows());
            let clip = shadow_clip(window.content_mask().bounds, scroll.bounds(), at.x, scroll.max_offset().x);
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                for tab in (0..n).filter_map(|i| scroll.bounds_for_item(i)) {
                    let tab = tab + at;
                    window.paint_drop_shadows(tab, Corners::all(Kind::Capsule.radius(&tab)), &shadows);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Where the shadows of what is in `strip` show in `all`: around it, but not on a side where more
/// of it is scrolled out of view.
fn shadow_clip(all: Bounds<Pixels>, strip: Bounds<Pixels>, offset: Pixels, max: Pixels) -> Bounds<Pixels> {
    let more = |by: Pixels| by > px(0.5);
    let left = if more(-offset) { strip.left() } else { all.left() };
    let right = if more(max + offset) { strip.right() } else { all.right() };
    Bounds::from_corners(point(left, all.top()), point(right.max(left), all.bottom()))
}

/// What floats over the window: dialogs, menus, pickers.
pub fn popover(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::Popover, child: edged(el).rounded(px(SURFACE_RADIUS)).into_any_element() }
}

/// A floating bar one row high: the find bar, a tooltip.
pub fn bar(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::Bar, child: edged(el).rounded_full().into_any_element() }
}

/// A bar of the window with text in it.
pub fn strip(el: impl IntoElement) -> Pane {
    Pane { kind: Kind::Strip, child: el.into_any_element() }
}

/// The head of a card, as glass.
pub fn head(el: impl IntoElement) -> Pane {
    Pane { kind: Kind::Head, child: el.into_any_element() }
}

/// A few words on the background; any fainter they couldn't be read on clear glass.
pub fn label(text: impl IntoElement) -> Pane {
    capsule(div().px(px(12.)).py(px(5.)).text_color(c(FG_MUTED)).child(text))
}

/// With room for the edge its pane paints.
fn edged<E: Styled>(el: E) -> E {
    el.border_1().border_color(ca(CLEAR))
}

/// How a rim bends what is behind it: at the very edge the image is moved by this much (points),
/// and less and less further in, in so many steps.
const BEND: f32 = 26.;
const STEPS: usize = 18;

impl Pane {
    fn paint_glass(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let (kind, corners) = (self.kind, self.kind.corners(&bounds));
        let Some(images) = backdrop::shown(cx) else { return self.paint_plain(bounds, window) };
        let image = if kind.is_frosted() { &images.frost } else { &images.clear }.clone();
        let at = backdrop::cover(&image, window, cx);
        let show = |(shape, corners): Shape, at: Bounds<Pixels>, window: &mut Window| {
            let _ = window.paint_image(shape, at, corners, image.clone(), 0, false);
        };
        let tint = kind.tint();
        if kind == Kind::Strip {
            show((bounds, corners), at, window);
            return window.paint_quad(fill(bounds, tint));
        }
        let mut shadows = kind.shadows();
        if kind != Kind::Head {
            shadows.push(shadow(0., 0., 0.5, GLASS_LINE));
        }
        window.paint_drop_shadows(bounds, corners, &shadows);

        let Layers { rings, middle, inner } = layers(kind, bounds);
        let light = kind.light();
        let lit = |angle: f32, from: f32, to: f32, reach: f32| {
            let stop = |by: f32, at: f32| linear_color_stop(white().opacity(by), at);
            linear_gradient(angle, stop(from, 0.), stop(to, reach))
        };
        around(bounds, window, |window| {
            show((bounds, corners), bent(at, bounds, if rings.is_empty() { 0. } else { BEND }), window);
            for ground in [tint.into(), lit(172., light.top, light.top * 0.12, light.reach), lit(352., light.bottom, 0., 0.45)] {
                let ground: Background = ground;
                window.paint_quad(fill(bounds, ground).corner_radii(corners));
            }
            for &(ring, bend) in &rings {
                show(ring, bent(at, ring.0, bend), window);
            }
        });
        show(middle, at, window);
        window.paint_quad(fill(inner.0, tint).corner_radii(inner.1));
        if light.sheen > 0. {
            let reach = if kind == Kind::Popover { 0.25 } else { 0.6 };
            window.paint_quad(fill(inner.0, lit(180., light.sheen, 0., reach)).corner_radii(inner.1));
        }
        if light.glow > 0. {
            let glow = BoxShadow { color: white().opacity(light.glow), offset: point(px(0.), px(0.)), blur_radius: px(5.), spread_radius: px(0.5), inset: true };
            around(bounds, window, |window| window.paint_inset_shadows(inner.0, inner.1, &[glow.clone()]));
        }
    }

    /// Without an image to show, as over the desktop: solid if it floats, else the tint of a
    /// panel. A control has a look of its own.
    fn paint_plain(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let (ground, edge) = match self.kind {
            Kind::Popover | Kind::Bar => (c(POPOVER_BG), Some(POPOVER_EDGE)),
            Kind::Panel => (ca(SHEET), Some(GLASS_EDGE)),
            Kind::Head => (ca(SHEET), None),
            Kind::Capsule | Kind::Tab | Kind::Strip => return,
        };
        let corners = self.kind.corners(&bounds);
        if ground.a == 1. {
            window.paint_drop_shadows(bounds, corners, &self.kind.shadows());
        }
        window.paint_quad(fill(bounds, ground).corner_radii(corners));
        if let Some(edge) = edge {
            let (inner, round) = inset(bounds, corners, 1.);
            window.paint_inset_shadows(inner, round, &[shine(GLASS_SHINE)]);
            window.paint_quad(outline(bounds, ca(edge), BorderStyle::Solid).corner_radii(corners));
        }
    }
}

/// How far in from the edge of a pane its rim, its corners and its glow are seen.
const EDGE: f32 = 16.;

/// Paints what shows only along the edge of `bounds`: a large pane is painted there alone, in four
/// strips, as the layers of a rim are many and what they have in the middle is covered.
fn around(bounds: Bounds<Pixels>, window: &mut Window, mut paint: impl FnMut(&mut Window)) {
    match strips(bounds) {
        Some(strips) => strips.into_iter().for_each(|bounds| window.with_content_mask(Some(ContentMask { bounds }), &mut paint)),
        None => paint(window),
    }
}

/// The edge of a large pane: above its middle, below, on the left and on the right. They meet at
/// whole points, for no pixel to be in two.
fn strips(pane: Bounds<Pixels>) -> Option<[Bounds<Pixels>; 4]> {
    if pane.size.width.min(pane.size.height) < px(EDGE * 4.) {
        return None;
    }
    let (all, middle) = (pane.dilate(px(1.)), pane.inset(px(EDGE)));
    let (left, top, right, bottom) = (middle.left().floor(), middle.top().floor(), middle.right().ceil(), middle.bottom().ceil());
    Some([
        Bounds::from_corners(all.origin, point(all.right(), top)),
        Bounds::from_corners(point(all.left(), bottom), all.bottom_right()),
        Bounds::from_corners(point(all.left(), top), point(left, bottom)),
        Bounds::from_corners(point(right, top), point(all.right(), bottom)),
    ])
}

type Shape = (Bounds<Pixels>, Corners<Pixels>);

/// A shape as far inside another on every side, its corners around the same points.
fn inset(bounds: Bounds<Pixels>, corners: Corners<Pixels>, by: f32) -> Shape {
    (bounds.inset(px(by)), corners.map(|r| (*r - px(by)).max(px(0.))))
}

/// What is inside a pane's outermost pixel: the rings of its rim, each over the one before, with
/// how much it bends what is behind it, and the middle, where that is seen as it is. The tint is
/// over all of it (`inner`).
struct Layers {
    rings: Vec<(Shape, f32)>,
    middle: Shape,
    inner: Shape,
}

fn layers(kind: Kind, bounds: Bounds<Pixels>) -> Layers {
    let inside = |by: f32| inset(bounds, kind.corners(&bounds), by);
    // A low pane keeps some of its middle.
    let rim = kind.rim().min(f32::from(bounds.size.width.min(bounds.size.height)) / 2. - 3.);
    let steps = if rim > 1. { STEPS } else { 0 };
    let ring = |i: usize| {
        let t = i as f32 / STEPS as f32;
        (inside(1. + t * (rim - 1.)), BEND * (1. - t).powi(2))
    };
    Layers { rings: (0..steps).map(ring).collect(), middle: inside(rim.max(1.)), inner: inside(1.) }
}

/// The image at `at` stretched around the middle of `pane`, so that along the pane's edges it
/// shows what is `by` points further in.
fn bent(at: Bounds<Pixels>, pane: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    let axis = |from: Pixels, len: Pixels, mid: Pixels, half: Pixels| {
        let k = 1. + by / f32::from(half).max(by);
        (mid + (from - mid) * k, len * k)
    };
    let (mid, half) = (pane.center(), pane.size / 2.);
    let (x, w) = axis(at.origin.x, at.size.width, mid.x, half.width);
    let (y, h) = axis(at.origin.y, at.size.height, mid.y, half.height);
    Bounds::new(point(x, y), size(w, h))
}

/// Takes no part in the layout: it is its child's box.
impl Element for Pane {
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

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_glass(bounds, window, cx);
        self.child.paint(window, cx);
    }
}

pub trait Glass: Styled + Sized {
    /// A button or chip with an outline.
    fn glass_button(self) -> Self {
        self.rounded_full()
            .border_1()
            .border_color(ca(GLASS_BUTTON_EDGE))
            .bg(ca(GLASS_BUTTON))
            .shadow(vec![shine(GLASS_SHINE), shadow(1., 3., 0., SHADOW_CONTROL)])
    }

    /// Such a button on clear glass, whose own light tells where it is: fainter, but while what it
    /// opens is `open`.
    fn on_clear(self, open: bool) -> Self {
        if !backdrop::is_shown() {
            return self;
        }
        let s = self.shadow(Vec::new());
        if open { s } else { s.border_color(ca(CLEAR_BUTTON_EDGE)).bg(ca(CLEAR_BUTTON)) }
    }

    /// A text field.
    fn glass_field(self, focused: bool) -> Self {
        self.rounded_full().border_1().border_color(if focused { c(ACCENT) } else { ca(GLASS_FIELD_EDGE) }).bg(ca(GLASS_FIELD))
    }

    /// Behind the segments of a segmented control.
    fn glass_track(self) -> Self {
        self.rounded_full().border_1().border_color(ca(GLASS_TRACK_EDGE)).bg(ca(GLASS_TRACK))
    }

    fn glass_segment(self, on: bool) -> Self {
        let s = self.rounded_full();
        if !on {
            return s.bg(ca(CLEAR));
        }
        // White on white is told by its shadow.
        let under = is_light().then(|| shadow(1., 4., 0., SHADOW_CONTROL));
        s.bg(ca(GLASS_ON)).shadow([shine(GLASS_SHINE)].into_iter().chain(under).collect())
    }

    /// A tab of the title bar.
    fn glass_tab(self, on: bool) -> Self {
        let s = self.glass_segment(on).border_1();
        // In the dark look the light on its capsule's edge is enough, where there is a capsule.
        s.border_color(ca(if on && (is_light() || !backdrop::is_shown()) { GLASS_EDGE } else { CLEAR }))
    }

    /// A row of a list.
    fn glass_row(self, on: bool) -> Self {
        let s = self.rounded(px(ROW_RADIUS));
        if on { s.bg(ca(SELECTION)).shadow(vec![shine(ROW_SHINE)]) } else { s }
    }

    /// A key on the keyboard.
    fn glass_key(self) -> Self {
        self.rounded(px(crate::ui::TAG_RADIUS)).border_1().border_color(ca(GLASS_KEY_EDGE)).bg(ca(GLASS_KEY))
    }
}

impl<T: Styled + Sized> Glass for T {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pane's corners show one arc: none of its layers reaches past the pane's rounded edge
    /// (an inner shape is inside if its corners are at least as round as the edge's, less what
    /// it is inset by), and the tint is the pane's own shape.
    #[test]
    fn no_layer_of_a_pane_shows_past_its_rounded_edge() {
        let at = |w: f32, h: f32| Bounds::new(point(px(40.), px(60.)), size(px(w), px(h)));
        let kinds = [
            (Kind::Capsule, at(28., 28.)),
            (Kind::Capsule, at(180., 28.)),
            (Kind::Tab, at(160., 30.)),
            (Kind::Bar, at(220., 36.)),
            (Kind::Panel, at(320., 700.)),
            (Kind::Popover, at(480., 300.)),
            (Kind::Head, at(900., 40.)),
            (Kind::Strip, at(1200., 44.)),
        ];
        for (kind, bounds) in kinds {
            let edge = kind.corners(&bounds);
            let Layers { rings, middle, inner } = layers(kind, bounds);
            assert_eq!((middle.0.center(), inner.0), (bounds.center(), bounds.inset(px(1.))), "{kind:?}");
            assert_eq!(rings.len(), if matches!(kind, Kind::Head | Kind::Strip) { 0 } else { STEPS }, "{kind:?}");
            assert!(rings.is_sorted_by(|a, b| a.1 > b.1), "{kind:?}: bends less further in");
            let mut was = 1.;
            for (shape, corners) in rings.iter().map(|r| r.0).chain([middle]) {
                let by = f32::from(shape.origin.x - bounds.origin.x);
                assert!(by >= was - 1e-3 && (shape.origin.y - bounds.origin.y - px(by)).abs() < px(1e-3), "{kind:?}: inset");
                was = by;
                assert!((shape.size.width - bounds.size.width + px(2. * by)).abs() < px(1e-3) && shape.size.height > px(0.), "{kind:?}: inset");
                for (r, round) in [(edge.top_left, corners.top_left), (edge.top_right, corners.top_right), (edge.bottom_right, corners.bottom_right), (edge.bottom_left, corners.bottom_left)] {
                    assert!(f32::from(round) + by >= f32::from(r) - 1e-3, "{kind:?} at {bounds:?}: a layer inset by {by} with corners of {round:?} shows past the edge's {r:?}");
                }
            }
        }
    }

    /// Outside the strips a large pane's rim is painted in, there is only its middle.
    #[test]
    fn the_strips_along_an_edge_hold_the_whole_rim() {
        for (kind, w, h) in [(Kind::Panel, 319.5, 700.), (Kind::Popover, 480., 300.25)] {
            let pane = Bounds::new(point(px(8.25), px(56.)), size(px(w), px(h)));
            let strips = strips(pane).unwrap();
            let (middle, corners) = layers(kind, pane).middle;
            let round = corners.top_left;
            for (x, y) in (0..=w as usize).flat_map(|x| (0..=h as usize).map(move |y| (x, y))) {
                let at = pane.origin + point(px(x as f32), px(y as f32));
                let held = strips.iter().filter(|s| s.contains(&at)).count();
                assert!(held <= 1, "{at:?} is painted twice");
                let plain = middle.inset(round).contains(&at) || (middle.contains(&at) && (at.x > middle.left() + round && at.x < middle.right() - round || at.y > middle.top() + round && at.y < middle.bottom() - round));
                assert!(held == 1 || plain, "{kind:?}: the rim at {at:?} is left out");
            }
        }
        assert!(super::strips(Bounds::new(point(px(0.), px(0.)), size(px(180.), px(28.)))).is_none(), "a control is painted whole");
    }

    #[test]
    fn shadows_are_cut_only_where_more_is_scrolled_out() {
        let of = |x: f32, w: f32| Bounds::new(point(px(x), px(0.)), size(px(w), px(48.)));
        let (all, strip) = (Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(700.))), of(100., 500.));
        let shown = |offset: f32, max: f32| {
            let b = shadow_clip(all, strip, px(offset), px(max));
            assert_eq!((b.top(), b.bottom()), (px(0.), px(700.)), "never below the strip");
            (f32::from(b.left()), f32::from(b.right()))
        };
        assert_eq!(shown(0., 0.), (0., 1000.), "all of them fit");
        assert_eq!(shown(0., 80.), (0., 600.));
        assert_eq!(shown(-40., 80.), (100., 600.));
        assert_eq!(shown(-80., 80.), (100., 1000.));
    }
}

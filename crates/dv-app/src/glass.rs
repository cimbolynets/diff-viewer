//! The glass look: what the window's parts are made of. Over a background (`backdrop.rs`)
//! lie panes of glass: panels, dialogs, and the capsules of the bars' controls. A [`Pane`]
//! shows what is behind it a little blurred, its brightest light held back, under a tint: so
//! text on it can be read. Its rim is a lens, which bends what is behind it, and its edge is
//! lit from above.
//!
//! There are two ways to paint it, which look the same. What lies on the background shows a
//! picture of it that is blurred already, which costs a frame next to nothing. What floats
//! (dialogs, menus, tooltips, the controls over the code) has anything behind it, and blurs
//! what the frame has there.
//!
//! With the desktop as the background the window is see-through instead, over a blur the
//! system makes of it, and what lies on it is translucent.
//!
//! How much of the picture shows follows from what the theme is about. Where the picture goes on behind
//! the code, panels are that same picture without any glass, and the heads of cards, which have to be
//! told from it, are of the clear glass that controls are of. Where code has a plain page, panels and
//! heads are near to plain as well.
//!
//! Glass hides nothing, so what scrolls under a pinned row is clipped there instead.

use crate::backdrop::{self, BLUR, Images};
use crate::patterns::Hold;
use crate::theme::*;
use crate::themes::Behind;
use gpui::{
    AnyElement, App, BackdropGlass, BackdropLight, Background, BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Element, ElementId, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, ScrollHandle, SeeThroughSurfaces, Styled, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, outline, point, px, size, white,
};
use std::cell::Cell;

/// Between the panels, the cards and the window's edges.
pub const GAP: f32 = 8.;
/// The corners of what lies or floats on the background, and of a row or a card in it.
pub const SURFACE_RADIUS: f32 = 14.;
pub const ROW_RADIUS: f32 = 9.;

thread_local! {
    /// Whether the user has windows see-through less, as of this frame: glass is solid then.
    static SOLID: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
pub fn solid() -> bool {
    SOLID.get()
}

/// The corners of what fills the window inside its frame, which is a point wide: nothing cuts what is
/// painted there. Square at the edges of the screen.
pub fn window_corners(window: &Window, cx: &App) -> Corners<Pixels> {
    gpui_component::window_corner_radii(window, cx).map(|r| (*r - px(1.)).max(px(0.)))
}

/// `el`, which fills the window, with the window's corners.
pub fn to_corners<E: Styled>(el: E, window: &Window, cx: &App) -> E {
    let Corners { top_left, top_right, bottom_right, bottom_left } = window_corners(window, cx);
    el.rounded_tl(top_left).rounded_tr(top_right).rounded_br(bottom_right).rounded_bl(bottom_left)
}

/// What everything lies on, the size of the window.
pub fn ground(window: &Window, cx: &App) -> impl IntoElement {
    let desktop = crate::system::desktop();
    let solid = desktop.reduce_transparency();
    if SOLID.replace(solid) != solid {
        // Also what is kept as it was drawn.
        window.on_next_frame(|window, _| window.refresh());
    }
    let mut under = ca(GROUND);
    // In full screen there is no desktop behind the window.
    if window.is_fullscreen() || solid || !over_desktop(cx) || !desktop.blurs_desktop() {
        under.a = 1.;
    }
    let corners = window_corners(window, cx);
    to_corners(div(), window, cx).absolute().inset_0().bg(under).child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                if let Some(Images { sharp, .. }) = backdrop::shown(cx) {
                    let (image, at) = (sharp.clone(), backdrop::cover(sharp, window, cx));
                    let _ = window.paint_image(bounds, at, corners, image, 0, false);
                }
            },
        )
        .size_full(),
    )
}

/// What lies behind the code of a card, as large as the card, in a theme where the picture goes on there.
pub fn page() -> Option<impl IntoElement> {
    (look().behind == Behind::Mural).then(|| {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let corners = Corners::all(radius(SURFACE_RADIUS));
                rounded(bounds, corners.top_left, window, |bounds, window| {
                    if !paint_page(bounds, corners, window, cx) {
                        window.paint_quad(fill(bounds, c(WINDOW_BG)).corner_radii(corners));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    })
}

/// Paints the picture as it is behind code, if there is one.
fn paint_page(bounds: Bounds<Pixels>, corners: Corners<Pixels>, window: &mut Window, cx: &App) -> bool {
    let Some(image) = backdrop::shown(cx).and_then(|i| i.mural.clone()) else { return false };
    let at = backdrop::cover(&image, window, cx);
    let _ = window.paint_image(bounds, at, corners, image, 0, false);
    true
}

/// Has `paint` paint a shape as large as `bounds` with corners of `round`. Lower than two of them, `bounds` is what
/// is in view of something higher: the upper corners are those of its upper end, the lower ones of its lower end.
pub fn rounded(bounds: Bounds<Pixels>, round: Pixels, window: &mut Window, mut paint: impl FnMut(Bounds<Pixels>, &mut Window)) {
    let high = size(bounds.size.width, round * 2.);
    if bounds.size.height >= high.height {
        return paint(bounds, window);
    }
    let middle = window.pixel_snap(bounds.center().y);
    let lower = point(bounds.left(), bounds.bottom() - high.height);
    for (end, from, to) in [(bounds.origin, bounds.top(), middle), (lower, middle, bounds.bottom())] {
        let half = Bounds::from_corners(point(bounds.left(), from), point(bounds.right(), to));
        window.with_content_mask(Some(ContentMask { bounds: half }), |window| paint(Bounds::new(end, high), window));
    }
}

/// Paints the background over so much of the left and the right end of `bounds`, the less the further in:
/// what is there fades out.
pub fn cover_ends(bounds: Bounds<Pixels>, left: Pixels, right: Pixels, window: &mut Window, cx: &App) {
    let Some(Images { sharp, .. }) = backdrop::shown(cx) else { return };
    let (image, at) = (sharp.clone(), backdrop::cover(sharp, window, cx));
    // Whole pixels of the screen, for none to be in two parts.
    let scale = window.scale_factor();
    let step = scale.round().max(1.) / scale;
    let snapped = |p: Pixels| (f32::from(p) * scale).round() / scale;
    let steps = |width: Pixels| (f32::from(width) / step).round() as usize;
    let hidden = |i: usize, of: usize| 1. - (i as f32 + 0.5) / of as f32;
    let (left, right) = (steps(left), steps(right));
    let from_left = (0..left).map(|i| (snapped(bounds.left()) + i as f32 * step, hidden(i, left)));
    let from_right = (0..right).map(|i| (snapped(bounds.right()) - (i + 1) as f32 * step, hidden(i, right)));
    for (from, hidden) in from_left.chain(from_right) {
        let part = Bounds::new(point(px(from), bounds.top()), size(px(step), bounds.size.height));
        window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
            window.with_element_opacity(Some(hidden), |window| {
                let _ = window.paint_image(bounds, at, Corners::default(), image.clone(), 0, false);
            });
        });
    }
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

/// Under the head that is pinned over a card's lines, on them.
pub fn head_shadow() -> Vec<BoxShadow> {
    vec![shadow(7., 12., -5., HEADER_SHADOW)]
}

/// What a pane is for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Panel,
    /// Around a control on the background.
    Capsule,
    /// A capsule in a strip that scrolls: the strip would cut its shadow (see [`strip_shadows`]).
    Tab,
    /// Floats over the window: dialogs, pickers.
    Popover,
    /// A menu of GPUI Kit's: smaller, so nearer to what is under it.
    Menu,
    /// One row high, floating: a tooltip, a message, a tab being dragged.
    Bar,
    /// The same, saying that something went wrong.
    Alert,
    /// Around controls that float over the code: the find bar.
    OverCode,
    /// From one side of the window to the other.
    Strip,
    /// The head of a card, rounded where the card is: the card's code under it is solid.
    Head,
    /// The same where nothing of the card is under it.
    HeadAlone,
}

impl Kind {
    fn tint(self) -> Hsla {
        let mut tint = ca(match self {
            Kind::Panel => TINT_PANEL,
            Kind::Head | Kind::HeadAlone => TINT_HEAD,
            Kind::Capsule | Kind::Tab | Kind::OverCode => TINT_CAPSULE,
            Kind::Popover | Kind::Menu | Kind::Bar => TINT_POPOVER,
            Kind::Alert => TINT_ALERT,
            Kind::Strip => TINT_STRIP,
        });
        if SOLID.get() {
            tint.a = 1.;
        }
        tint
    }

    /// Anything may be behind it, not only the background.
    fn floats(self) -> bool {
        matches!(self, Kind::Popover | Kind::Menu | Kind::Bar | Kind::Alert | Kind::OverCode)
    }

    /// How wide the rim is that bends what is behind it. A head is too low and wide for one: all
    /// of it would be smeared.
    fn rim(self) -> f32 {
        match self {
            Kind::Capsule | Kind::Tab | Kind::Bar | Kind::Alert | Kind::OverCode => 11.,
            Kind::Panel | Kind::Popover | Kind::Menu => 9.,
            Kind::Head | Kind::HeadAlone | Kind::Strip => 0.,
        }
    }

    fn light(self) -> Light {
        let by = |dark: f32, light: f32| if is_light() { light } else { dark };
        let (sheen, glow) = (by(0.05, level([0.2, 0.08, 0.06])), level([0.5, 0.22, 0.15]));
        match self {
            Kind::Capsule | Kind::Tab | Kind::Bar | Kind::Alert | Kind::OverCode => Light { top: by(0.2, 1.), reach: 0.7, bottom: by(0.07, 0.95), glow: by(0.035, glow), sheen },
            // Fainter in the dark look: a long edge is seen more than a short one.
            Kind::Popover | Kind::Menu => Light { top: by(0.12, 1.), reach: by(0.5, 0.7), bottom: by(0.04, 0.95), glow: by(0.015, glow), sheen },
            Kind::Panel => Light { sheen: 0., ..Kind::Popover.light() },
            Kind::Head | Kind::HeadAlone => Light { top: by(0.2, 1.), reach: 0.7, ..Light::default() },
            Kind::Strip => Light::default(),
        }
    }

    fn shadows(self) -> Vec<BoxShadow> {
        match self {
            Kind::Panel => vec![shadow(6., 20., -6., SHADOW_CARD)],
            Kind::Capsule | Kind::OverCode => vec![shadow(2., 8., -1., SHADOW_CONTROL)],
            Kind::Popover => vec![shadow(2., 8., 0., SHADOW_CONTROL), shadow(20., 56., -10., SHADOW_POPOVER)],
            Kind::Menu => vec![shadow(1., 4., 0., SHADOW_CONTROL), shadow(8., 24., -6., SHADOW_POPOVER)],
            Kind::Bar | Kind::Alert => vec![shadow(3., 14., -2., SHADOW_POPOVER)],
            Kind::Strip | Kind::Tab | Kind::Head | Kind::HeadAlone => Vec::new(),
        }
    }

    fn corners(self, bounds: &Bounds<Pixels>) -> Corners<Pixels> {
        match self {
            Kind::Panel | Kind::Popover | Kind::Menu => Corners::all(radius(SURFACE_RADIUS)),
            Kind::Capsule | Kind::Tab | Kind::Bar | Kind::Alert | Kind::OverCode => Corners::all((bounds.size.width.min(bounds.size.height) / 2.).min(control_radius())),
            Kind::Strip => Corners::all(px(0.)),
            Kind::Head | Kind::HeadAlone => {
                let r = radius(crate::diff_pane::CARD_RADIUS - 1.);
                let below = if self == Kind::Head { px(0.) } else { r };
                Corners { top_left: r, top_right: r, bottom_right: below, bottom_left: below }
            }
        }
    }

    fn is_head(self) -> bool {
        matches!(self, Kind::Head | Kind::HeadAlone)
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
    Pane { kind: Kind::Panel, child: edged(el).rounded(radius(SURFACE_RADIUS)).into_any_element() }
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

/// What floats over the window: dialogs, pickers.
pub fn popover(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::Popover, child: edged(el).rounded(radius(SURFACE_RADIUS)).into_any_element() }
}

/// A floating bar one row high: a tooltip, a tab being dragged.
pub fn bar(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::Bar, child: edged(el).rounded_control().into_any_element() }
}

/// A message that floats over the window, of something that went wrong if it is an `alert`.
pub fn message(el: impl Styled + IntoElement, alert: bool) -> Pane {
    Pane { kind: if alert { Kind::Alert } else { Kind::Bar }, child: edged(el).rounded_control().into_any_element() }
}

/// Around controls that float over the code.
pub fn over_code(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::OverCode, child: edged(el).rounded_control().into_any_element() }
}

/// The bar at the bottom of the window, with text in it.
pub fn strip(el: impl IntoElement) -> Pane {
    Pane { kind: Kind::Strip, child: el.into_any_element() }
}

/// The head of a card, as glass; `alone`: all there is of the card.
pub fn head(el: impl IntoElement, alone: bool) -> Pane {
    Pane { kind: if alone { Kind::HeadAlone } else { Kind::Head }, child: el.into_any_element() }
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
/// The light on an edge comes from above, a little from the left, and some from below: what is left
/// of the one at the other end, and how far the other reaches.
const FROM_ABOVE: f32 = 172.;
const REST: f32 = 0.12;
const FROM_BELOW_REACH: f32 = 0.45;

impl Pane {
    fn paint_glass(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let (kind, corners) = (self.kind, self.kind.corners(&bounds));
        if kind.floats() {
            return paint_floating(kind, bounds, corners, window);
        }
        if kind == Kind::Panel && paint_page(bounds, corners, window, cx) {
            return paint_around_page(bounds, corners, window);
        }
        let Some(images) = backdrop::shown(cx) else { return self.paint_plain(bounds, window) };
        let image = images.behind_glass(window, cx).clone();
        let at = backdrop::cover(&image, window, cx);
        let show = |(shape, corners): Shape, at: Bounds<Pixels>, window: &mut Window| {
            let _ = window.paint_image(shape, at, corners, image.clone(), 0, false);
        };
        let tint = kind.tint();
        if kind == Kind::Strip {
            let corners = Corners { top_left: px(0.), top_right: px(0.), ..window_corners(window, cx) };
            show((bounds, corners), at, window);
            return window.paint_quad(fill(bounds, tint).corner_radii(corners));
        }
        let under = |window: &mut Window| {
            window.paint_drop_shadows(bounds, corners, &kind.shadows());
            if !kind.is_head() {
                // As thick in the corners as between them: around the same points.
                let line = snap_up(0.5);
                window.paint_drop_shadows(bounds, corners.map(|r| *r + px(line)), &[shadow(0., 0., line, GLASS_LINE)]);
            }
        };
        // A panel's background image is opaque. Leave the entire rim, corners
        // and shadow tails intact, and keep the full shadow during a fade.
        if kind == Kind::Panel && window.element_opacity() == 1. && bounds.size.width.min(bounds.size.height) > px(4. * EDGE) {
            for strip in outside(bounds.inset(px(EDGE)), px(0.), window.scale_factor()) {
                window.with_content_mask(Some(ContentMask { bounds: strip }), under);
            }
        } else {
            under(window);
        }

        let Layers { rings, middle, inner } = layers(kind, bounds);
        let light = kind.light();
        around(bounds, window, |window| {
            show((bounds, corners), bent(at, bounds, if rings.is_empty() { 0. } else { BEND }), window);
            for ground in [tint.into(), lit(FROM_ABOVE, light.top, light.top * REST, light.reach), lit(FROM_ABOVE + 180., light.bottom, 0., FROM_BELOW_REACH)] {
                window.paint_quad(fill(bounds, ground).corner_radii(corners));
            }
            for &(ring, bend) in &rings {
                show(ring, bent(at, ring.0, bend), window);
            }
        });
        show(middle, at, window);
        window.paint_quad(fill(inner.0, tint).corner_radii(inner.1));
        paint_shine(kind, inner, bounds, window);
    }

    /// Without an image to show, as over the desktop: the tint of a panel, or of the head of a card. A
    /// control has a look of its own.
    fn paint_plain(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if self.kind != Kind::Panel && !self.kind.is_head() {
            return;
        }
        let corners = self.kind.corners(&bounds);
        let tint = if self.kind.is_head() { PLAIN_HEAD } else { SHEET };
        window.paint_quad(fill(bounds, ca(tint)).corner_radii(corners));
        if self.kind == Kind::Panel {
            let (inner, round) = inset(bounds, corners, 1.);
            window.paint_inset_shadows(inner, round, &[shine(GLASS_SHINE)]);
            window.paint_quad(outline(bounds, ca(GLASS_EDGE), BorderStyle::Solid).corner_radii(corners));
        }
    }
}

/// What makes a panel of the picture that code lies on.
fn paint_around_page(bounds: Bounds<Pixels>, corners: Corners<Pixels>, window: &mut Window) {
    for strip in outside(bounds, corners.top_left, window.scale_factor()) {
        window.with_content_mask(Some(ContentMask { bounds: strip }), |window| window.paint_drop_shadows(bounds, corners, &card_shadow()));
    }
    window.paint_quad(outline(bounds, ca(HAIRLINE), BorderStyle::Solid).corner_radii(corners));
}

/// The glass of what floats: blurs what is painted there already.
fn paint_floating(kind: Kind, bounds: Bounds<Pixels>, corners: Corners<Pixels>, window: &mut Window) {
    let (tint, light, is_light) = (kind.tint(), kind.light(), is_light());
    // One lies under all of a pane, and would be blurred into it as a grey.
    for strip in outside(bounds, corners.top_left, window.scale_factor()) {
        window.with_content_mask(Some(ContentMask { bounds: strip }), |window| window.paint_drop_shadows(bounds, corners, &kind.shadows()));
    }
    if tint.a < 1. {
        let Hold { knee, most } = if kind == Kind::OverCode { Hold::clear(is_light, clearness()) } else { Hold::regular(is_light, clearness()) };
        let rim = kind.rim().min(f32::from(bounds.size.width.min(bounds.size.height)) / 2. - 3.).max(0.);
        let light = BackdropLight { width: 1., angle: FROM_ABOVE, near: light.top, near_rest: REST, near_reach: light.reach, far: light.bottom, far_reach: FROM_BELOW_REACH };
        window.paint_backdrop_glass(bounds, corners, px(BLUR), BackdropGlass { rim, bend: BEND, knee, most, holds_dark: is_light, tint, light });
    } else {
        // Blurring what isn't seen would cost a frame as much.
        window.paint_quad(fill(bounds, tint).corner_radii(corners));
    }
    paint_shine(kind, inset(bounds, corners, 1.), bounds, window);
    let line = if kind == Kind::Alert { TOAST_BORDER } else { GLASS_LINE };
    let around = (bounds.dilate(px(0.5)), corners.map(|r| *r + px(0.5)));
    window.paint_quad(outline(around.0, ca(line), BorderStyle::Solid).border_widths(px(0.5)).corner_radii(around.1));
}

/// The light on what is inside a pane's outermost pixel.
fn paint_shine(kind: Kind, inner: Shape, bounds: Bounds<Pixels>, window: &mut Window) {
    let light = kind.light();
    if light.sheen > 0. {
        let reach = if kind == Kind::Popover { 0.25 } else { 0.6 };
        window.paint_quad(fill(inner.0, lit(180., light.sheen, 0., reach)).corner_radii(inner.1));
    }
    if light.glow > 0. {
        let glow = BoxShadow { color: white().opacity(light.glow), offset: point(px(0.), px(0.)), blur_radius: px(5.), spread_radius: px(0.5), inset: true };
        around(bounds, window, |window| window.paint_inset_shadows(inner.0, inner.1, std::slice::from_ref(&glow)));
    }
}

/// White from `from` to `to`, at `reach` of the way.
fn lit(angle: f32, from: f32, to: f32, reach: f32) -> Background {
    let stop = |by: f32, at: f32| linear_color_stop(white().opacity(by), at);
    linear_gradient(angle, stop(from, 0.), stop(to, reach))
}

/// Makes GPUI Kit's own menus glass: they take only a color, and theirs is [`TINT_POPOVER`].
pub fn paint_kit_menus(cx: &mut App) {
    cx.set_global(SeeThroughSurfaces(|color, bounds, corners, window, _| {
        let is_menu = color == ca(TINT_POPOVER);
        if is_menu {
            paint_floating(Kind::Menu, bounds, corners, window);
        }
        is_menu
    }));
}

/// Further than a shadow goes.
pub const FAR: Pixels = px(500.);

/// What is around `bounds` with corners of `round`: all that is beside it, and what its corners
/// leave out, a row of the screen's pixels at a time. Lower than two of them, it is as [`rounded`] has it.
pub fn outside(bounds: Bounds<Pixels>, round: Pixels, scale: f32) -> Vec<Bounds<Pixels>> {
    let snap = |p: Pixels| px((f32::from(p) * scale).round() / scale);
    let (left, top, right, bottom) = (snap(bounds.left()), snap(bounds.top()), snap(bounds.right()), snap(bounds.bottom()));
    let far = bounds.dilate(FAR);
    let part = |x: [Pixels; 2], y: [Pixels; 2]| Bounds::from_corners(point(x[0], y[0]), point(x[1], y[1]));
    let mut parts = vec![
        part([far.left(), far.right()], [far.top(), top]),
        part([far.left(), far.right()], [bottom, far.bottom()]),
        part([far.left(), left], [top, bottom]),
        part([right, far.right()], [top, bottom]),
    ];
    let (r, row, high) = (f32::from(round), 1. / scale, (f32::from(bottom - top) * scale).round() as usize);
    for i in 0..(r * scale) as usize {
        let y = i as f32 * row;
        let up = r - y - row / 2.;
        let cut = snap(px(r - (r * r - up * up).max(0.).sqrt()));
        if cut > px(0.) {
            let upper = (i < high.div_ceil(2)).then_some([top + px(y), top + px(y + row)]);
            let lower = (i < high / 2).then_some([bottom - px(y + row), bottom - px(y)]);
            for y in upper.into_iter().chain(lower) {
                parts.extend([part([left, left + cut], y), part([right - cut, right], y)]);
            }
        }
    }
    parts
}

/// How far in from the edge of a pane its rim, its corners and its glow are seen.
const EDGE: f32 = 16.;

/// Paints what shows only along the edge of `bounds`: a large pane is painted there alone, in four
/// strips, as the layers of a rim are many and what they have in the middle is covered.
fn around(bounds: Bounds<Pixels>, window: &mut Window, mut paint: impl FnMut(&mut Window)) {
    match strips(bounds, window.scale_factor()) {
        Some(strips) => strips.into_iter().for_each(|bounds| window.with_content_mask(Some(ContentMask { bounds }), &mut paint)),
        None => paint(window),
    }
}

/// The edge of a large pane: above its middle, below, on the left and on the right. They meet at
/// whole pixels of the screen, for none to be in two.
fn strips(pane: Bounds<Pixels>, scale: f32) -> Option<[Bounds<Pixels>; 4]> {
    if pane.size.width.min(pane.size.height) < px(EDGE * 4.) {
        return None;
    }
    let (all, middle) = (pane.dilate(px(1.)), pane.inset(px(EDGE)));
    let [down, up] = [f32::floor, f32::ceil].map(|whole| move |p: Pixels| px(whole(f32::from(p) * scale) / scale));
    let (left, top, right, bottom) = (down(middle.left()), down(middle.top()), up(middle.right()), up(middle.bottom()));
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
    // Whole pixels of the screen, as boxes are drawn: its corners wouldn't fit it otherwise.
    let inside = |by: f32| inset(bounds, kind.corners(&bounds), snap(by));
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
        self.rounded_control()
            .border_1()
            .border_color(ca(GLASS_BUTTON_EDGE))
            .bg(ca(GLASS_BUTTON))
            .shadow(vec![shine(GLASS_SHINE), shadow(1., 3., 0., SHADOW_UNDER)])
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
        self.rounded_control().border_1().border_color(if focused { c(ACCENT) } else { ca(GLASS_FIELD_EDGE) }).bg(ca(GLASS_FIELD))
    }

    /// Behind the segments of a segmented control.
    fn glass_track(self) -> Self {
        self.rounded_control().border_1().border_color(ca(GLASS_TRACK_EDGE)).bg(ca(GLASS_TRACK))
    }

    fn glass_segment(self, on: bool) -> Self {
        let s = self.rounded_control();
        if !on {
            return s.bg(ca(CLEAR));
        }
        // White on white is told by its shadow, and where that would show through it, by its edge.
        let under = is_light().then(|| shadow(1., 4., 0., SHADOW_UNDER));
        s.border_color(ca(SEGMENT_EDGE)).bg(ca(GLASS_ON)).shadow([shine(GLASS_SHINE)].into_iter().chain(under).collect())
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
    use crate::test_render::drawn_by;
    use gpui::{Context, Render, black};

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
        for (kind, w, h, scale) in [(Kind::Panel, 319.5, 700., 1.), (Kind::Panel, 319.5, 200., 1.25), (Kind::Panel, 320., 200., 1.5), (Kind::Popover, 480., 300.25, 2.)] {
            let pane = Bounds::new(point(px(8.25), px(56.)), size(px(w), px(h)));
            let strips = strips(pane, scale).unwrap();
            let (middle, corners) = layers(kind, pane).middle;
            let round = corners.top_left;
            // The middle of each pixel of the screen.
            for (x, y) in (0..=(w * scale) as usize).flat_map(|x| (0..=(h * scale) as usize).map(move |y| (x, y))) {
                let at = point(pane.left().floor(), pane.top()) + point(px((x as f32 + 0.5) / scale), px((y as f32 + 0.5) / scale));
                let held = strips.iter().filter(|s| s.contains(&at)).count();
                assert!(held <= 1, "{at:?} is painted twice");
                let plain = !pane.contains(&at) || middle.inset(round).contains(&at) || (middle.contains(&at) && (at.x > middle.left() + round && at.x < middle.right() - round || at.y > middle.top() + round && at.y < middle.bottom() - round));
                assert!(held == 1 || plain, "{kind:?}: the rim at {at:?} is left out");
            }
        }
        assert!(super::strips(Bounds::new(point(px(0.), px(0.)), size(px(180.), px(28.))), 2.).is_none(), "a control is painted whole");
    }

    #[test]
    fn a_shadow_is_painted_once_around_a_pane_and_not_under_it() {
        for (w, h, r, scale) in [(120., 36., 18., 1.), (120., 36., 18., 1.25), (120., 36., 18., 1.5), (120., 20., 18., 1.75), (480., 300., 14., 2.)] {
            let pane = Bounds::new(point(px(40.), px(60.)), size(px(w), px(h)));
            let parts = outside(pane, px(r), scale);
            // The middle of each pixel of the screen.
            for (x, y) in (0..((w + 20.) * scale) as usize).flat_map(|x| (0..((h + 20.) * scale) as usize).map(move |y| (x, y))) {
                let at = point(px((((40. - 10.) * scale).floor() + x as f32 + 0.5) / scale), px((((60. - 10.) * scale).floor() + y as f32 + 0.5) / scale));
                let held = parts.iter().filter(|p| p.contains(&at)).count();
                // How far out of the rounded shape it is.
                let beyond = |at: Pixels, from: Pixels, to: Pixels| f32::from((from + px(r) - at).max(at - to + px(r)));
                let (dx, dy) = (beyond(at.x, pane.left(), pane.right()), beyond(at.y, pane.top(), pane.bottom()));
                let out = dx.max(0.).hypot(dy.max(0.)) - r;
                assert!(held <= 1 && (out.abs() < 1.5 / scale || (held == 1) == (out > 0.)), "{at:?}, {out} out of {pane:?} at {scale}: painted {held} times");
            }
        }
    }

    /// A pane with a mark on it, over stripes as fine as letters.
    struct OverStripes;

    impl Render for OverStripes {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let stripes = (0..100).map(|i| div().w(px(3.)).h_full().bg(if i % 2 == 0 { black() } else { white() }));
            let mark = div().absolute().left(px(100.)).top(px(20.)).w(px(4.)).h(px(20.)).bg(gpui::red());
            div().size_full().relative().flex().children(stripes).child(over_code(div().absolute().left(px(50.)).top(px(20.)).w(px(200.)).h(px(60.)).child(mark)))
        }
    }

    /// What `view` looks like in a window of so many points, with their number of pixels each way.
    fn drawn<V: Render>(wide: f32, high: f32, setup: impl FnOnce(&mut App), view: V) -> (image::RgbaImage, f32) {
        drawn_with(wide, high, setup, |_, _| view)
    }

    fn drawn_with<V: Render>(wide: f32, high: f32, setup: impl FnOnce(&mut App), view: impl FnOnce(&mut Window, &mut App) -> V) -> (image::RgbaImage, f32) {
        drawn_by(crate::system::renderer, wide, high, setup, view)
    }

    #[test]
    fn what_floats_over_the_code_blurs_it() {
        let (image, scale) = drawn(300., 100., |_| (), OverStripes);
        let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        // How far apart the darkest and the lightest are along a line.
        let sharp = |from: f32, to: f32, y: f32| {
            let light: Vec<u8> = (0..(to - from) as usize * 2).map(|i| at(from + i as f32 / 2., y)[1]).collect();
            light.iter().max().unwrap() - light.iter().min().unwrap()
        };
        assert!(sharp(80., 220., 65.) <= 6, "stripes show through it by {}", sharp(80., 220., 65.));
        assert!(sharp(60., 240., 8.) > 200, "beside it, they are as they were");
        let mark = at(152., 50.);
        assert!(mark[0] > 240 && mark[1] < 20, "what is on it isn't blurred: {mark:?}");
    }

    #[test]
    fn each_blur_reads_the_previous_pass_and_leaves_the_foreground_sharp() {
        struct Overlap;
        impl Render for Overlap {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                canvas(|_, _, _| (), |bounds, _, window, _| {
                    let band = |x, w| Bounds::new(point(px(x), px(0.)), size(px(w), bounds.size.height));
                    window.paint_quad(fill(bounds, black()));
                    window.paint_quad(fill(band(80., 80.), white()));
                    // The second blur starts beyond the original black/white edge.
                    // It must pick up the grey left there by the first one.
                    window.paint_backdrop_blur(band(53., 65.), Corners::default(), px(7.));
                    window.paint_backdrop_blur(band(81., 47.), Corners::default(), px(4.));
                    window.paint_quad(fill(band(95., 2.), gpui::red()));
                }).size_full()
            }
        }
        let (image, scale) = drawn(160., 50., |_| (), Overlap);
        let at = |x: f32| image.get_pixel((x * scale) as u32, (25. * scale) as u32).0;
        assert!(at(82.)[0] < 210 && at(82.)[0] > 128);
        assert!(at(74.)[0] > 10);
        assert_eq!(at(96.), [255, 0, 0, 255]);
        assert_eq!(at(140.), [255; 4]);
    }

    /// A menu of GPUI Kit's, over the same stripes.
    struct MenuOverStripes(gpui::Entity<gpui_component::menu::PopupMenu>);

    impl Render for MenuOverStripes {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let stripes = (0..100).map(|i| div().w(px(3.)).h_full().bg(if i % 2 == 0 { black() } else { white() }));
            div().size_full().relative().flex().children(stripes).child(div().absolute().left(px(50.)).top(px(20.)).child(self.0.clone()))
        }
    }

    /// The Kit paints its menus itself, in a color that is see-through: they are blurred as long as
    /// it paints them in that one.
    #[test]
    fn a_menu_of_the_kit_is_glass() {
        let setup = |cx: &mut App| {
            gpui_component::init(cx);
            crate::theme::set_mode(crate::themes::ColorTheme::Default, false, 13., 13., cx);
        };
        let menu = |window: &mut Window, cx: &mut App| {
            let menu = gpui_component::menu::PopupMenu::build(window, cx, |menu, _, _| menu.min_w(px(200.)).label("").label("").label(""));
            MenuOverStripes(menu)
        };
        let (image, scale) = drawn_with(300., 140., setup, menu);
        let line: Vec<u8> = (0..280).map(|i| image.get_pixel(((80. + i as f32 / 2.) * scale) as u32, (60. * scale) as u32).0[1]).collect();
        let (dark, light) = (line.iter().min().unwrap(), line.iter().max().unwrap());
        assert!(light - dark <= 6, "stripes show through it by {}", light - dark);
        assert!(*light < 120 && *dark > 20, "and what is behind it does: {dark} to {light}");
    }

    /// The background, as sharp as it is.
    fn ground() -> impl IntoElement {
        let paint = |bounds, _, window: &mut Window, cx: &mut App| {
            let sharp = backdrop::shown(cx).unwrap().sharp.clone();
            let _ = window.paint_image(bounds, backdrop::cover(&sharp, window, cx), Corners::default(), sharp, 0, false);
        };
        canvas(|_, _, _| (), paint).size_full()
    }

    /// A control on the background, or one that floats at the same place.
    struct OnBackground(bool);

    const CONTROL: [f32; 4] = [300., 100., 220., 40.];

    impl Render for OnBackground {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let [x, y, w, h] = CONTROL.map(px);
            let control = div().absolute().left(x).top(y).w(w).h(h);
            div().size_full().relative().child(ground()).child(if self.0 { over_code(control) } else { capsule(control) })
        }
    }

    /// Glass that blurs the frame can't be told from the glass that shows a blurred picture.
    #[test]
    fn what_floats_looks_as_what_lies_on_the_background() {
        for light in [false, true] {
            let look = |floats: bool| {
                let setup = |cx: &mut App| {
                    set_roles(crate::themes::ColorTheme::Default, light);
                    // Waves of all colors, some finer than the blur is wide, from dark to light.
                    let wave = |v: f32, n: f32| 0.5 + 0.5 * (v * n * std::f32::consts::TAU).sin();
                    backdrop::show_test(|x, y| [wave(x, 24.) * wave(y, 9.), wave(x + y, 17.), wave(x, 60.)].map(|v| if light { 0.3 + 0.7 * v } else { 0.35 * v }), light, cx);
                };
                drawn(960., 540., setup, OnBackground(floats))
            };
            let ((still, scale), (live, _)) = (look(false), look(true));
            let [x, y, w, h] = CONTROL.map(|v| (v * scale) as u32);
            let (mut inside, mut edge) = (Vec::new(), Vec::new());
            for (i, j) in (0..w).flat_map(|i| (0..h).map(move |j| (i, j))) {
                let (a, b) = (still.get_pixel(x + i, y + j).0, live.get_pixel(x + i, y + j).0);
                let off = (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap();
                let deep = i.min(w - 1 - i).min(j).min(h - 1 - j) as f32 / scale;
                // But for the round ends, where the steps of the still one's lens are seen.
                if i > h / 2 && i < w - h / 2 && deep >= 2. {
                    if deep >= 12. { inside.push(off) } else { edge.push(off) }
                }
            }
            inside.sort();
            edge.sort();
            let of = |v: &[u8]| (v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1]);
            assert!(of(&inside).1 <= 5 && of(&edge).1 <= 12, "light={light}: they differ by {:?} inside, by {:?} along the edge", of(&inside), of(&edge));
        }
    }

    /// What code lies on, with a panel and the head of a card beside it.
    struct BesideCode;

    impl Render for BesideCode {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let at = |x: f32, w: f32, h: f32| div().absolute().left(px(x)).top(px(60.)).w(px(w)).h(px(h));
            let code = at(500., 400., 400.).children(page());
            div().size_full().relative().child(ground()).child(panel(at(40., 300., 400.))).child(code).child(head(at(360., 120., 40.), true))
        }
    }

    /// Where the picture goes on behind code, panels are as it is there, and the head of a card is of glass, to
    /// be told from it.
    #[test]
    fn panels_lie_on_the_picture_that_code_does_and_heads_on_glass() {
        for light in [false, true] {
            // The same at every height, and its halves different: what is behind code is it upside down.
            let setup = |cx: &mut App| {
                set_roles(crate::themes::ColorTheme::Mural, light);
                backdrop::show_test(|_, y| if y < 0.5 { [0.02; 3] } else { [0.6; 3] }, light, cx);
            };
            let (image, scale) = drawn(960., 540., setup, BesideCode);
            set_roles(crate::themes::ColorTheme::Default, false);
            let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            for y in [100., 200., 300., 440.] {
                let (panel, code) = (at(190., y), at(700., y));
                assert!((0..3).all(|k| panel[k].abs_diff(code[k]) <= 2), "light={light}, {y} down: {panel:?} beside {code:?}");
            }
            assert!(at(700., 100.)[0] > at(700., 440.)[0], "the one for code");
            assert!(at(420., 80.)[0] + 20 < at(700., 80.)[0], "light={light}: a head shows it as it is, {:?} beside {:?}", at(420., 80.), at(700., 80.));
        }
    }

    /// A card whose page goes on under its head.
    struct Card;

    impl Render for Card {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let card = div().absolute().left(px(40.)).top(px(40.)).w(px(400.)).h(px(200.)).bg(ca(PAGE)).children(page());
            div().size_full().relative().child(card.child(head(div().w_full().h(px(40.)), false)))
        }
    }

    /// Without a picture, as over the desktop, code is on a plain page in every theme.
    #[test]
    fn the_head_of_a_card_is_told_from_a_plain_page() {
        for (theme, light) in crate::themes::ColorTheme::ALL.iter().flat_map(|&t| [(t, false), (t, true)]) {
            let (image, scale) = drawn(480., 280., |_| set_roles(theme, light), Card);
            set_roles(crate::themes::ColorTheme::Default, false);
            let at = |y: f32| image.get_pixel((240. * scale) as u32, (y * scale) as u32).0;
            let [head, code] = [at(60.), at(160.)].map(|[r, g, b, _]| u32::from_be_bytes([0, r, g, b]));
            let (got, least) = (crate::theme::apart(head, code), if light { 2. } else { 4. });
            assert!(got >= least, "{theme:?} light={light}: {head:06x} on {code:06x} is {got:.1} apart");
        }
    }

    /// Controls on the background and floating, and a floating pane with a control on it.
    #[cfg(feature = "wgpu")]
    struct AllGlass;

    #[cfg(feature = "wgpu")]
    impl Render for AllGlass {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let at = |x: f32, y: f32, w: f32, h: f32| div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h));
            let pane = over_code(at(560., 60., 320., 400.).child(over_code(at(40., 40., 200., 80.))));
            div().size_full().relative().child(ground()).child(capsule(at(40., 60., 180., 32.))).child(over_code(at(40., 200., 60., 30.))).child(over_code(at(300., 100., 220., 40.))).child(pane)
        }
    }

    /// The renderer that other systems have draws the same, but for how it rounds.
    #[cfg(feature = "wgpu")]
    #[test]
    fn the_glass_is_the_same_with_the_other_renderer() {
        let [own, other] = crate::test_render::renderers()[..] else { panic!("two of them") };
        for light in [false, true] {
            let look = |renderer| {
                let setup = |cx: &mut App| {
                    set_roles(crate::themes::ColorTheme::Default, light);
                    let wave = |v: f32, n: f32| 0.5 + 0.5 * (v * n * std::f32::consts::TAU).sin();
                    backdrop::show_test(|x, y| [wave(x, 24.) * wave(y, 9.), wave(x + y, 17.), wave(x, 60.)], light, cx);
                };
                drawn_by(renderer, 960., 540., setup, |_, _| AllGlass).0
            };
            let (own, others) = (look(own), look(other));
            assert_eq!(own.dimensions(), others.dimensions());
            if let Some(dir) = std::env::var_os("DV_GLASS") {
                for (name, image) in [("own", &own), ("other", &others)] {
                    image.save(std::path::Path::new(&dir).join(format!("{name}-{light}.png"))).unwrap();
                }
            }
            let mut off: Vec<u8> = own.pixels().zip(others.pixels()).map(|(a, b)| (0..3).map(|k| a.0[k].abs_diff(b.0[k])).max().unwrap()).collect();
            off.sort();
            let of = |share: f32| off[((off.len() - 1) as f32 * share) as usize];
            assert!(of(0.99) <= 2 && of(1.) <= 16, "light={light}: they differ by {}, {} and {} (median, 99%, most)", of(0.5), of(0.99), of(1.));
        }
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

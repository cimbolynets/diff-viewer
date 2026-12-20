//! The glass look: what the window's parts are made of. Over a background (`backdrop.rs`)
//! lie panes of glass: panels, dialogs, and the capsules of the bars' controls. A [`Pane`]
//! shows the background blurred, bent along its rim, under a tint that keeps text readable.
//! Code is on solid cards.
//!
//! With the desktop as the background the window is see-through instead, over a blur macOS
//! makes of it. Panels and controls are translucent then; what floats over the window is
//! solid: its own content can't be blurred, so text would show through.
//!
//! Glass hides nothing, so what scrolls under a pinned row is clipped there instead.

use crate::backdrop::{self, Images};
use crate::theme::*;
use gpui::{
    AnyElement, App, Bounds, BoxShadow, ContentMask, Corners, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, ScrollHandle, Styled, Window, canvas, div, fill, point, px, size,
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
    SOLID.store(reduce_transparency(), Relaxed);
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

fn reduce_transparency() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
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
#[derive(Clone, Copy, PartialEq)]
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
}

impl Kind {
    fn tint(self) -> Hsla {
        let mut tint = ca(match self {
            Kind::Panel | Kind::Strip => FROST_PANEL,
            Kind::Capsule | Kind::Tab => FROST_CAPSULE,
            Kind::Popover | Kind::Bar => FROST_POPOVER,
        });
        if SOLID.load(Relaxed) {
            tint.a = 1.;
        }
        tint
    }

    fn shadows(self) -> Vec<BoxShadow> {
        match self {
            Kind::Panel => vec![shadow(6., 20., -6., SHADOW_CARD)],
            Kind::Capsule => vec![shadow(2., 8., -1., SHADOW_CONTROL)],
            Kind::Popover => vec![shadow(2., 8., 0., SHADOW_CONTROL), shadow(20., 56., -10., SHADOW_POPOVER)],
            Kind::Bar => vec![shadow(3., 14., -2., SHADOW_POPOVER)],
            Kind::Strip | Kind::Tab => Vec::new(),
        }
    }

    fn radius(self, bounds: &Bounds<Pixels>) -> Pixels {
        match self {
            Kind::Panel | Kind::Popover => px(SURFACE_RADIUS),
            Kind::Capsule | Kind::Tab | Kind::Bar => bounds.size.width.min(bounds.size.height) / 2.,
            Kind::Strip => px(0.),
        }
    }
}

/// Glass under an element, as large as it is. Over the desktop it adds nothing.
pub struct Pane {
    kind: Kind,
    child: AnyElement,
}

/// A panel.
pub fn panel(el: impl Styled + IntoElement) -> Pane {
    let el = el.rounded(px(SURFACE_RADIUS)).border_1().border_color(ca(GLASS_EDGE)).shadow(vec![shine(GLASS_SHINE)]);
    Pane { kind: Kind::Panel, child: el.into_any_element() }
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
    Pane { kind: Kind::Popover, child: floating(el).rounded(px(SURFACE_RADIUS)).into_any_element() }
}

/// A floating bar one row high: the find bar, a tooltip.
pub fn bar(el: impl Styled + IntoElement) -> Pane {
    Pane { kind: Kind::Bar, child: floating(el).rounded_full().into_any_element() }
}

/// A bar of the window with text in it.
pub fn strip(el: impl IntoElement) -> Pane {
    Pane { kind: Kind::Strip, child: el.into_any_element() }
}

/// A few words on the background.
pub fn label(text: impl IntoElement) -> Pane {
    capsule(div().px(px(12.)).py(px(5.)).child(text))
}

fn floating<E: Styled>(el: E) -> E {
    el.border_1().border_color(ca(POPOVER_EDGE)).shadow(vec![shine(GLASS_SHINE)])
}

/// How the rim of a pane bends what is behind it: from this far inside the edge, the image is
/// moved by this much (points).
const RIM: [(f32, f32); 3] = [(0., 16.), (1.5, 9.), (3., 4.)];
/// Where the rim ends.
const RIM_W: f32 = 4.5;

impl Pane {
    fn paint_glass(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let radius = self.kind.radius(&bounds);
        let Some(Images { frost, soft, .. }) = backdrop::shown(cx) else {
            // Solid if it floats, else the tint of a panel; a control has its own.
            let floats = matches!(self.kind, Kind::Popover | Kind::Bar);
            if floats {
                window.paint_drop_shadows(bounds, Corners::all(radius), &self.kind.shadows());
            }
            if floats || self.kind == Kind::Panel {
                window.paint_quad(fill(bounds, if floats { c(POPOVER_BG) } else { ca(SHEET) }).corner_radii(radius));
            }
            return;
        };
        let (frost, soft) = (frost.clone(), soft.clone());
        window.paint_drop_shadows(bounds, Corners::all(radius), &self.kind.shadows());
        let inside = |by: f32| (bounds.inset(px(by)), Corners::all((radius - px(by)).max(px(0.))));
        let at = backdrop::cover(&frost, window, cx);
        let rim = self.kind != Kind::Strip && bounds.size.height > px(RIM_W * 4.);
        if rim {
            let at = backdrop::cover(&soft, window, cx);
            for (by, bend) in RIM {
                let (ring, corners) = inside(by);
                let _ = window.paint_image(ring, bent(at, ring, bend), corners, soft.clone(), 0, false);
            }
        }
        let (middle, corners) = inside(if rim { RIM_W } else { 0. });
        let _ = window.paint_image(middle, at, corners, frost, 0, false);
        window.paint_quad(fill(bounds, self.kind.tint()).corner_radii(radius));
    }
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
        if on { s.bg(ca(GLASS_ON)).shadow(vec![shine(GLASS_SHINE), shadow(1., 4., 0., SHADOW_CONTROL)]) } else { s.bg(ca(CLEAR)) }
    }

    /// A tab of the title bar.
    fn glass_tab(self, on: bool) -> Self {
        let s = self.glass_segment(on).border_1();
        s.border_color(ca(if on { GLASS_EDGE } else { CLEAR }))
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

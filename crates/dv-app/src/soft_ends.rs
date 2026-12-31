//! The ends of a strip that scrolls sideways: where more of it is hidden, it fades out.

use gpui::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, ScrollHandle, Window, px};

/// How far in from an end it is fainter. Less while no more than that is hidden: what comes to the end
/// is whole there.
pub const FADE: f32 = 34.;

pub struct SoftEnds {
    scroll: ScrollHandle,
    on_ground: bool,
    /// The item of the strip that is seen whole, where it is.
    clear: Option<usize>,
    child: AnyElement,
}

/// `child`, which has the strip in it that `scroll` scrolls. `on_ground`: with nothing but the window's
/// background behind it.
pub fn soft_ends(scroll: &ScrollHandle, on_ground: bool, child: impl IntoElement) -> SoftEnds {
    SoftEnds { scroll: scroll.clone(), on_ground, clear: None, child: child.into_any_element() }
}

impl SoftEnds {
    /// Item `ix` of the strip doesn't fade.
    pub fn clear_of(mut self, ix: usize) -> SoftEnds {
        self.clear = Some(ix);
        self
    }
}

/// How wide the ends are that fade, of a strip that is scrolled by `at` of `most`.
fn ends(at: f32, most: f32) -> [f32; 2] {
    [at, most - at].map(|hidden| hidden.clamp(0., FADE))
}

/// Takes no part in the layout: it is its child's box.
impl Element for SoftEnds {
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

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let strip = self.scroll.bounds();
        let [left, right] = ends(-f32::from(self.scroll.offset().x), f32::from(self.scroll.max_offset().x)).map(px);
        let clear = self.clear.and_then(|ix| self.scroll.bounds_for_item(ix)).map(|item| item + self.scroll.offset());
        let (left, right) = clear.map_or((left, right), |item| (left.min((item.left() - strip.left()).max(px(0.))), right.min((strip.right() - item.right()).max(px(0.)))));
        if left + right < px(1.) {
            return self.child.paint(window, cx);
        }
        if self.on_ground && crate::backdrop::is_shown() {
            // Glass is many layers: each fading by itself, most of it would be left.
            self.child.paint(window, cx);
            return crate::glass::cover_ends(strip, left, right, window, cx);
        }
        window.with_fading_ends(strip, left, right, |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_fades_where_more_is_hidden() {
        assert_eq!(ends(0., 0.), [0., 0.]);
        assert_eq!(ends(0., 500.), [0., FADE]);
        assert_eq!(ends(10., 500.), [10., FADE]);
        assert_eq!(ends(495., 500.), [FADE, 5.]);
        assert_eq!(ends(500., 500.), [FADE, 0.]);
        // Pulled past its end, as a trackpad can.
        assert_eq!(ends(-20., 500.), [0., FADE]);
    }
}

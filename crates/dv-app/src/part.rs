//! The parts of a tab that are drawn by themselves: scrolling one leaves the others as they were
//! drawn. Whatever else changes in the tab is told to all of them ([`Context::notify`]).

use crate::review::Review;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Element, ElementId, Entity, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, Render, Size, Style,
    StyleRefinement, Styled, WeakEntity, Window,
};

type Draw = fn(&mut Review, &mut Window, &mut Context<Review>) -> AnyElement;

pub struct Part {
    review: WeakEntity<Review>,
    draw: Draw,
    /// How often it was drawn.
    #[cfg(feature = "dev-tools")]
    pub draws: usize,
}

impl Part {
    pub fn new(review: WeakEntity<Review>, draw: Draw) -> Part {
        Part {
            review,
            draw,
            #[cfg(feature = "dev-tools")]
            draws: 0,
        }
    }
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "dev-tools")]
        {
            self.draws += 1;
        }
        let draw = self.draw;
        self.review.update(cx, |review, cx| draw(review, window, cx)).unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// `part`, as large as what it is in. `same`: what it shows is where it was as it was last drawn.
pub fn embed(part: &Entity<Part>, same: bool) -> AnyElement {
    match same {
        true => part.clone().cached(StyleRefinement::default().size_full()).into_any_element(),
        false => Anew(part.clone().into_any_element()).into_any_element(),
    }
}

/// Draws a part again, laid out by itself as one that is kept is: laid out with what is around it,
/// some of it would be rounded to other pixels than in the frames around this one.
struct Anew(AnyElement);

impl Element for Anew {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (window.request_layout(Style { size: Size::full(), ..Style::default() }, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.0.layout_as_root(Size::<AvailableSpace>::from(bounds.size), window, cx);
        self.0.prepaint_at(bounds.origin, window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.0.paint(window, cx);
    }
}

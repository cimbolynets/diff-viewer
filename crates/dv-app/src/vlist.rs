//! Virtualized vertical lists whose rows have known, varying heights.

use gpui::prelude::*;
use gpui::{AnyElement, App, AvailableSpace, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point, ScrollHandle, Size, Style, Window, point, px};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// Row positions: `tops[i]` is the top of row `i`, `tops[len]` the total height. Each row is whole
/// pixels of the screen high, so that the next one touches it. Summed in f64: in f32, millions of rows
/// lose their heights.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    tops: Vec<f64>,
}

impl Layout {
    pub fn new(heights: impl IntoIterator<Item = f32>) -> Layout {
        let heights = heights.into_iter();
        let mut tops = Vec::with_capacity(heights.size_hint().0 + 1);
        let mut y = 0.0;
        tops.push(y);
        let scale = crate::theme::metrics().scale;
        for h in heights {
            y += f64::from(crate::theme::snap_at(h, scale));
            tops.push(y);
        }
        Layout { tops }
    }

    pub fn len(&self) -> usize {
        self.tops.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn total(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0) as f32
    }

    pub fn top(&self, row: usize) -> f32 {
        self.tops[row.min(self.len())] as f32
    }

    pub fn height(&self, row: usize) -> f32 {
        (self.tops[row + 1] - self.tops[row]) as f32
    }

    /// Row containing `y` (clamped to the rows that exist). Positions are compared as
    /// [`Layout::top`] gives them: a row's top is in it.
    pub fn row_at(&self, y: f32) -> usize {
        if self.is_empty() {
            return 0;
        }
        self.tops.partition_point(|&t| t as f32 <= y).saturating_sub(1).min(self.len() - 1)
    }

    /// Rows intersecting `[y, y + height)`, plus `overdraw` rows on each side.
    pub fn visible(&self, y: f32, height: f32, overdraw: usize) -> Range<usize> {
        if self.is_empty() {
            return 0..0;
        }
        let first = self.row_at(y).saturating_sub(overdraw);
        let last = (self.row_at(y + height) + 1 + overdraw).min(self.len());
        first..last
    }
}

/// The scroll position a list is drawn at, from its handle's offset (negative y). GPUI adds
/// wheel deltas without clamping and clamps only when it lays the list out, after it has been
/// rendered: rendering at the raw offset would draw the rows below the end.
pub fn scroll_top(offset_y: f32, content: f32, viewport: f32) -> f32 {
    (-offset_y).clamp(0., (content - viewport).max(0.))
}

/// Where a list is scrolled to, and which of its rows it is to show when it is drawn next.
#[derive(Clone, Default)]
pub struct Scroll {
    handle: ScrollHandle,
    show: Rc<Cell<Option<Wanted>>>,
}

/// Rows a list is to show, from `top` to `bottom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    pub top: f32,
    pub bottom: f32,
    pub at: At,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// As far as it takes to see them whole.
    Nearest,
    /// Unless they are in view, this part of the room down.
    Down(f32),
    /// Unless they are in view, in its middle.
    Middle,
}

impl Wanted {
    /// Where a list at `y` is to be scrolled to, in a room `view` high.
    fn from(self, y: f32, view: f32) -> f32 {
        if self.top >= y && self.bottom <= y + view {
            return y;
        }
        match self.at {
            At::Nearest => y.max(self.bottom - view).min(self.top),
            At::Down(part) => self.top - view * part,
            At::Middle => self.top - (view - (self.bottom - self.top)) / 2.,
        }
    }
}

impl std::ops::Deref for Scroll {
    type Target = ScrollHandle;

    fn deref(&self) -> &ScrollHandle {
        &self.handle
    }
}

impl Scroll {
    /// Scrolls there: rows that were to be shown aren't any more.
    pub fn set_offset(&self, to: Point<Pixels>) {
        self.show.set(None);
        self.handle.set_offset(to);
    }

    pub fn to_top(&self) {
        self.set_offset(Point::default());
    }

    /// Shows these rows as soon as it is drawn: how much of it is in view is known only then, and may
    /// be more or less than now.
    pub fn show(&self, rows: Wanted) {
        self.show.set(Some(rows));
    }

    /// Scrolls to the rows that are to be shown, if there are any, in the room it is drawn in: `view`
    /// high, of `content`. Before anything reads where it is.
    pub fn settle(&self, view: f32, content: f32) {
        if let Some(rows) = self.show.take() {
            let y = rows.from(scroll_top(f32::from(self.offset().y), content, view), view);
            self.handle.set_offset(point(px(0.), px(-y.clamp(0., (content - view).max(0.)))));
        }
    }
}

/// `draw`, given the room it has in the very frame it is drawn in. Elements are made before they are
/// laid out: anything that goes by its size would otherwise go by the size of an earlier frame, or by
/// none in its first one, and nothing may draw it again after.
pub fn in_room(draw: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> AnyElement + 'static) -> InRoom {
    InRoom { draw: Some(Box::new(draw)), drawn: None }
}

/// [`in_room`] of what `scroll` scrolls: where that is and how much of it is in view is known to
/// `draw`.
pub fn scrolled_in_room(scroll: &ScrollHandle, draw: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> InRoom {
    let scroll = scroll.clone();
    in_room(move |room, window, cx| {
        // Far longer than any list, for it to stay where it is scrolled to.
        const LONG: f32 = 1e9;
        measure(gpui::div().id("room").size_full().overflow_y_scroll().track_scroll(&scroll).child(gpui::div().h(px(LONG))).into_any_element(), room, window, cx);
        draw(window, cx)
    })
}

/// Lays `el` out in `room` for what learns its size by that. It isn't seen, nor does it take the
/// pointer.
pub fn measure(mut el: AnyElement, room: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    el.layout_as_root(room.size.into(), window, cx);
    window
        .transact(|window| {
            el.prepaint_at(room.origin, window, cx);
            Err::<(), ()>(())
        })
        .ok();
}

type Draw = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> AnyElement>;

pub struct InRoom {
    draw: Option<Draw>,
    drawn: Option<AnyElement>,
}

impl Element for InRoom {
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

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, room: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let Some(draw) = self.draw.take() else { return };
        let mut el = draw(room, window, cx);
        el.layout_as_root(Size::<AvailableSpace>::from(room.size), window, cx);
        el.prepaint_at(room.origin, window, cx);
        self.drawn = Some(el);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        if let Some(el) = &mut self.drawn {
            el.paint(window, cx);
        }
    }
}

/// Fails a test in which a list isn't drawn to the ends of its room: `drawn` is from where to where
/// its rows are, of `total`.
#[cfg(test)]
pub fn is_filled(name: &'static str, scroll: &ScrollHandle, drawn: (f32, f32), total: f32) -> AnyElement {
    let scroll = scroll.clone();
    gpui::canvas(
        |_, _, _| (),
        move |_, _, _, _| {
            let (y, view) = (-f32::from(scroll.offset().y), f32::from(scroll.bounds().size.height));
            let (over, under) = (drawn.0 - y, (y + view).min(total) - drawn.1);
            assert!(view <= 0. || (over <= 1. && under <= 1.), "{name}: {over} px are empty over its rows and {under} px under them, of {view} px");
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

#[cfg(not(test))]
pub fn is_filled(_: &'static str, _: &ScrollHandle, _: (f32, f32), _: f32) -> gpui::Empty {
    gpui::Empty
}

/// An animated scroll: eases out from `from` to `to` over the glide duration setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    pub from: f32,
    pub to: f32,
    start: std::time::Instant,
    /// The position last set (to notice the user scrolling meanwhile).
    pub last: f32,
}

impl Glide {
    /// `None` when there's nowhere to go.
    pub fn new(from: f32, to: f32, start: std::time::Instant) -> Option<Glide> {
        ((to - from).abs() >= 0.5).then_some(Glide { from, to, start, last: from })
    }

    /// The same glide, having set the position to `y`.
    pub fn moved_to(self, y: f32) -> Glide {
        Glide { last: y, ..self }
    }

    /// The position at `now`, and whether the glide is over.
    pub fn at(&self, now: std::time::Instant) -> (f32, bool) {
        let t = (now.saturating_duration_since(self.start).as_secs_f32() / crate::smooth::GLIDE.as_secs_f32()).min(1.);
        let eased = 1. - (1. - t).powi(3);
        (self.from + (self.to - self.from) * eased, t >= 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glides_ease_out_and_end_on_target() {
        let t0 = std::time::Instant::now();
        let g = Glide::new(100., 500., t0).unwrap();
        assert_eq!(g.at(t0), (100., false));
        let (mid, done) = g.at(t0 + crate::smooth::GLIDE / 2);
        assert!(!done && mid > 300., "past halfway at half time: {mid}");
        assert_eq!(g.at(t0 + crate::smooth::GLIDE), (500., true));
        assert_eq!(g.at(t0 + crate::smooth::GLIDE * 3), (500., true));
        assert!(Glide::new(10., 10.2, t0).is_none());
    }

    #[test]
    fn scroll_position_stays_within_the_content() {
        // 1,000 px of content in a 300 px viewport: the end is at 700.
        assert_eq!(scroll_top(-250., 1000., 300.), 250.);
        assert_eq!(scroll_top(-760., 1000., 300.), 700., "past the end");
        assert_eq!(scroll_top(40., 1000., 300.), 0., "above the start");
        assert_eq!(scroll_top(-50., 200., 300.), 0., "shorter than the viewport");
    }

    #[test]
    fn rows_are_shown_in_the_room_there_is_when_drawn() {
        let show = |at, y: f32| {
            let s = Scroll::default();
            s.set_offset(point(px(0.), px(-y)));
            s.show(Wanted { top: 500., bottom: 520., at });
            // Of 1,000 px, 100 are in view.
            s.settle(100., 1000.);
            -f32::from(s.offset().y)
        };
        for at in [At::Nearest, At::Down(0.5), At::Middle] {
            assert_eq!((show(at, 450.), show(at, 500.), show(at, 420.)), (450., 500., 420.), "in view, {at:?}");
        }
        assert_eq!((show(At::Nearest, 0.), show(At::Nearest, 900.)), (420., 500.));
        assert_eq!((show(At::Down(0.5), 0.), show(At::Middle, 0.)), (450., 460.));
        let s = Scroll::default();
        s.show(Wanted { top: 990., bottom: 1000., at: At::Down(0.5) });
        s.to_top();
        s.settle(100., 1000.);
        assert_eq!(s.offset().y, px(0.), "scrolled elsewhere since");
        s.show(Wanted { top: 990., bottom: 1000., at: At::Down(0.5) });
        s.settle(100., 1000.);
        assert_eq!(s.offset().y, px(-900.), "no further than its end");
    }

    /// On a screen where a pixel of the app's is 1.25 of its own.
    fn on_a_finer_screen() {
        crate::theme::set_metrics(crate::theme::metrics().on_screen(1.25));
    }

    #[test]
    fn rows_are_whole_pixels_of_the_screen_high() {
        on_a_finer_screen();
        let l = Layout::new([25., 20., 23.]);
        // 31.25, 25 and 28.75 of them.
        assert_eq!([l.height(0), l.height(1), l.height(2)].map(|h| h * 1.25), [31., 25., 29.]);
    }

    #[test]
    fn a_million_rows_keep_their_heights() {
        on_a_finer_screen();
        let l = Layout::new(std::iter::repeat_n(19.2, 1_000_000));
        assert!((l.total() - 19_200_000.).abs() <= 2., "{}", l.total());
        assert!((l.height(999_999) - 19.2).abs() < 0.01, "{}", l.height(999_999));
    }

    #[test]
    fn far_down_a_row_starts_where_its_top_is() {
        on_a_finer_screen();
        for h in [19.2, 24., 26.4] {
            let l = Layout::new(std::iter::repeat_n(h, 1_200_000));
            for i in (0..1_200_000).step_by(997).chain(729_440..729_460) {
                assert_eq!(l.row_at(l.top(i)), i, "row {i} of {h} px");
            }
        }
    }

    #[test]
    fn rows_by_position() {
        let l = Layout::new([38.0, 26.0, 20.0, 20.0]);
        assert_eq!(l.len(), 4);
        assert_eq!(l.total(), 104.0);
        assert_eq!(l.top(2), 64.0);
        assert_eq!(l.row_at(0.0), 0);
        assert_eq!(l.row_at(37.9), 0);
        assert_eq!(l.row_at(38.0), 1);
        assert_eq!(l.row_at(500.0), 3);
        assert_eq!(l.visible(40.0, 30.0, 0), 1..3);
        assert_eq!(l.visible(40.0, 30.0, 5), 0..4);
        assert_eq!(Layout::new([]).visible(0.0, 100.0, 2), 0..0);
    }
}

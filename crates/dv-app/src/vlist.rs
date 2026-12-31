//! Virtualized vertical lists whose rows have known, varying heights.

use std::ops::Range;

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

/// How much of a list to draw: as much as fits in the window. Where it stands and how high it is are
/// known only from an earlier frame, when the window may have been lower or more stood over the list,
/// and not at all in its first one; nothing may draw it again after.
pub fn drawn_height(window: &gpui::Window) -> f32 {
    f32::from(crate::ui::inside(window).size.height)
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

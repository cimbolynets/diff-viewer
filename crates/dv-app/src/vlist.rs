//! Virtualized vertical lists whose rows have known, varying heights.

use std::ops::Range;

/// Row positions: `tops[i]` is the top of row `i`, `tops[len]` the total height.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    tops: Vec<f32>,
}

impl Layout {
    pub fn new(heights: impl IntoIterator<Item = f32>) -> Layout {
        let heights = heights.into_iter();
        let mut tops = Vec::with_capacity(heights.size_hint().0 + 1);
        let mut y = 0.0;
        tops.push(y);
        for h in heights {
            y += h;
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
        self.tops.last().copied().unwrap_or(0.0)
    }

    pub fn top(&self, row: usize) -> f32 {
        self.tops[row.min(self.len())]
    }

    pub fn height(&self, row: usize) -> f32 {
        self.tops[row + 1] - self.tops[row]
    }

    /// Row containing `y` (clamped to the rows that exist).
    pub fn row_at(&self, y: f32) -> usize {
        if self.is_empty() {
            return 0;
        }
        self.tops.partition_point(|&t| t <= y).saturating_sub(1).min(self.len() - 1)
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

#[cfg(test)]
mod tests {
    use super::*;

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

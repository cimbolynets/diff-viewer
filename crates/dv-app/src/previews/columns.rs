//! An unmatched run keeps one logical row per positional pair. The two sides
//! have separate vertical positions between successive matches. Each row owns
//! the strip from its earliest block start to the next earliest start. The
//! strips tile the run and provide stable indices for the existing scroll list.
//! Paint, hit testing and navigation use the actual block positions.

use super::*;
use crate::vlist::Layout;
use std::ops::Range;

pub(super) struct Run {
    pub(super) items: Range<usize>,
    sides: [Layout; 2],
    strips: Layout,
}

impl Run {
    fn new(items: Range<usize>, sizes: &[[f32; 2]]) -> Self {
        // Once one side is exhausted, all remaining items are on the other.
        let sides = [0, 1].map(|s| Layout::new(sizes.iter().map(|h| h[s]).take_while(|&h| h > 0.)));
        let total = sides[0].total().max(sides[1].total());
        let top = |i| sides.iter().filter(|s| i < s.len()).map(|s| s.top(i)).fold(total, f32::min);
        let strips = Layout::new((0..items.len()).map(|i| top(i + 1) - top(i)));
        Self { items, sides, strips }
    }

    /// Position relative to the logical row. None for the empty half.
    pub(super) fn rect(&self, item: usize, side: SelSide) -> Option<(f32, f32)> {
        let i = item - self.items.start;
        let s = &self.sides[usize::from(side == SelSide::New)];
        (i < s.len()).then(|| (s.top(i) - self.strips.top(i), s.height(i)))
    }
}

impl Preview {
    pub(super) fn run(&self, index: usize) -> Option<&Run> {
        let n = self.runs.partition_point(|r| r.items.end <= index);
        self.runs.get(n).filter(|r| r.items.contains(&index))
    }

    /// A comment takes the full width under its row. Synchronize before and
    /// after that row so its controls and the text they refer to stay together.
    pub(super) fn arrange(&mut self, all: &[([f32; 2], bool)], stops: &[usize]) {
        self.runs.clear();
        let loose = |i: usize| {
            let Item::Sides { old, new } = self.items[i] else { return false };
            matches!(self.passages[old].shown, Shown::Removed(_) | Shown::Added(_))
                && self.passages[old].boundary == self.passages[new].boundary
                && stops.binary_search(&i).is_err()
        };
        let mut i = 0;
        while i < self.items.len() {
            if !loose(i) {
                i += 1;
                continue;
            }
            let start = i;
            let Item::Sides { old, .. } = self.items[i] else { unreachable!() };
            let boundary = self.passages[old].boundary;
            i += 1;
            while i < self.items.len() && loose(i) {
                let Item::Sides { old, .. } = self.items[i] else { break };
                if self.passages[old].boundary != boundary {
                    break;
                }
                i += 1;
            }
            let sizes: Vec<_> = all[start..i].iter().map(|s| s.0).collect();
            if sizes[0].contains(&0.) {
                continue;
            }
            let run = Run::new(start..i, &sizes);
            for (k, h) in self.heights[start..i].iter_mut().enumerate() {
                *h = run.strips.height(k);
            }
            self.runs.push(run);
        }
    }
}

impl Previews {
    pub(crate) fn cell(&self, row: &dv_core::doc::Row, side: SelSide) -> Option<(f32, f32)> {
        if row.kind != RowKind::Read {
            return None;
        }
        let p = self.read.get(&(row.file as usize))?;
        let i = row.index as usize;
        p.run(i)?.rect(i, side)
    }

    pub(crate) fn flowing(&self, row: &dv_core::doc::Row) -> bool {
        row.kind == RowKind::Read && self.read.get(&(row.file as usize)).and_then(|p| p.run(row.index as usize)).is_some()
    }
}

struct Cell {
    row: usize,
    side: SelSide,
    top: f32,
    h: f32,
}

impl Review {
    pub(crate) fn cell_bounds(&self, row: usize, side: SelSide) -> Option<(f32, f32)> {
        self.previews.cell(self.doc.as_ref()?.rows.get(row)?, side)
    }

    pub(crate) fn block_offset(&self, row: usize, base: bool) -> f32 {
        let side = if base { SelSide::Old } else { SelSide::New };
        self.cell_bounds(row, side).map_or(0., |r| r.0)
    }

    /// Resolve a pointer through the chosen side's prefix sums. Only a drag
    /// may continue through blank space, clamped to the last block.
    pub(crate) fn row_on_side(&self, row: usize, side: SelSide, y: f32) -> Option<usize> {
        let r = self.doc.as_ref()?.rows.get(row)?;
        if !self.previews.flowing(r) {
            return Some(row);
        }
        let i = r.index as usize;
        let run = self.previews.read.get(&(r.file as usize))?.run(i)?;
        let first = row - (i - run.items.start);
        let column = &run.sides[usize::from(side == SelSide::New)];
        let local = y - self.layout.top(first);
        if local >= column.total() && !self.selecting {
            return None;
        }
        Some(first + column.row_at(local))
    }

    /// When both columns have visible text, anchor on the block whose top
    /// is nearest the upper edge. Its logical strip may be far above it.
    pub(crate) fn visible_block(&self, y: f32) -> Option<(usize, bool, f32)> {
        let row = self.layout.row_at(y);
        [SelSide::Old, SelSide::New]
            .into_iter()
            .filter_map(|side| {
                let at = self.row_on_side(row, side, y)?;
                let (dy, h) = self.cell_bounds(at, side)?;
                let top = self.layout.top(at) + dy;
                (top + h > y).then_some((at, side == SelSide::Old, top))
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
    }

    fn preview_range(&self, y: f32, h: f32, overdraw: usize) -> Range<usize> {
        let Some(doc) = self.doc.as_ref().filter(|_| !self.previews.read.is_empty()) else { return 0..0 };
        let visible = self.layout.visible(y, h, overdraw);
        if !self.one_file {
            return visible;
        }
        if !doc.is_shown(self.view_file) || !self.previews.read.contains_key(&self.view_file) {
            return 0..0;
        }
        let span = crate::diff_pane::file_span(doc, self.view_file);
        visible.start.max(span.start)..visible.end.min(span.end)
    }

    /// Find each visible cell once, even if its logical row is far above the
    /// viewport or the opposite column contains many short paragraphs.
    fn cells_in_view(&self, y: f32, h: f32, mut jump: impl FnMut(usize, SelSide, f32)) -> Vec<Cell> {
        let mut out = Vec::new();
        let Some(doc) = &self.doc else { return out };
        let visible = self.preview_range(y, h, 0);
        let mut index = visible.start;
        let end = visible.end;
        while index < end {
            let row = &doc.rows[index];
            let i = row.index as usize;
            let Some(run) = (row.kind == RowKind::Read).then(|| self.previews.read.get(&(row.file as usize))?.run(i)).flatten() else {
                index += 1;
                continue;
            };
            let first = index - (i - run.items.start);
            let top = self.layout.top(first);
            for (side, column) in [SelSide::Old, SelSide::New].into_iter().zip(&run.sides) {
                let end = top + column.total();
                let button = end.max(y) + 12.;
                if button < y + h && button + 40. < top + run.strips.total() && run.strips.total() - column.total() > self.viewport_height().max(80.) {
                    jump(first + run.items.len(), side, button - y);
                }
                if end <= y {
                    continue;
                }
                for k in column.visible(y - top, h, 1) {
                    out.push(Cell { row: first + k, side, top: top + column.top(k), h: column.height(k) });
                }
            }
            index = first + run.items.len();
        }
        out
    }

    pub(super) fn visible_preview_rows(&self, y: f32, h: f32) -> impl Iterator<Item = usize> {
        let normal = self.preview_range(y, h, 2);
        normal.chain(self.cells_in_view(y, h, |_, _, _| {}).into_iter().map(|c| c.row))
    }

    /// Draw on top of the virtual list's blank strips. The list supplies the
    /// card edges and centre rule, and clips the cells at the sticky header.
    pub(crate) fn render_columns(&self, clip: f32, bottom: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.previews.read.is_empty() {
            return Vec::new();
        }
        let width = (self.row_w() - 1.) / 2.;
        let mut buttons = Vec::new();
        let jump = |next, side, y| {
            // Only advertise an actual match, never a gap, source band or note.
            let Some((p, Item::Sides { old, new })) = self.preview_row(next) else { return };
            if old != new || !matches!(p.passages[*old].shown, Shown::Same { .. } | Shown::Changed { .. }) {
                return;
            }
            let x = if side == SelSide::Old { 0. } else { width + 1. };
            buttons.push(
                div()
                    .absolute()
                    .left(px(self.row_x0() + x))
                    .top(px(y))
                    .w(px(width))
                    .flex()
                    .justify_center()
                    .child(
                        crate::ui::text_button(("next-passage", next), "Next match ↓")
                            .debug_selector(move || format!("next-passage-{next}"))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_passage(next, false, cx))),
                    )
                    .into_any_element(),
            );
        };
        let mut cells: Vec<_> = self
            .cells_in_view(clip, (bottom - clip).max(0.), jump)
            .into_iter()
            .filter_map(|cell| {
                let (p, item) = self.preview_row(cell.row)?;
                let part = p.shown(item, cell.side)?;
                let (x, mark) = if cell.side == SelSide::Old { (0., Mark::Removed) } else { (width + 1., Mark::Added) };
                Some(
                    div()
                        .absolute()
                        .left(px(self.row_x0() + x))
                        .top(px(cell.top - clip))
                        .w(px(width))
                        .h(px(cell.h))
                        .child(self.read_cell(cell.row, p, part, mark, cell.side, cx))
                        .into_any_element(),
                )
            })
            .collect();
        cells.extend(buttons);
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shorter_blocks_flow_without_changing_row_identity() {
        let run = Run::new(4..8, &[[400., 40.], [20., 50.], [0., 60.], [0., 70.]]);
        assert_eq!(run.strips.total(), 420.);
        assert_eq!(run.rect(5, SelSide::Old), Some((360., 20.)));
        assert_eq!(run.rect(7, SelSide::New), Some((0., 70.)));
        assert_eq!(run.rect(7, SelSide::Old), None);
        assert_eq!(run.sides[0].row_at(180.), 0);
        assert_eq!(run.sides[1].row_at(180.), 3);
    }
}

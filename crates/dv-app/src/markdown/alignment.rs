//! Alignment inside matched blocks is geometry only. Empty space never
//! becomes a character, a source location, or a selectable table cell.

use super::*;
use document::{Passage, Shown};

/// What stands beside rows that only the other version has, `h` high.
pub(super) fn without(h: f32) -> Option<gpui::Div> {
    (h > 0.).then(|| div().flex_none().h(px(h)).bg(ca(SPLIT_EMPTY_BG)))
}

impl Laid {
    pub(super) fn before(&self, row: usize) -> f32 {
        self.before.get(row).copied().unwrap_or_default()
    }

    fn aligned(columns: Option<Columns>, count: usize) -> Self {
        Self { before: vec![0.; count], h: 0., columns, from: None }
    }
}

/// Before the next correspondence, both sequences consume their own space.
fn align(a: &[f32], b: &[f32], matches: &[(usize, usize)], left: &mut Laid, right: &mut Laid) -> f32 {
    let (mut i, mut j, mut top) = (0, 0, 0.);
    for &(x, y) in matches {
        let l: f32 = a[i..x].iter().sum();
        let r: f32 = b[j..y].iter().sum();
        left.before[x] = r.max(l) - l;
        right.before[y] = r.max(l) - r;
        top += l.max(r);
        (i, j) = (x, y);
    }
    top + a[i..].iter().sum::<f32>().max(b[j..].iter().sum())
}

impl Passage {
    /// The two layouts use the same wrapping constraints and row positions.
    /// A block with incompatible columns stays two independent versions.
    pub fn lay_pair(&self, w: f32, text: &WindowTextSystem) -> Option<[Laid; 2]> {
        let Shown::Changed { old, new, one: Some(_), rows } = &self.shown else { return None };
        if rows.is_empty() {
            return None;
        }
        let width = w - ux(old.x.max(new.x));
        let (mut left, mut right, a, b, pad) = match (&old.what, &new.what) {
            (What::Code { text: a, spans: sa, .. }, What::Code { text: b, spans: sb, .. }) => {
                let (size, row) = code_size(true);
                let heights = |s: &str, spans: &[(Range<usize>, Style)]| {
                    document::code_lines(s, spans)
                        .into_iter()
                        .map(|(line, runs)| super::rows(line, &runs, width - 2. * ux(CODE_PAD.0), size, text) as f32 * row)
                        .collect::<Vec<_>>()
                };
                let (a, b) = (heights(a, sa), heights(b, sb));
                (Laid::aligned(None, a.len()), Laid::aligned(None, b.len()), a, b, 2. * ux(CODE_PAD.1))
            }
            (What::Table { rows: a, .. }, What::Table { rows: b, .. }) => {
                let all: Vec<_> = a.iter().chain(b).collect();
                let mut cells: Vec<Vec<f32>> = all.iter().map(|r| r.iter().map(|c| c.width(text)).collect()).collect();
                let (widths, pad, _) = Columns::widths(&all, &cells, width, text);
                let other = cells.split_off(a.len());
                let columns = |r: &[Vec<Flow>], c| {
                    let col = Columns::at_widths(r, c, widths.clone(), pad, false, text);
                    let heights: Vec<_> = col.heights.iter().map(|h| h + 1.).collect();
                    (Laid::aligned(Some(col), r.len()), heights)
                };
                let ((left, a), (right, b)) = (columns(a, cells), columns(b, other));
                (left, right, a, b, 1.)
            }
            _ => return None,
        };
        let height = align(&a, &b, rows, &mut left, &mut right) + pad;
        (left.h, right.h) = (height, height);
        Some([left, right])
    }
}

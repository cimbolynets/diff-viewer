//! Keeping the reader's place when the diff shown is read again: the same code at the same
//! height, wherever its lines are by now.

use crate::review::Review;
use dv_core::model::{Diff, FileDiff, LineKind};
use dv_core::{DiffDocument, RowKind};
use std::collections::{HashMap, HashSet};

/// Lines from the top of the view on that can hold the place: the first ones may be gone.
const LINES: usize = 80;
/// Lines on either side that tell a line from others that read the same.
const AROUND: usize = 3;

/// What was at the top of the view, under the pinned header.
pub struct Place {
    /// The file at the top, in the document it was.
    pub file: usize,
    /// Where the row at the top starts, from there down (mostly a little above it).
    y: f32,
    /// The lines in view of the file at the top, with [`AROUND`] more on either side.
    lines: Vec<Line>,
    /// Which of `lines` are in view, and where they start.
    seen: Vec<(usize, f32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    /// A removed one: `no` is its number on the old side.
    removed: bool,
    no: u32,
    text: String,
}

impl Line {
    fn of(doc: &DiffDocument, line: u32) -> Line {
        let l = &doc.diff.lines[line as usize];
        let removed = l.kind == LineKind::Removed;
        Line { removed, no: if removed { l.old_no } else { l.new_no }, text: doc.diff.line_text(l).to_owned() }
    }

    fn same(&self, other: &Line) -> bool {
        self.removed == other.removed && self.text == other.text
    }
}

/// Lines of `file` that have a number, in the order they are read in.
fn numbered(doc: &DiffDocument, file: usize) -> Vec<u32> {
    doc.lines_of(file).filter(|&l| doc.diff.lines[l as usize].kind != LineKind::NoNewline).collect()
}

/// Equal lines right above and below `a[i]` and `b[j]`.
fn alike_around(a: &[Line], i: usize, b: &[Line], j: usize) -> usize {
    let same = |x: Option<&Line>, y: Option<&Line>| x.zip(y).is_some_and(|(x, y)| x.same(y));
    let above = (1..=AROUND).take_while(|&k| i >= k && j >= k && same(a.get(i - k), b.get(j - k))).count();
    let below = (1..=AROUND).take_while(|&k| same(a.get(i + k), b.get(j + k))).count();
    above + below
}

/// Which file of `old` each one of `new` is: that of the same path, or (renamed since) one
/// that isn't there any more and comes from the same file.
pub fn same_files(old: &Diff, new: &Diff) -> Vec<Option<usize>> {
    let by_path: HashMap<&str, usize> = old.files.iter().enumerate().map(|(i, f)| (f.path(), i)).collect();
    let mut was: Vec<Option<usize>> = new.files.iter().map(|f| by_path.get(f.path()).copied()).collect();
    let kept: HashSet<usize> = was.iter().flatten().copied().collect();
    let from = |f: &FileDiff| f.old_path.clone();
    let by_origin: HashMap<String, usize> = old.files.iter().enumerate().filter(|(i, _)| !kept.contains(i)).filter_map(|(i, f)| Some((from(f)?, i))).collect();
    for (w, f) in was.iter_mut().zip(&new.files) {
        if w.is_none() {
            *w = from(f).and_then(|p| by_origin.get(&p).copied());
        }
    }
    was
}

impl Place {
    /// The row of `file` that has the place now, and where it should start.
    fn find(&self, doc: &DiffDocument, file: usize) -> (usize, f32) {
        let header = doc.file_rows[file] as usize;
        let Some(&(first, _)) = self.seen.first() else { return (header, self.y) };
        let order = numbered(doc, file);
        let now: Vec<Line> = order.iter().map(|&l| Line::of(doc, l)).collect();
        let mut reading: HashMap<&str, Vec<usize>> = HashMap::new();
        for (j, l) in now.iter().enumerate() {
            reading.entry(&l.text).or_default().push(j);
        }
        for &(i, y) in &self.seen {
            let line = &self.lines[i];
            let there: Vec<usize> =
                reading.get(line.text.as_str()).into_iter().flatten().copied().filter(|&j| now[j].same(line)).collect();
            let best = there.iter().map(|&j| (alike_around(&self.lines, i, &now, j), j)).max_by_key(|&(alike, j)| (alike, std::cmp::Reverse(now[j].no.abs_diff(line.no))));
            let Some((alike, j)) = best else { continue };
            let telling = there.len() == 1 && line.text.chars().filter(|c| c.is_alphanumeric()).count() >= 4;
            if (alike >= 2 || telling)
                && let Some(row) = doc.line_row(order[j])
            {
                return (row as usize, y);
            }
        }
        // All of it was rewritten: the line with that number, or the next one shown.
        let was = &self.lines[first];
        let near = (order.iter().zip(&now)).find(|(_, l)| l.removed == was.removed && l.no >= was.no);
        (near.and_then(|(&l, _)| doc.line_row(l)).map_or(header, |r| r as usize), self.y)
    }
}

impl Review {
    pub(crate) fn place(&self) -> Option<Place> {
        let doc = self.doc.as_ref()?;
        let (top, under_header) = (self.top_row(), self.nav_y() + self.head_h());
        let file = doc.rows.get(top)?.file as usize;
        let start = |row: usize| self.layout.top(row) - under_header;
        let mut place = Place { file, y: start(top), lines: Vec::new(), seen: Vec::new() };
        if doc.rows[top].kind == RowKind::FileHeader {
            return Some(place);
        }
        let order = numbered(doc, file);
        let at: HashMap<u32, usize> = order.iter().enumerate().map(|(i, &l)| (l, i)).collect();
        place.seen = (top..doc.rows.len())
            .take_while(|&r| doc.rows[r].file as usize == file)
            .filter_map(|r| Some((*at.get(&doc.rows[r].line()?)?, start(r))))
            .take(LINES)
            .collect();
        let Some((first, last)) = place.seen.iter().map(|s| s.0).min().zip(place.seen.iter().map(|s| s.0).max()) else { return Some(place) };
        let from = first.saturating_sub(AROUND);
        place.lines = order[from..(last + AROUND + 1).min(order.len())].iter().map(|&l| Line::of(doc, l)).collect();
        place.seen.iter_mut().for_each(|s| s.0 -= from);
        // The row at the top may be a hunk's header, which can't be found again: the first
        // line after it is what stays where it was.
        place.y = place.seen[0].1;
        Some(place)
    }

    /// Scrolls to where `place` is in the document shown now, whose file `file` it is in.
    pub(crate) fn go_back_to(&mut self, place: &Place, file: usize) {
        let Some(doc) = self.doc.as_ref().filter(|d| d.is_shown(file)) else { return };
        let (row, y) = place.find(doc, file);
        // Into the row as far as before, but not past it.
        self.set_scroll_y(self.layout.top(row) - y.max(-self.layout.height(row)) - self.head_h());
    }
}

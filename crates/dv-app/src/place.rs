//! Keeping the reader's place when the diff shown is read again: the same code at the same
//! height, wherever its lines are by now.

use crate::hold::{Anchor, On, Why};
use crate::review::Review;
use crate::selection::SelSide;
use dv_core::model::LineKind;
use dv_core::{DiffDocument, RowKind};
use std::collections::HashMap;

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

/// Whether a line that reads `text` is known by that, if no other reads the same.
pub(crate) fn is_telling(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 4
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

impl Place {
    /// The line of `file` that has the place now, if one does, and where it should start.
    fn find(&self, doc: &DiffDocument, file: usize) -> (Option<u32>, f32) {
        let Some(&(first, _)) = self.seen.first() else { return (None, self.y) };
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
            let telling = there.len() == 1 && is_telling(&line.text);
            if (alike >= 2 || telling) && doc.line_row(order[j]).is_some() {
                return (Some(order[j]), y);
            }
        }
        // All of it was rewritten: the line with that number, or the next one shown.
        let was = &self.lines[first];
        let near = (order.iter().zip(&now)).find(|(_, l)| l.removed == was.removed && l.no >= was.no);
        (near.map(|(&l, _)| l), self.y)
    }
}

impl Place {
    /// The header of `file`, `y` under the pinned one.
    fn header(file: usize, y: f32) -> Place {
        Place { file, y, lines: Vec::new(), seen: Vec::new() }
    }
}

impl Review {
    /// The places in view, one in each file, from the top on: the first of those that are still there
    /// is what stays.
    pub(crate) fn places(&self) -> Vec<Place> {
        let mut places: Vec<Place> = self.place().into_iter().collect();
        let (Some(doc), Some(first)) = (self.shown.doc.as_ref().filter(|_| !self.one_file), places.first().map(|p| p.file)) else { return places };
        let (top, bottom) = (self.nav_y(), self.nav_y() + self.viewport_height());
        let under = doc.order.iter().map(|&f| f as usize).skip_while(|&f| f != first).skip(1);
        let headers = under.map(|f| (f, self.shown.layout.top(doc.file_rows[f] as usize))).take_while(|&(_, y)| y < bottom);
        places.extend(headers.map(|(f, y)| Place::header(f, y - top - self.head_h())));
        places
    }

    /// Goes to the start of `file`.
    pub(crate) fn go_to_header(&mut self, file: usize) {
        self.go_back_to(&Place::header(file, -self.head_h()), file);
    }

    pub(crate) fn place(&self) -> Option<Place> {
        let doc = self.shown.doc.as_ref()?;
        // What is written in stays where it is.
        let (top, under_header) = (self.top_row().max(self.written_at().map_or(0, |w| w.0)), self.nav_y() + self.head_h());
        let file = doc.rows.get(top)?.file as usize;
        let start = |row: usize| self.shown.layout.top(row) - under_header;
        let mut place = Place { file, y: start(top), lines: Vec::new(), seen: Vec::new() };
        if doc.rows[top].kind == RowKind::FileHeader {
            return Some(place);
        }
        let order = numbered(doc, file);
        let at: HashMap<u32, usize> = order.iter().enumerate().map(|(i, &l)| (l, i)).collect();
        place.seen = (top..doc.rows.len())
            .take_while(|&r| doc.rows[r].file as usize == file)
            .filter_map(|r| {
                let line = doc.first_line(r)?;
                Some((*at.get(&line)?, start(r) + self.cell_bounds(r, doc.diff.lines[line as usize].kind.into()).map_or(0., |b| b.0)))
            })
            .take(LINES)
            .collect();
        let Some((first, last)) = place.seen.iter().map(|s| s.0).min().zip(place.seen.iter().map(|s| s.0).max()) else {
            // It has no lines (a card, say): its header is what can be found again.
            return Some(Place::header(file, start(doc.file_rows[file] as usize)));
        };
        let from = first.saturating_sub(AROUND);
        place.lines = order[from..(last + AROUND + 1).min(order.len())].iter().map(|&l| Line::of(doc, l)).collect();
        place.seen.iter_mut().for_each(|s| s.0 -= from);
        // The row at the top may be a hunk's header, which can't be found again: the first
        // line after it is what stays where it was.
        place.y = place.seen[0].1;
        Some(place)
    }

    /// The row with a text being written under it, in view, and the side it is on.
    pub(crate) fn written_at(&self) -> Option<(usize, SelSide)> {
        let c = &self.comments;
        let (from, to) = (self.nav_y(), self.nav_y() + self.viewport_height());
        c.drafts.iter().filter_map(|d| c.card_of(d.id)).find_map(|card| {
            let slot = c.slots.iter().find(|s| s.cards.contains(&card))?;
            let row = slot.row as usize;
            // Rows of files not shown one at a time take no room.
            self.card_top(card).filter(|&(top, h)| self.shown.layout.height(row) > 0. && top < to && top + h > from).map(|_| (row, c.side(card).into()))
        })
    }

    /// Scrolls to where `place` is in the document shown now, whose file `file` it is in.
    pub(crate) fn go_back_to(&mut self, place: &Place, file: usize) {
        let Some(doc) = self.shown.doc.as_ref().filter(|d| d.is_shown(file)) else { return };
        let (line, y) = place.find(doc, file);
        let at = line.and_then(|l| Some((l, doc.line_row(l)? as usize)));
        let row = at.map_or(doc.file_rows[file] as usize, |a| a.1);
        let h = at.and_then(|(l, row)| self.cell_bounds(row, doc.diff.lines[l as usize].kind.into())).map_or(self.shown.layout.height(row), |b| b.1);
        // Into the row as far as before, but not past it.
        let y = if place.lines.is_empty() { y } else { y.max(-h) };
        self.hold_at(Anchor::new(file, at.map_or(On::Header, |(l, _)| On::Line(l)), y + self.head_h()), Why::Relaid);
    }
}

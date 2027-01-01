//! What is read stays where it is in the view while the rows around it change: at once for the
//! rows that are laid out, and until everything is as high as it will be. Passages are measured, comments
//! placed and files viewed folded only after that, and until then the diff can end too early for the
//! place to be reached.

use crate::review::Review;
use crate::selection::SelSide;
use dv_core::RowKind;

/// Something in a file that has a place in the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum On {
    Header,
    /// A line of the diff, by its index.
    Line(u32),
    /// A block of a file shown as it reads, on the old side (`base`) or the new one.
    Block { base: bool, block: u32 },
}

/// What is to stay where it is: the first of `on` that is still shown, each with where it starts, from
/// the top of the view.
#[derive(Clone, Debug)]
pub(crate) struct Anchor {
    pub file: usize,
    on: Vec<(On, f32)>,
}

impl Anchor {
    pub fn new(file: usize, on: On, y: f32) -> Anchor {
        Anchor { file, on: vec![(on, y)] }
    }

    /// The block it is, if it is one: the side, which one, and where it starts.
    pub fn block(&self) -> Option<(bool, u32, f32)> {
        self.on.iter().find_map(|&(on, y)| if let On::Block { base, block } = on { Some((base, block, y)) } else { None })
    }
}

/// Why something is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Why {
    /// The reader went back to it, and it can be anywhere in the view.
    GoneBack,
    /// It was at the top of the view when the layout changed.
    Relaid,
}

/// An [`Anchor`] that the view follows, until the reader scrolls.
pub(crate) struct Hold {
    /// The diff it is in ([`ShownDiff::serial`](crate::shown::ShownDiff::serial)).
    diff: u64,
    anchor: Anchor,
    why: Why,
    /// Where the view was left. Scrolled since, it holds nothing.
    left: f32,
    /// Everything is as high as it will be, with the place at this scroll position. The view doesn't
    /// follow it any more, but the next layout is of the same place, if that is still there: it can be
    /// out of reach in this one, which ends sooner.
    settled: Option<f32>,
}

/// Whether two places in the diff are one: added up in another order, they differ by a little on a
/// screen where they aren't whole numbers.
fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

impl Review {
    /// The row that `on` of `file` is in, if it is shown.
    fn row_on(&self, file: usize, on: On) -> Option<usize> {
        let doc = self.shown.doc.as_ref().filter(|d| d.is_shown(file))?;
        match on {
            On::Header => Some(doc.file_rows[file] as usize),
            On::Line(line) => doc.line_row(line).map(|r| r as usize),
            On::Block { base, block } => doc.block_row(file, base, block),
        }
    }

    /// Where `on` of `file` starts in the diff.
    fn top_on(&self, file: usize, on: On) -> Option<f32> {
        let row = self.row_on(file, on)?;
        let side = match on {
            On::Header => return Some(self.shown.layout.top(row)),
            On::Line(line) => self.shown.doc.as_ref()?.diff.lines[line as usize].kind.into(),
            On::Block { base, .. } => if base { SelSide::Old } else { SelSide::New },
        };
        Some(self.shown.layout.top(row) + self.cell_bounds(row, side).map_or(0., |b| b.0))
    }

    /// Where to scroll for `anchor` to be where it was. The diff can end before that.
    fn scroll_for_anchor(&self, anchor: &Anchor) -> Option<f32> {
        anchor.on.iter().find_map(|&(on, y)| Some(self.top_on(anchor.file, on)? - y))
    }

    /// Scrolls to have `anchor` where it was, and holds it there.
    pub(crate) fn hold_at(&mut self, anchor: Anchor, why: Why) {
        let Some(y) = self.scroll_for_anchor(&anchor) else { return };
        match why {
            Why::GoneBack => self.jump_to(y),
            Why::Relaid => self.set_scroll_y(y),
        }
        // What is written in stays where it is instead.
        let written = why == Why::Relaid && self.written_at().is_some();
        self.shown.hold = (!written).then(|| Hold { diff: self.shown.serial, anchor, why, left: self.scroll_y(), settled: None });
    }

    /// Goes back to `on` of `file`, `y` from the top of the view.
    pub(crate) fn put_back(&mut self, file: usize, on: On, y: f32) {
        let Some(row) = self.row_on(file, on) else { return };
        self.show_file_of_row(row);
        self.hold_at(Anchor::new(file, on, y), Why::GoneBack);
    }

    /// What is held, with the view scrolled to `now`.
    fn held(&self, now: f32) -> Option<&Hold> {
        let hold = self.shown.hold.as_ref().filter(|h| h.diff == self.shown.serial && same(h.left, now) && (!self.one_file || self.shown.view_file == h.anchor.file))?;
        // Rows over it can have come or gone since with nothing scrolled.
        hold.settled.is_none_or(|y| self.scroll_for_anchor(&hold.anchor).is_some_and(|now| same(now, y))).then_some(hold)
    }

    /// The file gone back to, while it is held. Not for its header alone.
    pub(crate) fn file_gone_back_to(&self) -> Option<usize> {
        let hold = self.held(self.scroll_y()).filter(|h| h.why == Why::GoneBack && h.settled.is_none())?;
        hold.anchor.on.iter().any(|a| a.0 != On::Header).then_some(hold.anchor.file)
    }

    /// Where the view goes as the heights change, scrolled to `now` before.
    pub(crate) fn scroll_held(&self, now: f32) -> Option<f32> {
        self.scroll_for_anchor(&self.held(now).filter(|h| h.settled.is_none())?.anchor)
    }

    /// Rows came or went, with the view scrolled to `now` before: what is held is where it was.
    /// Whether anything is.
    pub(crate) fn stay_held(&mut self, now: f32) -> bool {
        let Some(y) = self.scroll_held(now) else { return false };
        self.set_scroll_y(y);
        self.left_holding();
        true
    }

    /// The view was scrolled for what is held.
    pub(crate) fn left_holding(&mut self) {
        let now = self.scroll_y();
        if let Some(h) = &mut self.shown.hold {
            h.left = now;
        }
    }

    /// Nothing changes its height by itself any more.
    pub(crate) fn settle_hold(&mut self) {
        if let Some(mut hold) = self.shown.hold.take_if(|h| h.settled.is_none()).filter(|h| h.why == Why::Relaid) {
            hold.settled = self.scroll_for_anchor(&hold.anchor);
            self.shown.hold = hold.settled.is_some().then_some(hold);
        }
    }

    /// What stays where it is in another layout: what the last one was for, if the reader didn't scroll
    /// since, or else what is at the top.
    pub(crate) fn anchor(&self) -> Option<Anchor> {
        self.held(self.scroll_y()).map(|h| h.anchor.clone()).or_else(|| self.top_anchor())
    }

    /// The first row at or below the top of the view that can be found again, and where it is in the
    /// view.
    pub(crate) fn top_anchor(&self) -> Option<Anchor> {
        let doc = self.shown.doc.as_ref()?;
        if let Some((row, base, _)) = self.visible_block(self.nav_y() + self.head_h()) {
            let mut anchor = self.block_anchor(row, base)?;
            let no = doc.read_row(row).map_or(0, |p| if base { p.old.0 } else { p.new.0 });
            let y = anchor.on[0].1;
            anchor.on.extend(doc.line_numbered(anchor.file, base, no).map(|line| (On::Line(line), y)));
            return Some(anchor);
        }
        let y = |row: usize| self.shown.layout.top(row) - self.scroll_y();
        let block = |row: usize| {
            let p = doc.read_row(row).filter(|p| p.says.iter().any(Option::is_some))?;
            // Of two versions, the old one is over the new one.
            let old = p.block(true).filter(|_| self.cell_bounds(row, SelSide::Old).is_none_or(|(dy, _)| dy < 0.5));
            Some((On::Block { base: old.is_some(), block: old.or(p.block(false))? }, y(row)))
        };
        // A picture, or a card, has nothing in it to find again: it goes with its header.
        let whole = |row: usize| {
            let r = &doc.rows[row];
            r.kind == RowKind::Card || r.kind == RowKind::Read && doc.is_read_instead(r.file as usize)
        };
        let (row, block) = (self.top_row()..doc.rows.len()).find_map(|r| {
            let block = block(r);
            (whole(r) || block.is_some() || doc.first_line(r).is_some()).then_some((r, block))
        })?;
        if whole(row) {
            let file = doc.rows[row].file as usize;
            return Some(Anchor::new(file, On::Header, y(doc.file_rows[file] as usize)));
        }
        let line = (row..doc.rows.len()).find_map(|r| Some((On::Line(doc.first_line(r)?), y(r))));
        Some(Anchor { file: doc.rows[row].file as usize, on: block.into_iter().chain(line).collect() })
    }

    /// The block that row `row` of a file shown as it reads has on a side.
    pub(crate) fn block_anchor(&self, row: usize, base: bool) -> Option<Anchor> {
        let doc = self.shown.doc.as_ref()?;
        let block = doc.read_row(row)?.block(base)?;
        let y = self.shown.layout.top(row) + self.block_offset(row, base) - self.scroll_y();
        Some(Anchor::new(doc.rows[row].file as usize, On::Block { base, block }, y))
    }
}

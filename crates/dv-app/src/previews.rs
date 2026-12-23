//! Markdown files as they read instead of as they are written: in the diff, with what changed in
//! them, and whole in a tab of their own. A file's rows are blocks then, not lines; each knows the
//! lines it is, so that comments, search and going through the changes find their way.
//!
//! They are read, and measured, with the diff they are in, before it is shown.

use crate::diff_pane::{eid, expand_button};
use crate::markdown::document::{self, Passage, Shown};
use crate::markdown::pictures::{self, Picture, files_at};
use crate::markdown::spots::{Hit, Lit};
use crate::markdown::{Block, Laid, Leads, Mark};
use crate::review::{Review, ReviewEvent, app_icon};
use crate::selection::SelSide;
use crate::theme::*;
use crate::ui::{TipExt, icon_button};
use dv_core::git::Repo;
use dv_core::model::{Diff, FileStatus, LineKind};
use dv_core::{DiffDocument, Match, ReadRow, Reading, RowKind, Said};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderImage, SharedString, StatefulInteractiveElement, Styled,
    SvgRenderer, TextSystem, WindowTextSystem, div, px,
};
use gpui_component::{Icon, IconName};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Blocks shown around a changed one.
const AROUND: usize = 2;
/// Fewer than this are not left out.
const FEWEST: usize = 3;
/// Lines that a click shows more of what was left out, as around a hunk.
const STEP: u32 = 20;
/// Text is no wider than this: longer lines are hard to read.
const WIDEST: f32 = 860.;
/// Under a block.
const BELOW: f32 = 4.;
const BAND_H: f32 = 26.;

/// Whether a file can be shown as it reads.
pub fn reads(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| ["md", "markdown", "mdx"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The files of a document that are shown as they read, by their place in it.
pub type Previewed = HashMap<usize, Preview>;

#[derive(Default)]
pub struct Previews {
    /// The files asked for, by path.
    wanted: HashSet<String>,
    read: Previewed,
    /// Read with the document that is to be shown next.
    pub coming: Previewed,
    /// Those being read after the document was, which has this serial.
    reading: HashSet<usize>,
    serial: u64,
    /// The width they were laid out for.
    w: f32,
    /// Pictures that aren't shown any more: the window still has them.
    gone: Vec<Arc<RenderImage>>,
}

impl Previews {
    pub fn want(&mut self, path: String) {
        self.wanted.insert(path);
    }

    /// Takes what is shown away, with the document it is of.
    pub fn put_aside(&mut self) -> Previewed {
        std::mem::take(&mut self.read)
    }

    #[cfg(test)]
    pub fn pictures_shown(&self) -> std::collections::BTreeSet<gpui::ImageId> {
        self.read.values().flat_map(Preview::pictures).map(|p| p.data().id).collect()
    }

    pub fn drop_pictures(&mut self, of: Previewed) {
        let mut still: HashSet<_> = self.read.values().flat_map(Preview::pictures).map(|p| p.data().id).collect();
        // One that is there many times goes once.
        self.gone.extend(of.values().flat_map(Preview::pictures).map(Picture::data).filter(|p| still.insert(p.id)).cloned());
    }
}

/// A file read as a document, or what changed in it.
pub struct Preview {
    passages: Vec<Passage>,
    items: Vec<Item>,
    /// What is shown of what was left out, and the lines that differ only in the source, by the
    /// passage they are under.
    opened: HashSet<usize>,
    sources: HashSet<usize>,
    laid: RefCell<LaidOut>,
    said: RefCell<HashMap<(usize, Which), Said>>,
}

/// Blocks laid out, and for what width and sizes.
type LaidOut = (Option<(f32, Metrics)>, HashMap<(usize, Which), Arc<Laid>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Which {
    One,
    Old,
    New,
}

/// A row.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// A passage in one column.
    Part(usize, Which, Mark),
    /// Its two versions side by side.
    Sides(usize),
    /// Passages left out, from one up to another.
    Gap(usize, usize),
    /// So many lines that changed, though nothing that is read did: after a passage.
    Source(usize, usize),
}

/// Where the sides of a diff are read from: the old one, if there is one, and the new one (`None`:
/// the working tree). A file in its own tab is all there, but for its pictures.
#[derive(Clone)]
pub struct Sides {
    pub old: Option<String>,
    pub new: Option<String>,
    pub whole: bool,
}

/// Reads files as documents, away from the window.
#[derive(Clone)]
pub struct Reader {
    wanted: HashSet<String>,
    svg: SvgRenderer,
    /// The pictures that are shown.
    known: Vec<Picture>,
    /// What they will be laid out by: for one column, and for each of two.
    text: Arc<TextSystem>,
    metrics: Metrics,
    w: [f32; 2],
    split: bool,
}

impl Reader {
    /// Reads those files of `diff` that are asked for.
    pub fn read(&self, repo: &Repo, diff: &Diff, sides: &Sides) -> Previewed {
        let files = diff.files.iter().enumerate().filter(|(_, f)| !f.binary && self.wanted.contains(f.path()));
        files.filter_map(|(i, _)| Some((i, self.read_file(repo, diff, i, sides)?))).collect()
    }

    /// `None`: there is nothing in it that reads.
    fn read_file(&self, repo: &Repo, diff: &Diff, file: usize, sides: &Sides) -> Option<Preview> {
        let f = &diff.files[file];
        let (old_path, new_path) = (f.old_path.as_deref().filter(|_| f.status != FileStatus::Added), f.new_path.as_deref().filter(|_| f.status != FileStatus::Deleted));
        let (old_rev, new_rev) = (sides.old.as_deref(), sides.new.as_deref());
        let text = |rev: Option<&str>, path: &str| repo.read_file(rev, path).ok().flatten().map(|b| String::from_utf8_lossy(&b).into_owned());
        let sides_read = || {
            let mut read = pictures::each(&[true, false], |&base| if base { text(Some(old_rev?), old_path?) } else { text(new_rev, new_path?) });
            let new = read.pop().flatten();
            (read.pop().flatten(), new)
        };
        let (old, new) = match &f.since_viewed {
            _ if sides.whole => (None, Some(diff.lines.iter().filter(|l| l.kind != LineKind::NoNewline).flat_map(|l| [diff.line_text(l), "\n"]).collect())),
            Some(s) => (Some(s.was.to_string()), Some(s.now.to_string())),
            None => sides_read(),
        };
        // Those of the old version first.
        let mut read = [document::read(old.as_deref().unwrap_or_default()), document::read(new.as_deref().unwrap_or_default())];
        let paths = [old_path, new_path].map(|p| p.unwrap_or(f.path()));
        pictures::load(&mut read, &paths, &self.known, &self.svg, |side, paths| repo.read_files(if side == 0 { old_rev } else { new_rev }, paths).unwrap_or_default());
        let [was, now] = read;
        let passages = match (old, new) {
            (_, Some(_)) if sides.whole => document::alone(now, Shown::Same, false),
            (Some(_), Some(_)) => document::compare(&was, &now),
            (None, Some(_)) => document::alone(now, Shown::Added, false),
            (Some(_), None) => document::alone(was, Shown::Removed, true),
            (None, None) => return None,
        };
        let preview = Preview::of(passages)?;
        self.measure(&preview, self.split && f.additions > 0 && f.deletions > 0, sides.whole);
        Some(preview)
    }

    /// Lays out what will be shown of it: a long document takes a while.
    fn measure(&self, p: &Preview, split: bool, whole: bool) {
        // Sizes are each thread's own.
        set_metrics(self.metrics);
        let (w, text) = (self.w[usize::from(split)], WindowTextSystem::new(self.text.clone()));
        if w <= 0. {
            return;
        }
        p.laid.borrow_mut().0 = Some((w, self.metrics));
        for (i, passage) in p.passages.iter().enumerate().filter(|(_, p)| whole || p.is_change()) {
            let all = if split || passage.block(Which::One).is_none() { &[Which::Old, Which::New][..] } else { &[Which::One] };
            for &which in all {
                p.laid(i, which, w, &text);
            }
        }
    }
}

impl Passage {
    fn block(&self, which: Which) -> Option<&Block> {
        match (&self.shown, which) {
            (Shown::Same(b), _) => Some(b),
            (Shown::Added(b), Which::One | Which::New) | (Shown::Removed(b), Which::One | Which::Old) => Some(b),
            (Shown::Changed { one, .. }, Which::One) => one.as_deref(),
            (Shown::Changed { old, .. }, Which::Old) => Some(old),
            (Shown::Changed { new, .. }, Which::New) => Some(new),
            _ => None,
        }
    }

    fn blocks(&self) -> impl Iterator<Item = &Block> {
        [Which::Old, Which::New].into_iter().filter_map(|w| self.block(w))
    }

    /// Whether line `no` of a side is in it.
    fn has(&self, base: bool, no: u32) -> bool {
        let (from, to) = if base { self.old } else { self.new };
        from > 0 && (from..=to).contains(&no)
    }
}

/// Of the passages `old` has, which one of `new` each is, if it is there as it was.
fn same(old: &Preview, new: &Preview) -> HashMap<usize, usize> {
    let keys = |p: &Preview| p.passages.iter().map(|p| p.blocks().map(Block::key).collect::<Vec<_>>()).collect::<Vec<_>>();
    let (a, b) = (keys(old), keys(new));
    let mut out = HashMap::new();
    let (mut i, mut j) = (0, 0);
    for (o, n) in dv_core::worddiff::differences(&a, &b).into_iter().chain([(a.len()..a.len(), b.len()..b.len())]) {
        out.extend((i..o.start).zip(j..n.start));
        (i, j) = (o.end, n.end);
    }
    out
}

impl Preview {
    fn of(passages: Vec<Passage>) -> Option<Preview> {
        (!passages.is_empty()).then(|| Preview { passages, items: Vec::new(), opened: HashSet::new(), sources: HashSet::new(), laid: RefCell::default(), said: RefCell::default() })
    }

    fn pictures(&self) -> impl Iterator<Item = &Picture> {
        self.passages.iter().flat_map(Passage::blocks).filter_map(Block::picture)
    }

    /// Whether `other` shows the same at the same lines.
    fn is_as(&self, other: &Preview) -> bool {
        let all = |p: &Passage| (p.old, p.new, p.is_change(), p.blocks().map(Block::key).collect::<Vec<_>>());
        self.passages.len() == other.passages.len() && self.passages.iter().zip(&other.passages).all(|(a, b)| all(a) == all(b))
    }

    /// Its rows. `whole`: a file in its own tab, all of it.
    fn lay_rows(&mut self, doc: &DiffDocument, file: usize, whole: bool) -> Reading {
        let source = self.only_in_source(doc, file);
        let n = self.passages.len();
        let mut shown: Vec<bool> = (0..n).map(|i| whole || self.opened.contains(&i)).collect();
        for i in (0..n).filter(|i| self.passages[*i].is_change() || source.contains_key(i)) {
            shown[i.saturating_sub(AROUND)..(i + AROUND + 1).min(n)].fill(true);
        }
        // Whatever the diff's lines show is: no comment on them, and nothing found, is left out.
        let mut in_diff = [HashSet::new(), HashSet::new()];
        for line in doc.lines_of(file).map(|l| &doc.diff.lines[l as usize]).filter(|l| !doc.diff.line_text(l).trim().is_empty()) {
            in_diff[0].insert(line.old_no);
            in_diff[1].insert(line.new_no);
        }
        for (shown, p) in shown.iter_mut().zip(&self.passages) {
            let any = |(from, to): (u32, u32), of: &HashSet<u32>| from > 0 && (from..=to).any(|no| of.contains(&no));
            *shown = *shown || any(p.old, &in_diff[0]) || any(p.new, &in_diff[1]);
        }
        let split = doc.split_file(file);
        let (mut items, mut rows) = (Vec::new(), Vec::new());
        let mut put = |item: Item, row: ReadRow| {
            items.push(item);
            rows.push(row);
        };
        let mut i = 0;
        while i < n {
            if !shown[i] {
                let end = (i..n).find(|&k| shown[k]).unwrap_or(n);
                // A few left out take no less room than they save.
                if end - i > FEWEST {
                    let span = |side: fn(&Passage) -> (u32, u32)| (side(&self.passages[i]).0, side(&self.passages[end - 1]).1);
                    put(Item::Gap(i, end), ReadRow { old: span(|p| p.old), new: span(|p| p.new), ..ReadRow::default() });
                    i = end;
                    continue;
                }
                shown[i..end].fill(true);
            }
            let p = &self.passages[i];
            let (old, new, none) = (p.old, p.new, (0, 0));
            let mut part = |which: Which, mark: Mark, old, new, removed, added| {
                put(Item::Part(i, which, mark), ReadRow { old, new, removed, added, says: [self.said(i, which), None], ..ReadRow::default() });
            };
            match &p.shown {
                shown if split => {
                    let change = p.is_change();
                    let (removed, added) = (change && !matches!(shown, Shown::Added(_)), change && !matches!(shown, Shown::Removed(_)));
                    put(Item::Sides(i), ReadRow { old, new, removed, added, says: [self.said(i, Which::Old), self.said(i, Which::New)], ..ReadRow::default() });
                }
                Shown::Same(_) => part(Which::One, Mark::None, old, new, false, false),
                Shown::Added(_) => part(Which::One, Mark::Added, none, new, false, true),
                Shown::Removed(_) => part(Which::One, Mark::Removed, old, none, true, false),
                Shown::Changed { one: Some(_), .. } => part(Which::One, Mark::None, old, new, true, true),
                Shown::Changed { .. } => {
                    part(Which::Old, Mark::Removed, old, none, true, false);
                    part(Which::New, Mark::Added, none, new, false, true);
                }
            }
            if let Some(lines) = source.get(&i) {
                let of = |kind: LineKind| lines.iter().filter(|&&l| doc.diff.lines[l as usize].kind == kind).count();
                let (removed, added) = (of(LineKind::Removed), of(LineKind::Added));
                let row = ReadRow { removed: removed > 0, added: added > 0, lines: lines.clone(), open: self.sources.contains(&i), ..ReadRow::default() };
                put(Item::Source(i, removed + added), row);
            }
            i += 1;
        }
        self.items = items;
        Reading { rows }
    }

    /// The changed lines that no changed passage is of, by the passage they are in or after: those of
    /// passages in a row are told of once, after the last.
    fn only_in_source(&self, doc: &DiffDocument, file: usize) -> BTreeMap<usize, Vec<u32>> {
        let mut told = [HashSet::new(), HashSet::new()];
        for p in self.passages.iter().filter(|p| p.is_change() || p.renumbered) {
            told[0].extend(p.old.0..=p.old.1);
            told[1].extend(p.new.0..=p.new.1);
        }
        let mut out: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        let mut last = None;
        for l in doc.lines_of(file) {
            let line = &doc.diff.lines[l as usize];
            let (side, no) = match line.kind {
                LineKind::Removed => (0, line.old_no),
                LineKind::Added => (1, line.new_no),
                // That there is no new line at the end is said under the last line.
                LineKind::NoNewline if last.is_some_and(|(_, at)| at + 1 == l) => {
                    out.entry(last.map_or(0, |l| l.0)).or_default().push(l);
                    continue;
                }
                _ => continue,
            };
            if told[side].contains(&no) || doc.diff.line_text(line).trim().is_empty() {
                continue;
            }
            let start = |p: &Passage| if side == 0 { p.old.0 } else { p.new.0 };
            let at = self.passages.iter().rposition(|p| (1..=no).contains(&start(p))).unwrap_or(0);
            out.entry(at).or_default().push(l);
            last = Some((at, l));
        }
        let mut merged: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (at, lines) in out {
            // What changed itself is told of between them.
            let before = at.checked_sub(1).filter(|_| !self.passages[at].is_change()).and_then(|b| merged.remove(&b));
            let mut all = before.unwrap_or_default();
            all.extend(lines);
            all.sort_unstable();
            merged.insert(at, all);
        }
        merged
    }

    /// What passage `i` says.
    fn said(&self, i: usize, which: Which) -> Option<Said> {
        let block = self.passages[i].block(which)?;
        Some(self.said.borrow_mut().entry((i, which)).or_insert_with(|| block.said()).clone())
    }

    /// Passage `i` laid out, `w` wide.
    fn laid(&self, i: usize, which: Which, w: f32, text: &WindowTextSystem) -> Option<Arc<Laid>> {
        let block = self.passages[i].block(which)?;
        if let Some(laid) = self.laid.borrow().1.get(&(i, which)) {
            return Some(laid.clone());
        }
        let laid = Arc::new(block.lay(w, text));
        self.laid.borrow_mut().1.insert((i, which), laid.clone());
        Some(laid)
    }

    /// Forgets how it was laid out, but for what is the same in `w`.
    fn lay_for(&self, w: f32) {
        let mut laid = self.laid.borrow_mut();
        let key = Some((w, metrics()));
        if laid.0 == key {
            return;
        }
        match laid.0 {
            Some((_, m)) if m == metrics() => laid.1.retain(|_, l| l.is_same_in(w)),
            _ => laid.1.clear(),
        }
        laid.0 = key;
    }

    fn height(&self, item: &Item, w: f32, text: &WindowTextSystem) -> f32 {
        let of = |i: usize, which: Which| self.passages[i].block(which).zip(self.laid(i, which, w, text)).map_or(0., |(b, l)| b.over() + l.height() + ux(BELOW));
        match item {
            Item::Part(i, which, _) => of(*i, *which),
            Item::Sides(i) => of(*i, Which::Old).max(of(*i, Which::New)),
            Item::Gap(..) => metrics().hunk_h,
            Item::Source(..) => ux(BAND_H),
        }
    }

    /// The titles that passage `i` is under.
    fn section(&self, i: usize) -> String {
        let mut path: Vec<&str> = Vec::new();
        let mut depth = u8::MAX;
        for p in self.passages[..=i].iter().rev() {
            if let Some((n, title)) = p.title().filter(|t| t.0 < depth) {
                (depth, _) = (n, path.push(title));
            }
        }
        path.reverse();
        // The document's own title says nothing of where in it that is.
        path[usize::from(path.len() > 1)..].join(" › ")
    }

    /// The lines of passages `from` up to `to`.
    fn lines(&self, from: usize, to: usize) -> u32 {
        let (first, last) = (&self.passages[from], &self.passages[to - 1]);
        let of = |a: u32, b: u32| if a > 0 && b >= a { b + 1 - a } else { 0 };
        of(first.new.0, last.new.1).max(of(first.old.0, last.old.1))
    }

    /// Shows what was left out from passage `from` up to `to`: [`STEP`] lines of it, next to the
    /// change, or all.
    fn open_gap(&mut self, from: usize, to: usize, all: bool) {
        // After the last change, from there down.
        let down = to == self.passages.len() && from > 0;
        let near: Vec<usize> = if down { (from..to).collect() } else { (from..to).rev().collect() };
        for i in near {
            self.opened.insert(i);
            let shown = if down { self.lines(from, i + 1) } else { self.lines(i, to) };
            if !all && shown >= STEP {
                break;
            }
        }
    }

    /// Which version of which passage `item` shows on `side`.
    fn shown(&self, item: &Item, side: SelSide) -> Option<(usize, Which)> {
        match (item, side) {
            (Item::Part(i, which, _), _) => Some((*i, *which)),
            (Item::Sides(i), SelSide::Old) => Some((*i, Which::Old)),
            (Item::Sides(i), _) => Some((*i, Which::New)),
            _ => None,
        }
    }

    /// Where match `m` is in what version `which` of passage `i` says: none if that version doesn't have
    /// its line, and nowhere if what it is in isn't shown.
    fn found(&self, doc: &DiffDocument, (i, which): (usize, Which), m: &Match) -> Option<Vec<std::ops::Range<usize>>> {
        let (p, line) = (&self.passages[i], &doc.diff.lines[m.line as usize]);
        // A passage that is the same is the new side's text on both.
        let base = matches!(p.shown, Shown::Removed(_)) || which == Which::Old && p.is_change();
        let gone = which == Which::One && p.is_change() && line.kind == LineKind::Removed && !base;
        let no = if base || gone { line.old_no } else { line.new_no };
        let block = p.block(which).filter(|_| no > 0)?;
        Some(block.found(&Hit { no, gone, line: doc.display_text(m.line as usize), at: m.start as usize..m.end as usize }))
    }
}

impl Review {
    fn preview_path(&self, file: usize) -> Option<&str> {
        self.doc.as_ref()?.diff.files.get(file).map(|f| f.path()).filter(|p| reads(p))
    }

    /// Whether file `file` is asked to be shown as it reads.
    pub fn is_previewed(&self, file: usize) -> bool {
        self.preview_path(file).is_some_and(|p| self.previews.wanted.contains(p))
    }

    /// Shows file `file` as it reads, or by its lines again.
    pub fn toggle_preview(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(path) = self.preview_path(file).map(str::to_owned) else { return };
        if !self.previews.wanted.remove(&path) {
            self.previews.wanted.insert(path);
        } else if let Some(was) = self.previews.read.remove(&file) {
            self.clear_selection();
            self.previews.drop_pictures(HashMap::from([(file, was)]));
            self.show_previews(file);
        }
        self.went_to(file);
        cx.notify();
    }

    /// P: the same of the current file.
    pub fn toggle_current_preview(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.current_file() else { return };
        if self.preview_path(file).is_some() {
            return self.toggle_preview(file, cx);
        }
        self.say_done("Only Markdown has a preview".into(), cx);
    }

    /// Reads the files asked for as they will be laid out; none: nothing is asked for.
    pub(crate) fn preview_reader(&self, cx: &gpui::App) -> Option<Reader> {
        let w = |split: bool| if self.area_w > 0. { self.preview_w(split) } else { 0. };
        (!self.previews.wanted.is_empty()).then(|| Reader {
            wanted: self.previews.wanted.clone(),
            svg: cx.svg_renderer(),
            known: self.previews.read.values().flat_map(Preview::pictures).cloned().collect(),
            text: cx.text_system().clone(),
            metrics: metrics(),
            w: [w(false), w(true)],
            split: self.split,
        })
    }

    /// The document is another one: what was read with it is shown of it.
    pub(crate) fn take_previews(&mut self) {
        let was = self.previews.put_aside();
        (self.previews.serial, self.previews.w) = (self.doc_serial, 0.);
        self.previews.reading.clear();
        let coming = std::mem::take(&mut self.previews.coming);
        self.previews.read = coming.into_iter().filter(|(f, _)| self.is_previewed(*f)).collect();
        self.previews.drop_pictures(was);
        self.lay_out_previews();
    }

    /// What was shown `before` of files that are there still is as it was: what was left out and is
    /// shown. Says where a line's passage is by now, for what is selected.
    pub(crate) fn carry_previews(&mut self, before: Previewed, file: impl Fn(usize) -> Option<usize>) -> HashMap<(usize, bool, u32), (usize, u32)> {
        let mut moved = HashMap::new();
        for (was, old) in &before {
            let Some((f, new)) = file(*was).and_then(|f| Some((f, self.previews.read.get_mut(&f)?))) else { continue };
            let now = same(old, new);
            let of = |all: &HashSet<usize>| all.iter().filter_map(|i| now.get(i).copied()).collect();
            (new.opened, new.sources) = (of(&old.opened), of(&old.sources));
            for (&i, &j) in &now {
                let (a, b) = (&old.passages[i], &new.passages[j]);
                moved.extend([(true, a.old.0, b.old.0), (false, a.new.0, b.new.0)].into_iter().filter(|m| m.1 > 0 && m.2 > 0).map(|(base, a, b)| ((*was, base, a), (f, b))));
            }
        }
        self.previews.drop_pictures(before);
        moved
    }

    /// The diff is the same, but its files were read again: their pictures may be others.
    pub(crate) fn update_previews(&mut self, coming: Previewed) {
        let mut changed = false;
        for (f, new) in coming {
            if self.previews.read.get(&f).is_some_and(|old| !old.is_as(&new)) && let Some(old) = self.previews.read.insert(f, new) {
                self.carry_previews(HashMap::from([(f, old)]), Some);
                changed = true;
            }
        }
        if changed {
            self.relayout(|_| {});
        }
    }

    /// Its tab is closed: the window has its pictures no longer.
    pub(crate) fn release_previews(&mut self, cx: &mut gpui::App) {
        let shown = self.previews.put_aside();
        self.previews.drop_pictures(shown);
        if let Some(stash) = self.stash.take() {
            self.previews.drop_pictures(stash.previews);
        }
        self.previews.gone.drain(..).for_each(|p| cx.drop_image(p, None));
    }

    /// Reads the files asked for that weren't read with the document shown.
    pub(crate) fn follow_previews(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        for picture in std::mem::take(&mut self.previews.gone) {
            cx.drop_image(picture, Some(window));
        }
        let Some(reader) = self.preview_reader(cx) else { return };
        let Some(doc) = self.doc.as_ref().filter(|_| self.previews.serial == self.doc_serial) else { return };
        let is_missing = |f: &usize| self.is_previewed(*f) && !self.previews.read.contains_key(f) && !self.previews.reading.contains(f) && !doc.diff.files[*f].binary;
        let missing: Vec<usize> = (0..doc.diff.files.len()).filter(is_missing).collect();
        if missing.is_empty() {
            return;
        }
        let sides = match &self.file {
            Some(_) => Some(Sides { old: None, new: self.new_side.clone().flatten(), whole: true }),
            None => self.versions_shown().map(|v| Sides { old: v.old, new: v.new, whole: false }),
        };
        let Some(sides) = sides else { return };
        let diff = doc.diff.clone();
        for file in missing {
            self.previews.reading.insert(file);
            let (repo, serial) = (self.repo.clone(), self.doc_serial);
            let (reader, sides, diff) = (reader.clone(), sides.clone(), diff.clone());
            cx.spawn(async move |this, cx| {
                let read = cx.background_executor().spawn(async move { reader.read_file(&repo, &diff, file, &sides) }).await;
                crate::pause("preview").await;
                this.update(cx, |this, cx| {
                    if this.doc_serial != serial || !this.previews.reading.remove(&file) || !this.is_previewed(file) {
                        return;
                    }
                    match read {
                        Some(read) => {
                            this.previews.read.insert(file, read);
                            this.clear_selection();
                            this.show_previews(file);
                        }
                        None => {
                            if let Some(path) = this.preview_path(file).map(str::to_owned) {
                                this.previews.wanted.remove(&path);
                            }
                            this.say_done("Nothing to preview".into(), cx);
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Lays the diff out for what `file` is shown as now: its header stays where it is, or else what is
    /// read of it.
    fn show_previews(&mut self, file: usize) {
        let top = |r: &Review| r.doc.as_ref().map_or(0., |d| r.layout.top(d.file_rows[file] as usize)) - r.scroll_y();
        let was = top(self);
        self.relayout(|_| {});
        if was >= 0. {
            let y = self.scroll_y() + top(self) - was;
            self.set_scroll_y(y);
        }
    }

    /// Gives the document the rows of the files shown as they read.
    pub(crate) fn lay_out_previews(&mut self) {
        let whole = self.file.is_some();
        let Some(doc) = self.doc.as_mut().filter(|_| self.previews.serial == self.doc_serial) else { return };
        let readings = self.previews.read.iter_mut().map(|(&f, p)| (f, p.lay_rows(doc, f, whole))).collect();
        doc.set_readings(readings);
    }

    /// How wide the text of a file shown as it reads is.
    fn preview_w(&self, split: bool) -> f32 {
        self.code_w(split).min(ux(WIDEST))
    }

    /// Whether they were laid out for another width than the diff's.
    pub(crate) fn previews_outdated(&self) -> bool {
        !self.previews.read.is_empty() && (self.previews.w - self.area_w).abs() >= 0.5
    }

    /// The heights of the rows of files shown as they read.
    pub(crate) fn preview_heights(&mut self) -> HashMap<usize, Vec<f32>> {
        self.previews.w = self.area_w;
        let (Some(text), Some(doc)) = (&self.text_system, &self.doc) else { return HashMap::new() };
        let of = |(&f, p): (&usize, &Preview)| {
            let w = self.preview_w(doc.split_file(f));
            p.lay_for(w);
            (f, p.items.iter().map(|i| p.height(i, w, text)).collect())
        };
        self.previews.read.iter().map(of).collect()
    }

    // ---- what is where -----------------------------------------------------------------

    /// The preview that row `row` is of, and which row of it.
    fn preview_row(&self, row: usize) -> Option<(&Preview, &Item)> {
        let r = self.doc.as_ref()?.rows.get(row).filter(|r| r.kind == RowKind::Read)?;
        let p = self.previews.read.get(&(r.file as usize))?;
        Some((p, p.items.get(r.index as usize)?))
    }

    /// The offset in what row `row` says on `side` that is nearest to (`x`, `y`) in it.
    pub(crate) fn read_offset_at(&self, row: usize, side: SelSide, x: f32, y: f32) -> usize {
        let place = || {
            let ((p, item), text) = (self.preview_row(row)?, self.text_system.as_ref()?);
            let (i, which) = p.shown(item, side)?;
            let w = self.preview_w(matches!(item, Item::Sides(_)));
            Some(p.passages[i].block(which)?.offset_at((x, y), w, &*p.laid(i, which, w, text)?, text))
        };
        place().unwrap_or(0)
    }

    /// Where in row `row` match `m` is drawn: how far down, and how high it is there.
    pub(crate) fn read_match_at(&self, row: usize, m: Match) -> Option<(f32, f32)> {
        let ((p, item), doc) = (self.preview_row(row)?, self.doc.as_ref()?);
        let at = |side: SelSide| {
            let found = p.found(doc, p.shown(item, side)?, &m)?.into_iter().next()?;
            let b = self.read_boxes(row, side, &found).into_iter().next()?;
            Some((f32::from(b.origin.y), f32::from(b.size.height)))
        };
        at(SelSide::New).or_else(|| at(SelSide::Old))
    }

    /// Where `range` of what row `row` says on `side` is drawn, from the row's top and from where its
    /// text begins.
    pub(crate) fn read_boxes(&self, row: usize, side: SelSide, range: &std::ops::Range<usize>) -> Vec<gpui::Bounds<gpui::Pixels>> {
        let boxes = || {
            let ((p, item), text) = (self.preview_row(row)?, self.text_system.as_ref()?);
            let (i, which) = p.shown(item, side)?;
            let w = self.preview_w(matches!(item, Item::Sides(_)));
            Some(p.passages[i].block(which)?.boxes(range, w, &*p.laid(i, which, w, text)?, text))
        };
        boxes().unwrap_or_default()
    }

    /// Shows line `line` of the diff if it is one of those that differ only in the source, in a file
    /// shown as it reads.
    pub(crate) fn open_to_line(&mut self, line: u32) {
        let Some(row) = self.doc.as_ref().and_then(|d| d.line_row(line)) else { return };
        if let Some((_, &Item::Source(i, _))) = self.preview_row(row as usize) {
            let file = self.doc.as_ref().map_or(0, |d| d.rows[row as usize].file as usize);
            self.open_part(file, |p| p.sources.extend([i]));
        }
    }

    /// Opens what was left out from passage `gap.0` up to `gap.1`, as far as line `no` of a side.
    fn open_passage(&mut self, file: usize, gap: (usize, usize), base: bool, no: u32) {
        self.open_part(file, |p| {
            let at = (gap.0..gap.1).find(|&i| p.passages[i].has(base, no)).unwrap_or(gap.0);
            p.opened.extend(at.saturating_sub(AROUND).max(gap.0)..(at + AROUND + 1).min(gap.1));
        });
    }

    /// The row that line `no` of a side of `file` is in, if that is shown as it reads: there from now
    /// on, if it wasn't.
    pub(crate) fn passage_row(&mut self, file: usize, base: bool, no: u32) -> Option<usize> {
        self.previews.read.get(&file)?;
        let doc = self.doc.as_mut()?;
        if doc.is_folded(file) || !doc.is_card_open(file) {
            doc.set_folded(file, false);
            doc.set_card_open(file, true);
            self.rows_changed();
        }
        let find = |r: &Review| {
            let doc = r.doc.as_ref()?;
            let start = |row: &usize| doc.read_row(*row).map_or(0, |r| if base { r.old.0 } else { r.new.0 });
            crate::diff_pane::file_span(doc, file).filter(|r| start(r) > 0).take_while(|r| start(r) <= no).last()
        };
        let row = find(self)?;
        if let Some((_, &Item::Gap(from, to))) = self.preview_row(row) {
            self.open_passage(file, (from, to), base, no);
            return find(self);
        }
        Some(row)
    }

    // ---- links -------------------------------------------------------------------------

    /// Goes where a link in `file` leads that is to a title or a file: in the version on the side it is
    /// on (`base`: the old one). `keep`: in a tab that stays.
    fn follow_link(&mut self, file: usize, base: bool, to: &str, keep: bool, cx: &mut Context<Self>) {
        let anchor = to.split_once('#').map(|t| t.1.to_owned()).filter(|a| !a.is_empty());
        let Some(p) = self.previews.read.get(&file) else { return };
        if to.starts_with('#') {
            let which = if base { Which::Old } else { Which::New };
            let blocks: Vec<Block> = p.passages.iter().filter_map(|p| p.block(which).cloned()).collect();
            let line = anchor.and_then(|a| document::title_line(&blocks, &a));
            // One that is the same on both sides is where it is on the new one.
            let row = line.and_then(|no| self.passage_row(file, base, no).filter(|&r| self.is_at(r, base, no)).or_else(|| self.passage_row(file, false, no)));
            match row {
                Some(row) => self.go_to_passage(row, cx),
                None => self.say(format!("No title {to}").into(), cx),
            }
            return;
        }
        let Some(f) = self.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let path = if base { f.old_path.as_deref() } else { f.new_path.as_deref() }.unwrap_or(f.path());
        // `guide/` and `guide/features` are how sites call the files.
        let near = files_at(path, to).into_iter().flat_map(|p| [p.clone(), format!("{p}.md"), format!("{p}/README.md"), format!("{p}/index.md")]);
        let near: Vec<String> = near.collect();
        let Some(version) = self.version(base) else { return };
        let (repo, rev, to) = (self.repo.clone(), self.read_rev(&version), to.to_owned());
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move {
                let (path, bytes) = near.into_iter().find_map(|p| Some((p.clone(), repo.read_file(rev.as_deref(), &p).ok()??)))?;
                let line = anchor.filter(|_| reads(&path)).and_then(|a| document::title_line(&document::read(&String::from_utf8_lossy(&bytes)), &a));
                Some((path, line))
            });
            let found = found.await;
            this.update(cx, |this, cx| match found {
                Some((path, line)) => {
                    let preview = reads(&path);
                    cx.emit(ReviewEvent::OpenFile { file: crate::file_tab::FileRef { path, version }, line, keep, preview });
                }
                None => this.say(format!("No file {to}").into(), cx),
            })
            .ok();
        })
        .detach();
    }

    /// Whether row `row` is of line `no` of a side.
    fn is_at(&self, row: usize, base: bool, no: u32) -> bool {
        self.doc.as_ref().and_then(|d| d.read_row(row)).is_some_and(|r| (if base { r.old.0 } else { r.new.0 }) == no)
    }

    fn go_to_passage(&mut self, row: usize, cx: &mut Context<Self>) {
        let y = self.layout.top(row) - self.head_h();
        self.glide_to(y);
        cx.notify();
    }

    // ---- drawing ---------------------------------------------------------------------

    /// Row `ix`, of a file shown as it reads.
    pub(crate) fn render_read(&self, doc: &DiffDocument, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let file = doc.rows[ix].file as usize;
        let Some((p, item)) = self.preview_row(ix) else { return div().into_any_element() };
        match item {
            Item::Part(i, which, mark) => self.read_cell(ix, p, (*i, *which), *mark, SelSide::Unified, cx),
            Item::Sides(i) => {
                let marks = match p.passages[*i].shown {
                    Shown::Same(_) => [Mark::None; 2],
                    _ => [Mark::Removed, Mark::Added],
                };
                let half = |d: gpui::Div| d.flex_1().min_w_0().h_full();
                div()
                    .size_full()
                    .flex()
                    .child(half(div()).border_r_1().border_color(ca(HAIRLINE)).child(self.read_cell(ix, p, (*i, Which::Old), marks[0], SelSide::Old, cx)))
                    .child(half(div()).child(self.read_cell(ix, p, (*i, Which::New), marks[1], SelSide::New, cx)))
                    .into_any_element()
            }
            Item::Gap(from, to) => {
                let (from, to) = (*from, *to);
                let lines = p.lines(from, to);
                let section = p.passages.get(to).map(|_| p.section(to)).unwrap_or_default();
                let count = if lines == 1 { "1 line".to_owned() } else { format!("{} lines", dv_core::doc::fmt_thousands(lines.into())) };
                let open = cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    let all = ev.modifiers().alt;
                    this.open_part(file, |p| p.open_gap(from, to, all));
                    cx.notify();
                });
                div()
                    .debug_selector(move || format!("read-gap-{ix}"))
                    .size_full()
                    .flex()
                    .items_center()
                    .bg(c(HUNK_BG))
                    .border_t_1()
                    .border_b_1()
                    .border_color(c(HUNK_BORDER))
                    .text_size(tx(SECONDARY))
                    .text_color(c(HUNK_FG))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(expand_button(eid("read-gap", ix), open))
                    .child(div().pl(px(12.)).child(if section.is_empty() { count } else { format!("{count}  ·  {section}") }))
                    .into_any_element()
            }
            Item::Source(i, lines) => {
                let (i, open) = (*i, p.sources.contains(i));
                let says = if *lines == 1 { "1 line changed in the source only".to_owned() } else { format!("{lines} lines changed in the source only") };
                div()
                    .id(eid("read-source", ix))
                    .debug_selector(move || format!("read-source-{ix}"))
                    .size_full()
                    .flex()
                    .items_center()
                    .pl(px(self.numbers_w() + (metrics().sign_w - 14.) / 2.))
                    .gap(px(6.))
                    .text_size(tx(SECONDARY))
                    .text_color(c(OUTDATED_FG))
                    .bg(ca(OUTDATED_BG))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(NEW_HOVER)))
                    .child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(14.)))
                    .child(says)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_part(file, |p| {
                            if !p.sources.remove(&i) {
                                p.sources.insert(i);
                            }
                        });
                        cx.notify();
                    }))
                    .into_any_element()
            }
        }
    }

    /// Whether row `row` tells on `side` that the match gone to is in something that isn't shown.
    #[cfg(test)]
    pub(crate) fn hides_match(&self, row: usize, side: SelSide) -> bool {
        let shown = || {
            let (p, item) = self.preview_row(row)?;
            Some(self.lit(row, p, p.shown(item, side)?, side).1)
        };
        shown().unwrap_or(false)
    }

    fn open_part(&mut self, file: usize, change: impl FnOnce(&mut Preview)) {
        let Some(p) = self.previews.read.get_mut(&file) else { return };
        change(p);
        self.relayout(|_| {});
    }

    /// What is selected and found in what version `which` of passage `i` says, in row `row`; and whether
    /// the match gone to is in something of it that isn't shown (where a link leads).
    fn lit(&self, row: usize, p: &Preview, (i, which): (usize, Which), side: SelSide) -> (Vec<Lit>, bool) {
        let Some(doc) = &self.doc else { return Default::default() };
        let (found, current) = self.highlights();
        let lines = doc.lines_of(doc.rows[row].file as usize);
        let own = lines.filter(|&l| doc.line_row(l) == Some(row as u32)).flat_map(|l| found.for_line(l));
        let mut lit = Vec::new();
        let mut hidden = false;
        let mut there = None;
        for m in own {
            let Some(at) = p.found(doc, (i, which), m) else { continue };
            let is_current = current == Some(*m);
            hidden |= is_current && at.is_empty();
            let one = |at| match is_current {
                true => Lit { at, bg: ca(MATCH_CURRENT_BG), fg: Some(c(MATCH_CURRENT_FG)) },
                false => Lit { at, bg: ca(MATCH_BG), fg: None },
            };
            if is_current { there = Some(at.into_iter().map(one).collect::<Vec<_>>()) } else { lit.extend(at.into_iter().map(one)) }
        }
        if let Some((at, _)) = self.selected_in_row(row, side) {
            lit.push(Lit { at, bg: ca(SELECT_BG), fg: None });
        }
        // Over what is selected, as in the code.
        lit.extend(there.into_iter().flatten());
        (lit, hidden)
    }

    /// A version of a passage: its line numbers, as the lines have them, and its text.
    fn read_cell(&self, row: usize, p: &Preview, (i, which): (usize, Which), mark: Mark, side: SelSide, cx: &mut Context<Self>) -> AnyElement {
        let passage = &p.passages[i];
        let split = side != SelSide::Unified;
        let w = self.preview_w(split);
        let Some(text) = &self.text_system else { return div().into_any_element() };
        let Some((block, laid)) = passage.block(which).zip(p.laid(i, which, w, text)) else {
            return div().size_full().bg(ca(SPLIT_EMPTY_BG)).into_any_element();
        };
        let m = metrics();
        // Both versions in one.
        let woven = which == Which::One && matches!(passage.shown, Shown::Changed { .. });
        let colors = line_colors(match mark {
            Mark::Added => LineKind::Added,
            Mark::Removed | Mark::Cut => LineKind::Removed,
            Mark::None => LineKind::Context,
        });
        let (sign, sign_color) = if woven { ("±", c(OUTDATED_FG)) } else { (colors.sign, c(colors.sign_color)) };
        let gutter = if woven { Some(ca(OUTDATED_BG)) } else { colors.gutter_bg.map(ca) };
        let number_color = if woven { c(OUTDATED_FG) } else { c(colors.number) };
        // In line with its first row.
        let down = block.over() + (block.first_row().min(m.line_h * 2.5) - m.line_h) / 2.;
        let number = |n: u32| {
            div()
                .w(px(m.gutter_w))
                .h_full()
                .flex_none()
                .flex()
                .justify_end()
                .pt(px(down))
                .pr(px(8.))
                .in_code_font()
                .text_size(px(m.code))
                .line_height(px(m.line_h))
                .text_color(number_color)
                .when_some(gutter, |d, bg| d.bg(bg))
                .when(n > 0, |d| d.child(n.to_string()))
        };
        let removed = matches!(passage.shown, Shown::Removed(_));
        let (old, new) = match which {
            Which::Old => (passage.old.0, 0),
            Which::New => (0, passage.new.0),
            Which::One => (passage.old.0, passage.new.0),
        };
        let group = SharedString::from(format!("read-{row}-{}", side as u8));
        let whole = self.file.is_some();
        let plus = (!whole).then(|| {
            let numbers = if split { m.gutter_w } else { self.numbers_w() };
            div().absolute().left_0().top(px(down)).child(self.plus_button(row, side, numbers, group.clone(), cx))
        });
        use dv_core::comments::Side;
        let covered = match side {
            SelSide::Unified => self.comments.is_covered(row, Side::New) || self.comments.is_covered(row, Side::Old),
            SelSide::Old => self.comments.is_covered(row, Side::Old),
            SelSide::New => self.comments.is_covered(row, Side::New),
        };
        let (lit, hidden) = self.lit(row, p, (i, which), side);
        let file = self.doc.as_ref().map_or(0, |d| d.rows[row].file as usize);
        let base = which == Which::Old || removed;
        let review = cx.entity().downgrade();
        let follow = move |to: &str, keep: bool, cx: &mut gpui::App| drop(review.update(cx, |r, cx| r.follow_link(file, base, to, keep, cx)));
        let leads = Leads { follow: Some(Rc::new(follow)), ..Leads::none() };
        div()
            .group(group)
            .debug_selector(move || format!("passage-{row}-{}", side as u8))
            .relative()
            .size_full()
            .flex()
            .items_start()
            .overflow_hidden()
            // A table or code says itself which of its rows changed.
            .when(!(block.tells_rows() && matches!(passage.shown, Shown::Changed { .. })), |d| d.bg(mark.ground()))
            .when(side != SelSide::New && !whole, |d| d.child(number(old)))
            .when(side != SelSide::Old, |d| d.child(number(new)))
            .child(
                div().w(px(m.sign_w)).flex_none().flex().justify_center().pt(px(down)).in_code_font().text_size(px(m.code)).line_height(px(m.line_h)).text_color(sign_color).child(sign),
            )
            .child(div().font_family(UI_FONT).text_color(c(FG)).child(block.view(row * 2 + usize::from(side == SelSide::Old), w, &laid, &leads, &lit, text)))
            .children(plus)
            .when(covered, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(c(ACCENT))))
            .when(hidden, |d| d.child(div().absolute().inset_0().border_2().border_color(ca(MATCH_CURRENT_BG))))
            .into_any_element()
    }

    /// The switch in a file's header: a button that is lit while on.
    pub(crate) fn preview_switch(&self, id: &'static str, file: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.preview_path(file)?;
        let on = self.is_previewed(file);
        Some(
            icon_button(eid(id, file), app_icon("book-open-text"))
                .debug_selector(move || format!("{id}-{file}"))
                .when(on, |d| d.bg(ca(ACTIVE_SCOPE)).text_color(c(FG_ACTIVE)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .tip_keys(if on { "Show source" } else { "Preview" }, Some("P"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.toggle_preview(file, cx)
                }))
                .into_any_element(),
        )
    }
}

//! Markdown files as they read instead of as they are written: in the diff, with what changed in
//! them, and whole in a tab of their own. A file's rows are blocks then, not lines; each knows the
//! lines it is, so that comments, search and going through the changes find their way. Picture files
//! are shown in the same places ([`pictured`]).
//!
//! They are read, and measured, with the diff they are in, before it is shown.

mod columns;
mod pictured;

use crate::diff_pane::{eid, expand_button};
use crate::hold::{Anchor, On};
use crate::markdown::comparison;
use crate::markdown::document::{self, Passage, Shown};
use crate::markdown::pictures::{self, Document, Picture, files_at};
use crate::markdown::spots::{Hit, Lit};
use crate::markdown::{Block, Laid, Leads, Mark};
use crate::review::{Review, ReviewEvent, app_icon};
use crate::selection::SelSide;
use crate::theme::*;
use crate::ui::{SMALL_ICON, TipExt, icon_button};
use dv_core::git::Repo;
use dv_core::model::{Diff, FileDiff, FileStatus, LineKind};
use dv_core::{DiffDocument, Match, ReadRow, Reading, RowKind, Said};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderImage, SharedString, StatefulInteractiveElement, Styled,
    SvgRenderer, TextSystem, WindowTextSystem, div, px,
};
use gpui_component::{Icon, IconName};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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

/// The memory that pictures take which aren't in view.
const PICTURES_KEPT: usize = 96 << 20;
/// For how long what is read is also laid out before it is shown.
const MEASURED_FOR: Duration = Duration::from_millis(30);

#[cfg(test)]
thread_local! {
    /// None of it is, in a test of what is laid out after.
    pub static UNMEASURED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// There is no time for more pictures than have to be read, in a test of those that come after.
    pub static NO_TIME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The window isn't drawn, as one behind others.
    pub static NOT_DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const NOTHING: &str = "Nothing to preview";

/// What is behind a cell, but for its first `clear` pixels.
fn below(clear: f32) -> gpui::Div {
    div().absolute().left_0().right_0().bottom_0().top(px(clear))
}

/// The side of a row that has nothing.
fn nothing(clear: f32) -> gpui::Div {
    below(clear).bg(ca(SPLIT_EMPTY_BG))
}

/// Whether a file is a document that can be shown as it reads.
pub fn reads(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| ["md", "markdown", "mdx"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Whether a file that has lines can be shown as something else.
pub fn has_preview(path: &str) -> bool {
    reads(path) || pictures::is_svg(path)
}

/// The files of a document that are shown as they read, by their place in it.
pub type Previewed = HashMap<usize, Preview>;

/// The files that are to be shown as they read.
#[derive(Clone, Default)]
struct Wanted {
    /// All documents, as the settings say.
    all: bool,
    /// Those for which the reader chose otherwise, by path.
    chosen: HashMap<String, bool>,
}

impl Wanted {
    /// A picture without lines is always shown.
    fn has(&self, f: &FileDiff) -> bool {
        let path = f.path();
        if f.binary { pictures::is_picture(path) } else { has_preview(path) && self.chosen.get(path).copied().unwrap_or(self.usual(path)) }
    }

    fn usual(&self, path: &str) -> bool {
        self.all && reads(path)
    }

    fn choose(&mut self, path: String, on: bool) {
        if self.usual(&path) == on { self.chosen.remove(&path) } else { self.chosen.insert(path, on) };
    }

    fn set_all(&mut self, on: bool) {
        self.all = on;
        let chosen = std::mem::take(&mut self.chosen);
        self.chosen = chosen.into_iter().filter(|(path, on)| self.usual(path) != *on).collect();
    }
}

#[derive(Default)]
pub struct Previews {
    wanted: Wanted,
    /// Some may be wanted that weren't read with the document.
    behind: bool,
    /// The width they were laid out for, and the height of the view then.
    w: f32,
    h: f32,
    /// Those not in view are laid out away from the window: until told to stop.
    laying: Option<Arc<AtomicBool>>,
    /// The pictures that are drawn, those in view last at the end, and how many are being drawn.
    drawn: Vec<Picture>,
    drawing: usize,
    pictured: pictured::Ways,
    /// Pictures that aren't shown any more: the window still has them.
    gone: Vec<Arc<RenderImage>>,
    /// Changes whenever the window is drawn.
    draws: usize,
}

impl Previews {
    /// How many pictures the window is still to let go of.
    #[cfg(test)]
    pub fn gone(&self) -> usize {
        self.gone.len()
    }

    /// `by_default`: a file that can be is shown as it reads unless the reader chooses otherwise.
    pub fn new(by_default: bool) -> Previews {
        Previews { wanted: Wanted { all: by_default, ..Wanted::default() }, ..Previews::default() }
    }

    /// Shows the file at `path` as it reads, or by its lines.
    pub fn choose(&mut self, path: String, on: bool) {
        self.wanted.choose(path, on);
        self.behind = true;
    }
}

/// The files of a diff that are shown as they read.
#[derive(Default)]
pub struct OfDiff {
    pub read: Previewed,
    /// Those in which there is nothing that reads.
    empty: HashSet<usize>,
    /// Those being read after the document was.
    reading: HashSet<usize>,
}

impl OfDiff {
    pub fn of(read: Previewed) -> OfDiff {
        OfDiff { read, ..OfDiff::default() }
    }

    /// What is on its way isn't waited for any more.
    pub fn stop_reading(&mut self) {
        self.reading.clear();
    }

    /// Tells one reading of file `file` from another.
    #[cfg(test)]
    pub fn reading_of(&self, file: usize) -> Option<usize> {
        Some(Arc::as_ptr(&self.read.get(&file)?.passages) as usize)
    }

    /// How many rows have a height that is a guess.
    #[cfg(test)]
    pub fn guesses(&self) -> usize {
        self.read.values().map(|p| p.guessed.len()).sum()
    }

    /// Whether row `ix` of file `file` is as high as what it shows, laid out.
    #[cfg(test)]
    pub fn is_as_high_as_shown(&self, file: usize, ix: usize) -> bool {
        self.read.get(&file).is_none_or(|p| p.is_as_high(ix))
    }

    /// How much of the top of row `ix` of file `file` isn't coloured.
    #[cfg(test)]
    pub fn clear(&self, file: usize, ix: usize) -> f32 {
        self.read[&file].clear(ix)
    }

    /// The pictures drawn: those that are files of the diff, or those in documents.
    #[cfg(test)]
    pub fn pictures_shown(&self, files: bool) -> std::collections::BTreeSet<gpui::ImageId> {
        self.read.values().filter(|p| p.pictured == files).flat_map(Preview::pictures).filter_map(|p| Some(p.data()?.id)).collect()
    }

    /// How high row `ix` of file `file` is, which is shown as it reads.
    pub fn height(&self, file: usize, ix: usize) -> f32 {
        self.read.get(&file).and_then(|p| p.heights.get(ix)).copied().unwrap_or(0.)
    }

    /// Whether everything shown has the height it takes, none of it guessed.
    pub fn are_laid(&self) -> bool {
        self.read.values().all(|p| p.guessed.is_empty())
    }
}

/// A file read as a document, or what changed in it. One that is a picture is one passage.
pub struct Preview {
    /// Of both versions of the file, what is read.
    texts: Texts,
    pictured: bool,
    passages: Arc<Vec<Passage>>,
    items: Vec<Item>,
    /// What the items were made for; none: they are to be made anew.
    made_for: Option<MadeFor>,
    /// How high they are, and which of those are guesses.
    heights: Vec<f32>,
    runs: Vec<columns::Run>,
    notes: Vec<columns::Notes>,
    guessed: HashSet<usize>,
    /// For what width and sizes they are, once none is a guess.
    measured: Option<(f32, Metrics)>,
    /// What is shown of what was left out, and the lines that differ only in the source, by the
    /// passage they are under.
    opened: HashSet<usize>,
    sources: HashSet<usize>,
    laid: RefCell<LaidOut>,
    said: RefCell<Each<Said>>,
}

/// The old version of a file and the new one, by what their text hashes to, or a picture's blob.
type Texts = [Option<u64>; 2];

/// Where passages are in the document that came after the one they were in.
pub struct Moved {
    /// The files that stayed as they were, and which they are there.
    kept: HashMap<usize, usize>,
    /// By file, side and passage index, independent of wrapping and line numbers.
    moved: HashMap<(usize, bool, u32), (usize, u32)>,
}

impl Moved {
    pub fn get(&self, file: usize, base: bool, block: u32) -> Option<(usize, u32)> {
        self.kept.get(&file).map(|&f| (f, block)).or_else(|| self.moved.get(&(file, base, block)).copied())
    }
}

/// Whether it is in a tab of its own, and side by side, and the lines shown around its hunks.
type MadeFor = (bool, bool, Vec<std::ops::Range<u32>>);

/// Blocks laid out, and for what width and sizes.
type LaidOut = (Option<(f32, Metrics)>, Each<Arc<Laid>>);

/// A file, how wide it is to be, and what of its passages isn't laid out.
type Unlaid = (usize, f32, Arc<Vec<Passage>>, Vec<(usize, Which)>);

/// What there is of each version of the passages.
struct Each<T>(Vec<[Option<T>; 3]>);

impl<T: Clone> Each<T> {
    fn of(passages: usize) -> Each<T> {
        Each(vec![const { [const { None }; 3] }; passages])
    }

    fn get(&self, i: usize, which: Which) -> Option<&T> {
        self.0[i][which as usize].as_ref()
    }

    fn put(&mut self, i: usize, which: Which, it: T) {
        self.0[i][which as usize] = Some(it);
    }

    fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        self.0.iter_mut().flatten().for_each(|it| *it = it.take().filter(&keep));
    }
}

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
    /// The passages shown side by side. A single passage uses its own index on
    /// both sides, even if one of its blocks is absent.
    Sides { old: usize, new: usize },
    /// Passages left out, from one up to another.
    Gap(usize, usize),
    /// So many lines that changed, though nothing that is read did: after a passage.
    Source(usize, usize),
    /// Both versions of a picture, or the one there is.
    Pictured,
}

impl Item {
    /// Each block to measure and draw, with the passage it belongs to.
    fn parts(&self) -> impl Iterator<Item = (usize, Which)> {
        match *self {
            Item::Part(i, which, _) => [Some((i, which)), None],
            Item::Sides { old, new } => [Some((old, Which::Old)), Some((new, Which::New))],
            Item::Pictured => [Some((0, Which::Old)), Some((0, Which::New))],
            Item::Gap(..) | Item::Source(..) => [None, None],
        }
        .into_iter()
        .flatten()
    }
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
    wanted: Wanted,
    svg: SvgRenderer,
    /// The pictures that are shown, and the documents without any, which are the same as long as their
    /// text is.
    known: Vec<Picture>,
    documents: HashMap<Texts, Arc<Vec<Passage>>>,
    /// What they will be laid out by: for one column, and for each of two.
    text: Arc<TextSystem>,
    metrics: Metrics,
    w: [f32; 2],
    split: bool,
}

impl Reader {
    /// Reads those files of `diff` that are wanted.
    pub fn read(&self, repo: &Repo, diff: &Diff, sides: &Sides) -> Previewed {
        let files = diff.files.iter().enumerate().filter(|(_, f)| self.wanted.has(f));
        // The diff doesn't wait for more pictures than are read soon.
        self.read_files(repo, diff, &files.map(|(i, _)| i).collect::<Vec<_>>(), sides, Some(pictured::READ_FOR))
    }

    /// Those of `files` that can be read, and of the pictures as many as `pictures_for` is enough for.
    fn read_files(&self, repo: &Repo, diff: &Diff, files: &[usize], sides: &Sides, pictures_for: Option<Duration>) -> Previewed {
        let (pictures, documents): (Vec<usize>, Vec<usize>) = files.iter().partition(|&&i| pictures::is_picture(diff.files[i].path()));
        let mut read = if documents.is_empty() { Previewed::new() } else { self.read_documents(repo, diff, &documents, sides) };
        read.extend(self.read_pictures(repo, diff, &pictures, sides, pictures_for));
        read
    }

    fn read_documents(&self, repo: &Repo, diff: &Diff, files: &[usize], sides: &Sides) -> Previewed {
        // Each side's together: starting git takes longer than reading a file.
        let in_git = |base: bool| {
            let read = files.iter().map(|&i| &diff.files[i]).filter(|f| !sides.whole && f.since_viewed.is_none());
            read.filter_map(|f| path_on(f, base)).map(str::to_owned).collect::<Vec<_>>()
        };
        let revs = [sides.old.as_deref(), sides.new.as_deref()];
        let read = pictures::each(&[0, 1], 2, |&side| {
            let wanted = side == 1 || revs[side].is_some();
            Some(if wanted { texts(repo, u64::MAX, revs[side], &in_git(side == 0)) } else { HashMap::new() })
        });
        let texts: Vec<HashMap<String, Vec<u8>>> = read.into_iter().map(Option::unwrap_or_default).collect();
        let text = |f: &FileDiff, side: usize| Some(String::from_utf8_lossy(texts[side].get(path_on(f, side == 0)?)?).into_owned());
        let at_once = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
        let versions = files.iter().filter_map(|&i| {
            let f = &diff.files[i];
            let versions = match &f.since_viewed {
                _ if sides.whole => [None, Some(diff.lines.iter().filter(|l| l.kind != LineKind::NoNewline).flat_map(|l| [diff.line_text(l), "\n"]).collect())],
                Some(s) => [Some(s.was.to_string()), Some(s.now.to_string())],
                None => {
                    let versions = [text(f, 0), text(f, 1)];
                    // Without one that should be there, all of the other would look changed.
                    let is_there = |side: usize| (side == 1 || revs[side].is_some()) && path_on(f, side == 0).is_some();
                    if [0, 1].into_iter().any(|side| is_there(side) && versions[side].is_none()) {
                        return None;
                    }
                    versions
                }
            };
            let hash = |text: &Option<String>| text.as_ref().map(|t| {
                let mut hasher = DefaultHasher::new();
                t.hash(&mut hasher);
                hasher.finish()
            });
            Some((i, [hash(&versions[0]), hash(&versions[1])], versions))
        });
        let (known, new): (Vec<_>, Vec<_>) = versions.partition(|(_, texts, _)| self.documents.contains_key(texts));
        let known = known.into_iter().filter_map(|(i, texts, _)| Some((i, Preview::of(texts, self.documents.get(&texts)?.clone()))));
        let texts: HashMap<usize, Texts> = new.iter().map(|(i, texts, _)| (*i, *texts)).collect();
        let versions: Vec<(usize, usize, String)> = new.into_iter().flat_map(|(i, _, [old, new])| [(i, 0, old), (i, 1, new)]).filter_map(|(i, side, text)| Some((i, side, text?))).collect();
        let documents = pictures::each(&versions, at_once, |(i, side, text)| {
            let f = &diff.files[*i];
            Some(Document { blocks: document::read(text), side: *side, path: path_on(f, *side == 0).unwrap_or(f.path()) })
        });
        let read = versions.iter().zip(documents).filter_map(|((i, ..), d)| Some((*i, d?)));
        let (of, mut documents): (Vec<usize>, Vec<Document>) = read.unzip();
        pictures::load(&mut documents, &self.known, &self.svg, |side, paths| repo.read_files_up_to(pictures::MOST_BYTES as u64, revs[side], paths).unwrap_or_default());
        let mut versions: BTreeMap<usize, [Option<Vec<Block>>; 2]> = BTreeMap::new();
        for (i, d) in of.into_iter().zip(documents) {
            versions.entry(i).or_default()[d.side] = Some(d.blocks);
        }
        let versions: Vec<_> = versions.into_iter().map(|(i, v)| (i, Mutex::new(v))).collect();
        let until = Instant::now() + MEASURED_FOR;
        #[cfg(test)]
        let until = if UNMEASURED.get() { until - MEASURED_FOR } else { until };
        let read = pictures::each(&versions, at_once, |(i, versions)| {
            let passages = match std::mem::take(&mut *versions.lock().ok()?) {
                [_, Some(now)] if sides.whole => document::alone(now, |new| Shown::Same { old: None, new }, false),
                [Some(was), Some(now)] => comparison::compare(&was, &now, &dv_core::doc::kept_lines(diff, *i)),
                [None, Some(now)] => document::alone(now, Shown::Added, false),
                [Some(was), None] => document::alone(was, Shown::Removed, true),
                [None, None] => return None,
            };
            let preview = (!passages.is_empty()).then(|| Preview::of(texts[i], Arc::new(passages)))?;
            let f = &diff.files[*i];
            let split = self.split && f.additions > 0 && f.deletions > 0;
            // Put together here already, for the window not to.
            let mut shown = preview.around(|i| sides.whole || preview.passages[i].is_change());
            preview.show_lines(&mut shown, diff, *i, f.line_range());
            let shown: Vec<usize> = shown.into_iter().enumerate().filter_map(|(i, there)| there.then_some(i)).collect();
            for &i in &shown {
                preview.versions(i, split).iter().for_each(|&which| drop(preview.said(i, which)));
            }
            self.measure(&preview, &shown, split, until);
            Some(preview)
        });
        versions.iter().zip(read).filter_map(|((i, _), p)| Some((*i, p?))).chain(known).collect()
    }

    /// Lays out the passages `shown` of it, `until` then: for the rest, a guess will do at first.
    fn measure(&self, p: &Preview, shown: &[usize], split: bool, until: Instant) {
        // Sizes are each thread's own.
        set_metrics(self.metrics);
        let (w, text) = (self.w[usize::from(split)], WindowTextSystem::new(self.text.clone()));
        if w <= 0. {
            return;
        }
        p.laid.borrow_mut().0 = Some((w, self.metrics));
        for &i in shown {
            if Instant::now() > until {
                return;
            }
            for &which in p.versions(i, split) {
                p.laid(i, which, w, &text);
            }
        }
    }
}

fn holds(pictures: &[Picture], it: &Picture) -> bool {
    pictures.iter().any(|p| p.is(it))
}

/// The path `f` has on a side, if it is there.
fn path_on(f: &FileDiff, base: bool) -> Option<&str> {
    let (path, none) = if base { (&f.old_path, FileStatus::Added) } else { (&f.new_path, FileStatus::Deleted) };
    path.as_deref().filter(|_| f.status != none)
}

/// What the files at `paths` hold in `rev`: those that can be read, and have no more than `most` bytes.
fn texts(repo: &Repo, most: u64, rev: Option<&str>, paths: &[String]) -> HashMap<String, Vec<u8>> {
    // No more at once than a command's arguments can name.
    let read = paths.chunks(1000).map(|paths| {
        let one = |path: &String| Some((path.clone(), repo.read_file_up_to(most, rev, path).ok()??));
        repo.read_files_up_to(most, rev, paths).unwrap_or_else(|_| paths.iter().filter_map(one).collect())
    });
    read.flatten().collect()
}

impl Passage {
    fn block(&self, which: Which) -> Option<&Block> {
        match (&self.shown, which) {
            (Shown::Same { old: Some(old), .. }, Which::Old) => Some(old),
            (Shown::Same { new, .. }, _) => Some(new),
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
    fn of(texts: Texts, passages: Arc<Vec<Passage>>) -> Preview {
        let n = passages.len();
        Preview {
            texts,
            pictured: false,
            passages,
            items: Vec::new(),
            made_for: None,
            heights: Vec::new(),
            runs: Vec::new(),
            notes: Vec::new(),
            guessed: HashSet::new(),
            measured: None,
            opened: HashSet::new(),
            sources: HashSet::new(),
            laid: RefCell::new((None, Each::of(n))),
            said: RefCell::new(Each::of(n)),
        }
    }

    /// Opens these parts of it, and no others.
    fn open_as(&mut self, (opened, sources): (HashSet<usize>, HashSet<usize>)) {
        if (&self.opened, &self.sources) != (&opened, &sources) {
            (self.opened, self.sources, self.made_for) = (opened, sources, None);
        }
    }

    /// What is laid out of `old` is of the passages that are the same here (`now`: which those are).
    fn take_laid(&mut self, old: &Preview, now: &HashMap<usize, usize>) {
        let (of, was) = &*old.laid.borrow();
        let laid = self.laid.get_mut();
        if laid.0.is_none() || laid.0 == *of {
            laid.0 = *of;
            // In a list whose numbers take more room by now, its texts have less.
            let indents = |p: &Passage| p.blocks().map(Block::indent).collect::<Vec<_>>();
            for (&i, &j) in now.iter().filter(|&(&i, &j)| indents(&old.passages[i]) == indents(&self.passages[j])) {
                laid.1.0[j] = was.0[i].clone();
            }
        }
    }

    /// Whether it has pictures of the repository, there or not: they change without its text.
    fn has_near(&self) -> bool {
        self.passages.iter().flat_map(Passage::blocks).any(Block::is_near)
    }

    fn pictures(&self) -> impl Iterator<Item = &Picture> {
        self.passages.iter().flat_map(Passage::blocks).filter_map(Block::picture)
    }

    /// Whether `other` shows the same at the same lines.
    fn is_as(&self, other: &Preview) -> bool {
        let all = |p: &Passage| (p.old, p.new, p.is_change(), p.blocks().map(Block::key).collect::<Vec<_>>());
        Arc::ptr_eq(&self.passages, &other.passages) || self.passages.len() == other.passages.len() && self.passages.iter().zip(other.passages.iter()).all(|(a, b)| all(a) == all(b))
    }

    /// Which passages are those that are `changed`, or near one.
    fn around(&self, changed: impl Fn(usize) -> bool) -> Vec<bool> {
        let n = self.passages.len();
        let mut around = vec![false; n];
        for i in (0..n).filter(|&i| changed(i)) {
            around[i.saturating_sub(AROUND)..(i + AROUND + 1).min(n)].fill(true);
        }
        around
    }

    /// Whatever `lines` of the diff show of `file` is `shown`: no comment on them, and nothing found, is
    /// left out.
    fn show_lines(&self, shown: &mut [bool], diff: &Diff, file: usize, lines: impl Iterator<Item = u32>) {
        let mut in_diff = [Vec::new(), Vec::new()];
        for (l, line) in lines.map(|l| (l, &diff.lines[l as usize])).filter(|(_, l)| !diff.line_text(l).trim().is_empty()) {
            in_diff[0].push(diff.was_no(file, l));
            in_diff[1].push(line.new_no);
        }
        in_diff.iter_mut().for_each(|of| of.sort_unstable());
        for (shown, p) in shown.iter_mut().zip(self.passages.iter()) {
            let any = |(from, to): (u32, u32), of: &[u32]| from > 0 && of.get(of.partition_point(|&no| no < from)).is_some_and(|&no| no <= to);
            *shown = *shown || any(p.old, &in_diff[0]) || any(p.new, &in_diff[1]);
        }
    }

    /// Puts the rows of passage `start` side by side: one in both versions is a row, and of those
    /// removed and added next to it in its group the first ones are, the second ones and so on
    /// (`columns` says where in it each is). Says which passage was the last. A band of source lines
    /// ends the run too.
    fn split_run(&self, start: usize, source: &BTreeMap<usize, Vec<u32>>, mut put: impl FnMut(Item, ReadRow)) -> usize {
        let single = |i: usize| matches!(self.passages[i].shown, Shown::Removed(_) | Shown::Added(_));
        let mut last = start;
        if single(start) {
            while last + 1 < self.passages.len()
                && !source.contains_key(&last)
                && single(last + 1)
                && self.passages[last + 1].group == self.passages[start].group
            {
                last += 1;
            }
        }
        let mut left = (start..=last).filter(|&i| !matches!(self.passages[i].shown, Shown::Added(_)));
        let mut right = (start..=last).filter(|&i| !matches!(self.passages[i].shown, Shown::Removed(_)));
        loop {
            let (old, new) = match (left.next(), right.next()) {
                (Some(i), Some(j)) => (i, j),
                (Some(i), None) | (None, Some(i)) => (i, i),
                (None, None) => break,
            };
            let (a, b) = (&self.passages[old], &self.passages[new]);
            let says = [self.said(old, Which::Old), self.said(new, Which::New)];
            let removed = a.is_change() && says[0].is_some();
            let added = b.is_change() && says[1].is_some();
            put(Item::Sides { old, new }, ReadRow { old: a.old, new: b.new, blocks: [old as u32, new as u32], removed, added, says, ..ReadRow::default() });
        }
        last
    }

    /// Its rows, unless they are as they were. `whole`: a file in its own tab, all of it.
    fn lay_rows(&mut self, doc: &DiffDocument, file: usize, whole: bool) -> Option<Reading> {
        let made_for = Some(if self.pictured { (whole, false, Vec::new()) } else { (whole, doc.split_file(file), doc.revealed(file)) });
        if self.made_for == made_for && doc.is_read(file) {
            return None;
        }
        self.made_for = made_for;
        if self.pictured {
            self.items = vec![Item::Pictured];
            return Some(Reading { rows: vec![self.picture_row()], instead: true });
        }
        let source = self.only_in_source(doc, file);
        let n = self.passages.len();
        let mut shown = self.around(|i| self.passages[i].is_change() || source.contains_key(&i));
        shown.iter_mut().enumerate().for_each(|(i, shown)| *shown |= whole || self.opened.contains(&i));
        self.show_lines(&mut shown, &doc.diff, file, doc.lines_of(file));
        let split = doc.split_file(file);
        let (mut items, mut rows) = (Vec::new(), Vec::new());
        let since = doc.diff.files[file].since_viewed.as_deref();
        // Its passages have the lines of what was viewed.
        let mut put = |item: Item, row: ReadRow| {
            items.push(item);
            rows.push(ReadRow { was: row.old.0, old: since.map_or(row.old, |s| s.old_lines(row.old)), ..row });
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
            if split {
                i = self.split_run(i, &source, &mut put);
            } else {
                let p = &self.passages[i];
                let (old, new, none) = (p.old, p.new, (0, 0));
                let mut part = |which: Which, mark: Mark, old, new, removed, added| {
                    put(
                        Item::Part(i, which, mark),
                        ReadRow { old, new, blocks: [i as u32; 2], removed, added, says: [self.said(i, which), None], ..ReadRow::default() },
                    );
                };
                match &p.shown {
                    Shown::Same { .. } => part(Which::One, Mark::None, old, new, false, false),
                    Shown::Added(_) => part(Which::One, Mark::Added, none, new, false, true),
                    Shown::Removed(_) => part(Which::One, Mark::Removed, old, none, true, false),
                    Shown::Changed { one: Some(_), .. } => part(Which::One, Mark::None, old, new, true, true),
                    Shown::Changed { .. } => {
                        part(Which::Old, Mark::Removed, old, none, true, false);
                        part(Which::New, Mark::Added, none, new, false, true);
                    }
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
        (self.items, self.measured) = (items, None);
        Some(Reading { rows, instead: false })
    }

    /// The changed lines that no changed passage is of, by the passage they are in or after: those of
    /// passages in a row are told of once, after the last.
    fn only_in_source(&self, doc: &DiffDocument, file: usize) -> BTreeMap<usize, Vec<u32>> {
        let mut told = [Vec::new(), Vec::new()];
        for p in self.passages.iter().filter(|p| p.is_change() || p.renumbered) {
            told[0].push(p.old);
            told[1].push(p.new);
        }
        // Parts of a list can be within one another's lines.
        for of in &mut told {
            of.sort_unstable();
            let mut end = 0;
            of.iter_mut().for_each(|p| (p.1, end) = (p.1.max(end), p.1.max(end)));
        }
        let is_told = |side: usize, no: u32| told[side][..told[side].partition_point(|p| p.0 <= no)].last().is_some_and(|p| no <= p.1);
        // From each passage on, the first line that any begins with.
        let begins = [|p: &Passage| p.old.0, |p: &Passage| p.new.0].map(|start| {
            let mut least = u32::MAX;
            let mut of: Vec<u32> = self.passages.iter().rev().map(|p| { least = least.min(if start(p) > 0 { start(p) } else { u32::MAX }); least }).collect();
            of.reverse();
            of
        });
        let mut out: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        let mut last = None;
        for l in doc.lines_of(file) {
            let line = &doc.diff.lines[l as usize];
            let (side, no) = match line.kind {
                LineKind::Removed => (0, doc.diff.was_no(file, l)),
                LineKind::Added => (1, line.new_no),
                // That there is no new line at the end is said under the last line.
                LineKind::NoNewline if last.is_some_and(|(_, at)| at + 1 == l) => {
                    out.entry(last.map_or(0, |l| l.0)).or_default().push(l);
                    continue;
                }
                _ => continue,
            };
            if is_told(side, no) || doc.diff.line_text(line).trim().is_empty() {
                continue;
            }
            let at = begins[side].partition_point(|&first| first <= no).saturating_sub(1);
            out.entry(at).or_default().push(l);
            last = Some((at, l));
        }
        let mut merged: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (at, lines) in out {
            // What changed itself is told of between them.
            let before = at.checked_sub(1).filter(|_| !self.passages[at].is_change()).and_then(|b| merged.remove(&b));
            let mut all = before.unwrap_or_default();
            all.extend(lines);
            merged.insert(at, all);
        }
        merged.values_mut().for_each(|lines| lines.sort_unstable());
        merged
    }

    /// The versions of passage `i` that are shown.
    fn versions(&self, i: usize, split: bool) -> &'static [Which] {
        if split || self.passages[i].block(Which::One).is_none() { &[Which::Old, Which::New] } else { &[Which::One] }
    }

    /// What passage `i` says.
    fn said(&self, i: usize, which: Which) -> Option<Said> {
        let block = self.passages[i].block(which)?;
        let mut said = self.said.borrow_mut();
        if said.get(i, which).is_none() {
            said.put(i, which, block.said_in(which == Which::One && self.passages[i].is_change()));
        }
        said.get(i, which).cloned()
    }

    /// Passage `i` laid out, `w` wide.
    fn laid(&self, i: usize, which: Which, w: f32, text: &WindowTextSystem) -> Option<Arc<Laid>> {
        let block = self.passages[i].block(which)?;
        if let Some(laid) = self.laid.borrow().1.get(i, which) {
            return Some(laid.clone());
        }
        if which != Which::One
            && let Some([a, b]) = self.passages[i].lay_pair(w, text)
        {
            let mut laid = self.laid.borrow_mut();
            laid.1.put(i, Which::Old, Arc::new(a));
            laid.1.put(i, Which::New, Arc::new(b));
            return laid.1.get(i, which).cloned();
        }
        let laid = Arc::new(block.lay(w, text));
        self.laid.borrow_mut().1.put(i, which, laid.clone());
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
            Some((_, m)) if m == metrics() => laid.1.retain(|l| l.is_same_in(w)),
            _ => laid.1.retain(|_| false),
        }
        laid.0 = key;
    }

    /// Heights on each side, before sharing vertical space.
    fn sizes(&self, item: &Item, w: f32) -> ([f32; 2], bool) {
        match item {
            Item::Part(..) | Item::Sides { .. } => {}
            Item::Pictured => return ([self.heights.first().copied().unwrap_or(0.), 0.], false),
            Item::Gap(..) => return ([metrics().hunk_h, 0.], false),
            Item::Source(..) => return ([ux(BAND_H), 0.], false),
        }
        let laid = &self.laid.borrow().1;
        let mut h = [0.; 2];
        let mut guess = false;
        for (k, (i, which)) in item.parts().enumerate() {
            let Some(block) = self.passages[i].block(which) else { continue };
            let known = laid.get(i, which).map(|l| l.height());
            h[k] = block.over() + known.unwrap_or_else(|| block.about(w)) + ux(BELOW);
            guess |= known.is_none();
        }
        (h, guess)
    }

    #[cfg(test)]
    fn is_as_high(&self, ix: usize) -> bool {
        let (h, guess) = self.sizes(&self.items[ix], self.laid.borrow().0.map_or(0., |l| l.0));
        if let Some(run) = self.run(ix) {
            return !guess && [SelSide::Old, SelSide::New].into_iter().zip(h).all(|(side, high)| (run.rect(ix, side).map_or(0., |r| r.1) - high).abs() < 0.5);
        }
        !guess && (h[0].max(h[1]) - self.heights[ix]).abs() < 0.5
    }

    fn lay_row(&self, ix: usize, w: f32, text: &WindowTextSystem) -> bool {
        let Some(item) = self.items.get(ix).filter(|_| self.guessed.contains(&ix)) else { return false };
        let was = self.sizes(item, w).0;
        item.parts().for_each(|(i, which)| drop(self.laid(i, which, w, text)));
        self.sizes(item, w).0 != was
    }

    /// How much of the top of row `ix` isn't coloured: the space over a change, where both sides are
    /// level. Removed or added blocks one under another are one change, and so are those without a
    /// blank line between them.
    fn clear(&self, ix: usize) -> f32 {
        let first = match self.items[ix] {
            // The new version, under the old one.
            Item::Part(i, Which::New, _) if matches!(self.passages[i].shown, Shown::Changed { .. }) => return 0.,
            Item::Part(i, ..) => i,
            Item::Sides { old, new } => old.min(new),
            Item::Gap(..) | Item::Source(..) | Item::Pictured => return 0.,
        };
        let goes_on = |a: &Passage, b: &Passage| {
            let single = |p: &Passage| matches!(p.shown, Shown::Removed(_) | Shown::Added(_));
            let close = |a: (u32, u32), b: (u32, u32)| a.0 == 0 || b.0 == 0 || b.0 == a.1 + 1;
            a.group == b.group && (single(a) && single(b) || close(a.old, b.old) && close(a.new, b.new))
        };
        if first > 0 && goes_on(&self.passages[first - 1], &self.passages[first]) {
            return 0.;
        }
        self.items[ix].parts().filter_map(|(i, which)| self.passages[i].block(which)).map(Block::over).fold(0., f32::max)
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
            (Item::Sides { old, .. }, SelSide::Old) => Some((*old, Which::Old)),
            (Item::Sides { new, .. }, _) => Some((*new, Which::New)),
            _ => None,
        }
    }

    /// Where match `m` is in what version `which` of passage `i` says: none if that version doesn't have
    /// its line, and nowhere if what it is in isn't shown.
    fn found(&self, doc: &DiffDocument, (i, which): (usize, Which), m: &Match) -> Option<Vec<std::ops::Range<usize>>> {
        let (p, line) = (&self.passages[i], &doc.diff.lines[m.line as usize]);
        let base = matches!(p.shown, Shown::Removed(_)) || which == Which::Old;
        let gone = which == Which::One && p.is_change() && line.kind == LineKind::Removed && !base;
        let no = if base || gone { doc.diff.was_no(doc.file_of_line(m.line), m.line) } else { line.new_no };
        let block = p.block(which).filter(|_| no > 0)?;
        Some(block.found(&Hit { no, gone, line: doc.display_text(m.line as usize), at: m.start as usize..m.end as usize }))
    }
}

impl Review {
    /// The path of a file that is shown by its lines or as something else, as the reader chooses.
    fn preview_path(&self, file: usize) -> Option<&str> {
        self.shown.doc.as_ref()?.diff.files.get(file).filter(|f| !f.binary).map(|f| f.path()).filter(|p| has_preview(p))
    }

    /// Whether file `file` is to be shown as it reads, and can be.
    pub fn is_previewed(&self, file: usize) -> bool {
        self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)).is_some_and(|f| self.previews.wanted.has(f)) && !self.shown.previews.empty.contains(&file)
    }

    /// Shows file `file` as it reads, or by its lines again.
    pub fn toggle_preview(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(path) = self.preview_path(file).map(str::to_owned) else { return };
        if self.shown.previews.empty.contains(&file) {
            return self.say_done(NOTHING.into(), cx);
        }
        self.choose_preview(path, !self.is_previewed(file), Some(file));
        self.went_to(file);
        cx.notify();
    }

    /// Shows the file at `path` as it reads, or by its lines; `at` stays where it is.
    pub fn choose_preview(&mut self, path: String, on: bool, at: Option<usize>) {
        self.previews.choose(path, on);
        self.drop_unwanted(at);
    }

    /// The settings say whether files are shown as they read that the reader didn't choose for.
    pub(crate) fn preview_by_default(&mut self, on: bool) {
        if self.previews.wanted.all != on {
            self.previews.wanted.set_all(on);
            self.previews.behind = true;
            self.drop_unwanted(self.current_file());
        }
    }

    /// Shows the files by their lines that aren't to be shown as they read any more: `at`, one of
    /// them or the current one, stays where it is.
    fn drop_unwanted(&mut self, at: Option<usize>) {
        let gone: Vec<usize> = self.shown.previews.read.keys().copied().filter(|&f| !self.is_previewed(f)).collect();
        if !gone.is_empty() {
            self.settle_scroll();
            let place = self.top_anchor();
            let gone: Previewed = gone.into_iter().filter_map(|f| Some((f, self.shown.previews.read.remove(&f)?))).collect();
            self.clear_selection();
            self.drop_pictures(gone);
            self.show_previews(at, place);
        }
    }

    /// P: the same of the current file.
    pub fn toggle_current_preview(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.current_file() else { return };
        if self.preview_path(file).is_some() {
            return self.toggle_preview(file, cx);
        }
        self.say_done("Only Markdown and SVG have a preview".into(), cx);
    }

    /// Reads the files asked for as they will be laid out.
    pub(crate) fn preview_reader(&self, cx: &gpui::App) -> Reader {
        let w = |split: bool| if self.area_w > 0. { self.preview_w(split) } else { 0. };
        Reader {
            wanted: self.previews.wanted.clone(),
            svg: cx.svg_renderer(),
            known: self.shown.previews.read.values().flat_map(Preview::pictures).cloned().collect(),
            documents: self.shown.previews.read.values().filter(|p| p.pictured || !p.has_near()).map(|p| (p.texts, p.passages.clone())).collect(),
            text: cx.text_system().clone(),
            metrics: metrics(),
            w: [w(false), w(true)],
            split: self.split,
        }
    }

    /// The diff shown is another one than that of `was`.
    pub(crate) fn follow_shown_previews(&mut self, was: OfDiff) {
        (self.previews.w, self.previews.behind) = (0., true);
        // Another choice can have been made while it was set aside.
        let read = std::mem::take(&mut self.shown.previews.read);
        let (read, unwanted) = read.into_iter().partition(|(f, _)| self.is_previewed(*f));
        self.shown.previews.read = read;
        self.drop_pictures(was.read);
        self.drop_pictures(unwanted);
    }

    /// The window lets go of the pictures of files `of`, but for those that are shown.
    pub(crate) fn drop_pictures(&mut self, of: Previewed) {
        let still: HashSet<_> = self.shown.previews.read.values().flat_map(Preview::pictures).filter_map(|p| Some(p.data()?.id)).collect();
        // One that is there many times goes once.
        let gone: HashMap<_, _> = of.values().flat_map(Preview::pictures).filter_map(Picture::data).filter(|d| !still.contains(&d.id)).map(|d| (d.id, d)).collect();
        self.previews.gone.extend(gone.into_values());
        self.previews.drawn.retain(|p| p.data().is_some_and(|d| still.contains(&d.id)));
    }

    /// Those shown `before` of files whose text is the same stay, for the document to come: says which
    /// file each is of there.
    pub(crate) fn keep_previews(before: &mut Previewed, coming: &mut Previewed, file: impl Fn(usize) -> Option<usize>) -> HashMap<usize, usize> {
        let is_same = |(was, old): (&usize, &Preview)| {
            let f = file(*was)?;
            coming.get(&f).is_some_and(|new| Arc::ptr_eq(&new.passages, &old.passages)).then_some((*was, f))
        };
        let same: HashMap<usize, usize> = before.iter().filter_map(is_same).collect();
        for (was, &f) in &same {
            if let Some(mut old) = before.remove(was) {
                // Its lines are others in that document.
                old.made_for = None;
                coming.insert(f, old);
            }
        }
        same
    }

    /// What was shown `before` of files that are there still is as it was: what was left out and is
    /// shown. Says where a line's passage is by now, for what is selected; `kept`: those that stayed.
    pub(crate) fn carry_previews(&mut self, before: Previewed, kept: HashMap<usize, usize>, file: impl Fn(usize) -> Option<usize>) -> Moved {
        let mut moved = HashMap::new();
        for (was, old) in &before {
            let Some((f, new)) = file(*was).and_then(|f| Some((f, self.shown.previews.read.get_mut(&f)?))) else { continue };
            let now = same(old, new);
            let of = |all: &HashSet<usize>| all.iter().filter_map(|i| now.get(i).copied()).collect();
            new.open_as((of(&old.opened), of(&old.sources)));
            new.take_laid(old, &now);
            for (&i, &j) in &now {
                let (a, b) = (&old.passages[i], &new.passages[j]);
                for (base, from, to) in [(true, a.old, b.old), (false, a.new, b.new)] {
                    if from.0 > 0 && to.0 > 0 {
                        moved.insert((*was, base, i as u32), (f, j as u32));
                    }
                }
            }
        }
        self.drop_pictures(before);
        Moved { kept, moved }
    }

    /// The diff is the same, but its files were read again: their pictures may be others.
    pub(crate) fn update_previews(&mut self, coming: Previewed) {
        let mut changed = false;
        for (f, new) in coming {
            if self.shown.previews.read.get(&f).is_some_and(|old| !old.is_as(&new)) && let Some(old) = self.shown.previews.read.insert(f, new) {
                self.carry_previews(HashMap::from([(f, old)]), HashMap::new(), Some);
                changed = true;
            }
        }
        if changed {
            self.relayout(|_| {});
        }
    }

    /// Its tab is closed: the window has its pictures no longer.
    pub(crate) fn release_previews(&mut self, cx: &mut gpui::App) {
        let shown = std::mem::take(&mut self.shown.previews.read);
        self.drop_pictures(shown);
        self.drop_aside();
        self.previews.gone.drain(..).for_each(|p| cx.drop_image(p, None));
    }

    /// Reads the files wanted that weren't read with the document shown.
    pub(crate) fn follow_previews(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        #[cfg(test)]
        if NOT_DRAWN.get() {
            return;
        }
        self.previews.draws += 1;
        for picture in std::mem::take(&mut self.previews.gone) {
            cx.drop_image(picture, Some(window));
        }
        if !self.previews.behind {
            return;
        }
        let Some(doc) = self.shown.doc.as_ref() else { return };
        let is_missing = |f: &usize| self.is_previewed(*f) && !self.shown.previews.read.contains_key(f) && !self.shown.previews.reading.contains(f);
        let missing: Vec<usize> = (0..doc.diff.files.len()).filter(is_missing).collect();
        let is_picture = |f: &usize| doc.diff.files[*f].binary;
        let (mut pictures, others): (Vec<usize>, Vec<usize>) = missing.into_iter().partition(is_picture);
        let (missing, more) = if others.is_empty() {
            // A few at a time, those near the view first.
            if self.shown.previews.reading.iter().any(is_picture) {
                return;
            }
            let at = self.current_file().map_or(0, |f| doc.position[f]);
            pictures.sort_by_key(|&f| doc.position[f].abs_diff(at));
            let left = pictures.split_off(pictures.len().min(pictured::FILES_AT_ONCE));
            (pictures, !left.is_empty())
        } else {
            (others, !pictures.is_empty())
        };
        if missing.is_empty() {
            self.previews.behind = false;
            return;
        }
        let sides = match &self.file {
            Some(_) => Some(Sides { old: None, new: self.shown.source.as_ref().and_then(|s| s.new.clone()), whole: true }),
            None => self.versions_shown().map(|v| Sides { old: v.old, new: v.new, whole: false }),
        };
        let (Some(sides), reader) = (sides, self.preview_reader(cx)) else { return };
        let (repo, diff, serial) = (self.repo.clone(), doc.diff.clone(), self.shown.serial);
        self.previews.behind = false;
        self.shown.previews.reading.extend(&missing);
        cx.spawn(async move |this, cx| {
            let (mut read, missing) = cx.background_executor().spawn(async move { (reader.read_files(&repo, &diff, &missing, &sides, None), missing) }).await;
            crate::pause("preview").await;
            this.update(cx, |this, cx| {
                if this.shown.serial != serial {
                    return;
                }
                this.previews.behind |= more;
                let asked = |file: usize| this.preview_path(file).is_some();
                let one = missing.first().copied().filter(|&f| missing.len() == 1 && asked(f));
                // A picture is one row, as what was in its place.
                let same_rows = !missing.iter().any(|&f| asked(f));
                let mut came = false;
                for file in missing {
                    if !this.shown.previews.reading.remove(&file) || !this.is_previewed(file) {
                        continue;
                    }
                    if let Some(read) = read.remove(&file) {
                        this.shown.previews.read.insert(file, read);
                        came = true;
                        continue;
                    }
                    this.shown.previews.empty.insert(file);
                    // Said of what was asked for only.
                    let path = this.preview_path(file).map(str::to_owned);
                    if path.is_some_and(|p| this.previews.wanted.chosen.remove(&p).is_some()) {
                        this.say_done(NOTHING.into(), cx);
                    }
                }
                if came {
                    if !same_rows {
                        this.clear_selection();
                    }
                    this.settle_scroll();
                    this.show_previews(one.or(this.current_file()), this.top_anchor());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Lays the diff out for what files are shown as now: the header of `file` stays where it is, or
    /// else what is read of it (`place`: what was at the top of the view).
    fn show_previews(&mut self, file: Option<usize>, place: Option<Anchor>) {
        let header = file.zip(self.shown.doc.as_ref()).map(|(file, d)| (file, self.shown.layout.top(d.file_rows[file] as usize) - self.scroll_y()));
        let header = header.filter(|&(_, y)| y >= 0.).map(|(file, y)| Anchor::new(file, On::Header, y));
        self.relayout_at(header.or(place), |_| {});
    }

    /// Gives the document the rows of the files shown as they read.
    pub(crate) fn lay_out_previews(&mut self) {
        let whole = self.file.is_some();
        let Some(doc) = self.shown.doc.as_mut() else { return };
        doc.set_readings(self.shown.previews.read.iter_mut().map(|(&f, p)| (f, p.lay_rows(doc, f, whole))).collect());
    }

    /// How wide the text of a file shown as it reads is.
    fn preview_w(&self, split: bool) -> f32 {
        self.code_w(split).min(ux(WIDEST))
    }

    /// Whether they were laid out for another width than the diff's.
    pub(crate) fn previews_outdated(&self) -> bool {
        let high = self.whole_picture().is_some() && (self.previews.h - self.viewport_height()).abs() >= 0.5;
        !self.shown.previews.read.is_empty() && (high || (self.previews.w - self.area_w).abs() >= 0.5)
    }

    /// Finds how high the rows of files shown as they read are: guesses, for what isn't laid out.
    pub(crate) fn measure_previews(&mut self) {
        (self.previews.w, self.previews.h) = (self.area_w, self.viewport_height());
        let w = [false, true].map(|split| self.preview_w(split));
        let room = self.picture_room();
        let Some(doc) = &self.shown.doc else { return };
        let mut notes: HashMap<usize, Vec<columns::Notes>> = HashMap::new();
        for slot in &self.comments.slots {
            if let Some(row) = doc.rows.get(slot.row as usize).filter(|r| r.kind == RowKind::Read) {
                notes.entry(row.file as usize).or_default().push((row.index as usize, slot.sides));
            }
        }
        for (&f, p) in &mut self.shown.previews.read {
            if p.pictured {
                p.heights = vec![p.placed(&room, self.previews.pictured.is_swiped(doc.diff.files[f].path())).h];
                continue;
            }
            let w = w[usize::from(doc.split_file(f))];
            let notes = notes.remove(&f).unwrap_or_default();
            p.lay_for(w);
            if p.measured == Some((w, metrics())) && p.notes == notes {
                continue;
            }
            let all: Vec<_> = p.items.iter().map(|i| p.sizes(i, w)).collect();
            p.guessed = all.iter().enumerate().filter(|(_, h)| h.1).map(|(ix, _)| ix).collect();
            p.heights = all.iter().map(|(h, _)| h[0].max(h[1])).collect();
            p.arrange(&all, &notes);
            p.notes = notes;
            p.measured = p.guessed.is_empty().then(|| (w, metrics()));
        }
        for slot in &mut self.comments.slots {
            if doc.rows.get(slot.row as usize).is_some_and(|r| self.shown.previews.flowing(r)) {
                slot.h = 0.;
            }
        }
    }

    /// Lays out what is in view of files shown as they read, for the width it has now, and has the rest
    /// laid out away from the window. Another height than guessed moves nothing at the top of the view.
    pub(crate) fn lay_previews(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        // More can come to be in view, the less high what was is.
        for _ in 0..4 {
            if !self.lay_in_view(f32::from(crate::ui::inside(window).size.height)) {
                break;
            }
            self.heights_changed();
        }
        let is_guess = |p: &Preview| !p.guessed.is_empty();
        if self.previews.laying.is_some() || !self.shown.previews.read.values().any(is_guess) {
            return;
        }
        let Some(doc) = &self.shown.doc else { return };
        let (text, sizes, serial) = (cx.text_system().clone(), metrics(), self.shown.serial);
        let left = |(&f, p): (&usize, &Preview)| -> Unlaid {
            let w = self.preview_w(doc.split_file(f));
            let mut parts: Vec<(usize, Which)> = p.guessed.iter().filter_map(|&ix| p.items.get(ix)).flat_map(Item::parts).collect();
            parts.sort_unstable_by_key(|p| (p.0, p.1 as usize));
            (f, w, p.passages.clone(), parts)
        };
        let mut left: Vec<_> = self.shown.previews.read.iter().filter(|(_, p)| is_guess(p)).map(left).collect();
        left.sort_unstable_by_key(|l| l.0);
        let stop = Arc::new(AtomicBool::new(false));
        self.previews.laying = Some(stop.clone());
        cx.spawn(async move |this, cx| {
            let laid = cx.background_executor().spawn(async move {
                set_metrics(sizes);
                let text = WindowTextSystem::new(text);
                let lay = |(f, w, passages, parts): Unlaid| {
                    let wanted = parts.into_iter().take_while(|_| !stop.load(Ordering::Relaxed));
                    let mut all = Vec::new();
                    for (i, which) in wanted {
                        if all.last().is_some_and(|(key, _)| *key == (i, which)) {
                            continue;
                        }
                        if which == Which::Old
                            && let Some([a, b]) = passages[i].lay_pair(w, &text)
                        {
                            all.push(((i, Which::Old), Arc::new(a)));
                            all.push(((i, Which::New), Arc::new(b)));
                        } else if let Some(block) = passages[i].block(which) {
                            all.push(((i, which), Arc::new(block.lay(w, &text))));
                        }
                    }
                    (f, w, passages, all)
                };
                left.into_iter().map(lay).collect::<Vec<_>>()
            });
            let laid = laid.await;
            crate::pause("laying").await;
            this.update(cx, |this, cx| {
                this.previews.laying = None;
                cx.notify();
                if this.shown.serial != serial {
                    return;
                }
                let mut any = false;
                for (f, w, passages, all) in laid {
                    if let Some(p) = this.shown.previews.read.get(&f).filter(|p| Arc::ptr_eq(&p.passages, &passages)) {
                        let mut laid = p.laid.borrow_mut();
                        if laid.0 == Some((w, sizes)) {
                            any = true;
                            all.into_iter().for_each(|((i, which), l)| laid.1.put(i, which, l));
                        }
                    }
                }
                if any {
                    this.heights_changed();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Draws the pictures in view, and those near it, and lets go of what was in view longest ago once
    /// they take too much memory.
    pub(crate) fn draw_pictures(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        if self.shown.previews.read.is_empty() {
            return self.play_pictures(&[], cx);
        }
        let (y, h) = (self.scroll_y(), f32::from(crate::ui::inside(window).size.height));
        let rows = self.visible_preview_rows(y, h).chain(self.visible_preview_rows((y - h).max(0.), 3. * h));
        let (mut near, mut in_view): (Vec<Picture>, Vec<Picture>) = Default::default();
        for row in rows {
            let Some((p, item)) = self.preview_row(row) else { continue };
            for (i, which) in item.parts() {
                let Some(picture) = p.passages[i].block(which).and_then(Block::picture) else { continue };
                let side = if which == Which::Old { SelSide::Old } else { SelSide::New };
                let (dy, height) = self.cell_bounds(row, side).unwrap_or((0., self.shown.layout.height(row)));
                let top = self.shown.layout.top(row) + dy;
                if top + height < y - h || top > y + 2. * h {
                    continue;
                }
                if top + height > y && top < y + h && !holds(&in_view, picture) {
                    in_view.push(picture.clone());
                }
                if !holds(&near, picture) {
                    near.push(picture.clone());
                }
            }
        }
        self.play_pictures(&in_view, cx);
        for picture in &near {
            if self.previews.drawing >= pictures::AT_ONCE {
                break;
            }
            if !picture.ask() {
                continue;
            }
            self.previews.drawing += 1;
            let (picture, svg) = (picture.clone(), cx.svg_renderer());
            cx.spawn(async move |this, cx| {
                let drawn = cx.background_executor().spawn(async move {
                    picture.draw(&svg);
                    picture
                });
                let picture = drawn.await;
                this.update(cx, |this, cx| {
                    this.previews.drawing -= 1;
                    if this.shown.previews.read.values().flat_map(Preview::pictures).any(|p| p.is(&picture)) {
                        this.previews.drawn.push(picture);
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let drawn = &mut self.previews.drawn;
        let (seen, far): (Vec<Picture>, Vec<Picture>) = drawn.drain(..).partition(|p| holds(&near, p));
        let mut held: usize = far.iter().map(Picture::bytes).sum();
        for picture in far {
            if held > PICTURES_KEPT {
                held -= picture.bytes();
                self.previews.gone.extend(picture.forget());
            } else {
                drawn.push(picture);
            }
        }
        drawn.extend(seen);
    }

    /// Lays out what is in a view `h` high: whether any of it has another height than guessed.
    fn lay_in_view(&self, h: f32) -> bool {
        let Some((doc, text)) = self.shown.doc.as_ref().zip(self.text_system.as_ref()) else { return false };
        let lay = |row: usize| {
            let r = doc.rows.get(row).filter(|r| r.kind == RowKind::Read)?;
            let p = self.shown.previews.read.get(&(r.file as usize))?;
            let w = self.preview_w(doc.split_file(r.file as usize));
            p.lay_for(w);
            Some(p.lay_row(r.index as usize, w, text))
        };
        self.visible_preview_rows(self.scroll_y(), h).filter(|&row| lay(row) == Some(true)).count() > 0
    }

    /// The view has another width: what is laid out for the one before isn't any use.
    pub(crate) fn width_changed(&mut self) {
        if let Some(stop) = &self.previews.laying {
            stop.store(true, Ordering::Relaxed);
        }
        self.settle_scroll();
        self.relayout_at(self.anchor(), |_| {});
    }

    // ---- what is where -----------------------------------------------------------------

    /// The preview that row `row` is of, and which row of it.
    fn preview_row(&self, row: usize) -> Option<(&Preview, &Item)> {
        let r = self.shown.doc.as_ref()?.rows.get(row).filter(|r| r.kind == RowKind::Read)?;
        let p = self.shown.previews.read.get(&(r.file as usize))?;
        Some((p, p.items.get(r.index as usize)?))
    }

    /// Map a partial text selection back to this version, including deleted
    /// words in a unified edit. Unknown origins retain the block-level target.
    pub(crate) fn selected_source(&self, row: usize, side: SelSide, range: std::ops::Range<usize>) -> Option<(bool, (u32, u32))> {
        let (p, item) = self.preview_row(row)?;
        let (i, which) = p.shown(item, side)?;
        let (passage, file) = (&p.passages[i], self.shown.doc.as_ref()?.rows[row].file as usize);
        let (gone, lines) = passage.block(which)?.source_lines(range)?;
        let base = which == Which::Old || gone || matches!(passage.shown, Shown::Removed(_));
        let span = if base { passage.old } else { passage.new };
        let since = self.shown.doc.as_ref()?.diff.files[file].since_viewed.as_ref().filter(|_| base);
        let there = |lines: &(u32, u32)| lines.0 > 0;
        Some(lines).filter(|l| span.0 > 0 && span.0 <= l.0 && l.1 <= span.1).map(|l| since.map_or(l, |s| s.old_lines(l))).filter(there).map(|l| (base, l))
    }

    /// The offset in what row `row` says on `side` that is nearest to (`x`, `y`) in it.
    pub(crate) fn read_offset_at(&self, row: usize, side: SelSide, x: f32, y: f32) -> usize {
        let place = || {
            let ((p, item), text) = (self.preview_row(row)?, self.text_system.as_ref()?);
            let (i, which) = p.shown(item, side)?;
            let w = self.preview_w(matches!(item, Item::Sides { .. }));
            let dy = self.cell_bounds(row, side).map_or(0., |r| r.0);
            Some(p.passages[i].block(which)?.offset_at((x, y - dy), w, &*p.laid(i, which, w, text)?, text))
        };
        place().unwrap_or(0)
    }

    /// Where in row `row` match `m` is drawn: how far down, and how high it is there.
    pub(crate) fn read_match_at(&self, row: usize, m: Match) -> Option<(f32, f32)> {
        let ((p, item), doc) = (self.preview_row(row)?, self.shown.doc.as_ref()?);
        let at = |side: SelSide| {
            let found = p.found(doc, p.shown(item, side)?, &m)?.into_iter().next()?;
            let b = self.read_boxes(row, side, &found).into_iter().next()?;
            Some((f32::from(b.origin.y), f32::from(b.size.height)))
        };
        at(SelSide::New).or_else(|| at(SelSide::Old)).or_else(|| self.cell_bounds(row, doc.diff.lines[m.line as usize].kind.into()))
    }

    /// Where `range` of what row `row` says on `side` is drawn, from the row's top and from where its
    /// text begins.
    pub(crate) fn read_boxes(&self, row: usize, side: SelSide, range: &std::ops::Range<usize>) -> Vec<gpui::Bounds<gpui::Pixels>> {
        let boxes = || {
            let ((p, item), text) = (self.preview_row(row)?, self.text_system.as_ref()?);
            let (i, which) = p.shown(item, side)?;
            let w = self.preview_w(matches!(item, Item::Sides { .. }));
            let mut boxes = p.passages[i].block(which)?.boxes(range, w, &*p.laid(i, which, w, text)?, text);
            if let Some((dy, _)) = self.cell_bounds(row, side) {
                boxes.iter_mut().for_each(|b| b.origin.y += px(dy));
            }
            Some(boxes)
        };
        boxes().unwrap_or_default()
    }

    /// Shows line `line` of the diff if it is one of those that differ only in the source, in a file
    /// shown as it reads.
    pub(crate) fn open_to_line(&mut self, line: u32) {
        let Some(row) = self.shown.doc.as_ref().and_then(|d| d.line_row(line)) else { return };
        if let Some((_, &Item::Source(i, _))) = self.preview_row(row as usize) {
            let file = self.shown.doc.as_ref().map_or(0, |d| d.rows[row as usize].file as usize);
            self.open_part(file, |p| p.sources.extend([i]));
        }
    }

    /// Opens what was left out from passage `gap.0` up to `gap.1`, as far as line `no` of a version.
    fn open_passage(&mut self, file: usize, gap: (usize, usize), base: bool, no: u32) {
        self.open_part(file, |p| {
            let at = (gap.0..gap.1).find(|&i| p.passages[i].has(base, no)).unwrap_or(gap.0);
            p.opened.extend(at.saturating_sub(AROUND).max(gap.0)..(at + AROUND + 1).min(gap.1));
        });
    }

    /// The row that line `no` of a side of `file` is in, if that is shown as it reads: there from now
    /// on, if it wasn't.
    pub(crate) fn passage_row(&mut self, file: usize, base: bool, no: u32) -> Option<usize> {
        let since = self.shown.doc.as_ref()?.diff.files[file].since_viewed.as_ref().filter(|_| base);
        self.read_row_of(file, base, since.map_or(no, |s| s.was_at(no)))
    }

    /// [`Review::passage_row`] of line `no` of the old version (`base`) or the new one, as that was read.
    fn read_row_of(&mut self, file: usize, base: bool, no: u32) -> Option<usize> {
        self.shown.previews.read.get(&file)?;
        let doc = self.shown.doc.as_mut()?;
        if doc.is_folded(file) || !doc.is_card_open(file) {
            doc.set_folded(file, false);
            doc.set_card_open(file, true);
            self.rows_changed();
        }
        let find = |r: &Review| {
            let doc = r.shown.doc.as_ref()?;
            let start = |row: &usize| doc.read_row(*row).map_or(0, |r| if base { r.was } else { r.new.0 });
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
        let Some(p) = self.shown.previews.read.get(&file) else { return };
        if to.starts_with('#') {
            let which = if base { Which::Old } else { Which::New };
            let blocks: Vec<Block> = p.passages.iter().filter_map(|p| p.block(which).cloned()).collect();
            let line = anchor.and_then(|a| document::title_line(&blocks, &a));
            // One that is the same on both sides is where it is on the new one.
            let row = line.and_then(|no| self.read_row_of(file, base, no).filter(|&r| self.is_at(r, base, no)).or_else(|| self.read_row_of(file, false, no)));
            match row {
                Some(row) => self.go_to_passage(row, base, cx),
                None => self.say(format!("No title {to}").into(), cx),
            }
            return;
        }
        let Some(f) = self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let path = if base { f.old_path.as_deref() } else { f.new_path.as_deref() }.unwrap_or(f.path());
        // `guide/` and `guide/features` are how sites call the files.
        let near = files_at(path, to).into_iter().flat_map(|p| [p.clone(), format!("{p}.md"), format!("{p}/README.md"), format!("{p}/index.md")]);
        let near: Vec<String> = near.collect();
        let Some(version) = self.version(base) else { return };
        let (repo, rev, to) = (self.repo.clone(), self.read_rev(&version), to.to_owned());
        let begun = self.begin(format!("Opening {to}…"), cx);
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move {
                let (path, bytes) = near.into_iter().find_map(|p| Some((p.clone(), repo.read_file(rev.as_deref(), &p).ok()??)))?;
                let line = anchor.filter(|_| reads(&path)).and_then(|a| document::title_line(&document::read(&String::from_utf8_lossy(&bytes)), &a));
                Some((path, line))
            });
            let found = found.await;
            crate::pause("link").await;
            this.update(cx, |this, cx| {
                this.end(begun, cx);
                match found {
                    Some((path, line)) => {
                        let preview = Some(true);
                        cx.emit(ReviewEvent::OpenFile { file: crate::file_tab::FileRef { path, version }, line, keep, preview });
                    }
                    None => this.say(format!("No file {to}").into(), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether row `row` begins with line `no` of the old version (`base`) or the new one.
    fn is_at(&self, row: usize, base: bool, no: u32) -> bool {
        self.shown.doc.as_ref().and_then(|d| d.read_row(row)).is_some_and(|r| (if base { r.was } else { r.new.0 }) == no)
    }

    fn go_to_passage(&mut self, row: usize, base: bool, cx: &mut Context<Self>) {
        let y = self.shown.layout.top(row) + self.block_offset(row, base) - self.head_h();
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
            Item::Sides { old, new } => {
                let index = doc.rows[ix].index as usize;
                if p.run(index).is_some() {
                    return div()
                        .relative()
                        .size_full()
                        .child(nothing(p.clear(index)))
                        .child(div().absolute().top_0().bottom_0().left(px((self.row_w() - 1.) / 2.)).w(px(1.)).bg(ca(HAIRLINE)))
                        .into_any_element();
                }
                let marks = match p.passages[*old].shown {
                    Shown::Same { .. } => [Mark::None; 2],
                    _ => [Mark::Removed, Mark::Added],
                };
                let half = |d: gpui::Div| d.flex_1().min_w_0().h_full();
                div()
                    .size_full()
                    .flex()
                    .child(half(div()).border_r_1().border_color(ca(HAIRLINE)).child(self.read_cell(ix, p, (*old, Which::Old), marks[0], SelSide::Old, cx)))
                    .child(half(div()).child(self.read_cell(ix, p, (*new, Which::New), marks[1], SelSide::New, cx)))
                    .into_any_element()
            }
            Item::Pictured => self.render_pictured(ix, p, cx),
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
                    .bg(ca(HUNK_BG))
                    .border_t_1()
                    .border_b_1()
                    .border_color(ca(HUNK_BORDER))
                    .text_size(tx(SECONDARY))
                    .text_color(c(HUNK_FG))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(expand_button(eid("read-gap", ix), false, open))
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
                    .child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(SMALL_ICON)))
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
        let Some(p) = self.shown.previews.read.get_mut(&file) else { return };
        change(p);
        p.made_for = None;
        self.relayout(|_| {});
    }

    /// What is selected and found in what version `which` of passage `i` says, in row `row`; and whether
    /// the match gone to is in something of it that isn't shown (where a link leads).
    fn lit(&self, row: usize, p: &Preview, (i, which): (usize, Which), side: SelSide) -> (Vec<Lit>, bool) {
        let Some(doc) = &self.shown.doc else { return Default::default() };
        let (found, current) = self.highlights();
        let own = doc.line_ranges(doc.rows[row].file as usize).flat_map(|lines| found.in_lines(lines)).filter(|m| doc.line_row(m.line) == Some(row as u32));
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

    /// The line of the source with the match gone to, if it is one that row `row` stands for.
    fn source_of_match(&self, row: usize) -> Option<String> {
        let (m, doc) = (self.highlights().1?, self.shown.doc.as_ref()?);
        if doc.line_row(m.line) != Some(row as u32) {
            return None;
        }
        let line = doc.display_text(m.line as usize);
        let start = line.floor_char_boundary((m.start as usize).saturating_sub(100));
        let end = line.ceil_char_boundary((m.end as usize + 100).min(start + 350));
        Some(format!("Match in source · {}", &line[start..end]))
    }

    /// A version of a passage: its line numbers, as the lines have them, and its text.
    fn read_cell(&self, row: usize, p: &Preview, (i, which): (usize, Which), mark: Mark, side: SelSide, cx: &mut Context<Self>) -> AnyElement {
        let passage = &p.passages[i];
        let split = side != SelSide::Unified;
        let w = self.preview_w(split);
        let Some(text) = &self.text_system else { return div().into_any_element() };
        let clear = self.shown.doc.as_ref().map_or(0., |d| p.clear(d.rows[row].index as usize));
        let Some((block, laid)) = passage.block(which).zip(p.laid(i, which, w, text)) else {
            return div().relative().size_full().child(nothing(clear)).into_any_element();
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
                .relative()
                .when_some(gutter, |d, bg| d.child(below(clear).bg(bg)))
                .pt(px(down))
                .pr(px(8.))
                .in_code_font()
                .text_size(px(m.code))
                .line_height(px(m.line_h))
                .text_color(number_color)
                .when(n > 0, |d| d.child(n.to_string()))
        };
        let removed = matches!(passage.shown, Shown::Removed(_));
        let (old, new) = self.shown.doc.as_ref().map_or((0, 0), |d| crate::comments::numbers(d, row));
        let (old, new) = (if which == Which::New { 0 } else { old }, if which == Which::Old { 0 } else { new });
        let group = SharedString::from(format!("read-{row}-{}", side as u8));
        let whole = self.file.is_some();
        // One that was viewed and is gone may be on neither side.
        let plus = (!whole && old.max(new) > 0).then(|| {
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
        let source = hidden.then(|| self.source_of_match(row)).flatten();
        let file = self.shown.doc.as_ref().map_or(0, |d| d.rows[row].file as usize);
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
            .when(!(block.tells_rows() && matches!(passage.shown, Shown::Changed { .. })), |d| d.child(below(clear).bg(mark.ground())))
            .when(side != SelSide::New && !whole, |d| d.child(number(old)))
            .when(side != SelSide::Old, |d| d.child(number(new)))
            .child(
                div()
                    .w(px(m.sign_w))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt(px(down))
                    .in_code_font()
                    .text_size(px(m.code))
                    .line_height(px(m.line_h))
                    .text_color(sign_color)
                    .child(sign),
            )
            .child(div().font_family(ui_font()).text_color(c(FG)).child(block.view(row * 2 + usize::from(side == SelSide::Old), w, &laid, &leads, &lit, text)))
            .children(plus)
            .when(covered, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(c(ACCENT))))
            .when_some(source, |d, source| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(ca(MATCH_CURRENT_BG))
                        .id(("source-hit", row * 2 + usize::from(side == SelSide::Old)))
                        .tip(source),
                )
            })
            .into_any_element()
    }

    /// The switch in a file's header: a button that is lit while on.
    pub(crate) fn preview_switch(&self, id: &'static str, file: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.preview_path(file)?;
        let on = self.is_previewed(file);
        let icon = app_icon("book-open-text");
        let button = match on && self.shown.previews.reading.contains(&file) {
            true => crate::ui::icon_button_busy(eid(id, file), icon, format!("{id}-loading-{file}")),
            false => icon_button(eid(id, file), icon),
        };
        Some(
            button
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

//! Review comments: loading the branch's, placing them in the diff, and writing them. How
//! they look is in `comment_cards.rs`, the list of them in `comments_panel.rs`.

use crate::commits_view::{CommitsState, Selection};
use crate::diff_pane::file_span;
use crate::review::{LoadState, Review};
use crate::selection::SelSide;
use dv_core::comments::{CommentError, Message, NewThread, Reviewed, Side, Store, Thread, branch_compared, named_branch};
use dv_core::drafts::{self as stored, Drafts, Record, Target as Aim};
use dv_core::doc::{FileDisplay, NO_ROW};
use dv_core::follow::{self, Code, Located, Place, Versions, excerpt};
use dv_core::model::LineKind;
use dv_core::since;
use dv_core::{DiffDocument, DiffSpec, Repo, RepositoryId, RowKind, Target};
use gpui::{AppContext, Context, Entity, Pixels, Point, Subscription, Window};
use gpui_component::input::{InputEvent, TextareaState};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CardId {
    Thread(u32),
    /// A comment being written.
    Draft(u32),
}

/// A comment of the branch, and where it is in the diff shown.
pub struct Shown {
    pub thread: Thread,
    pub at: Located,
    code: Code,
    /// Resolved, and its work is part of the base by now: in the list, not in the diff.
    pub past: bool,
    /// Its file isn't in what is shown, and was deleted: it isn't in the branch as it is now either.
    pub deleted: bool,
}

impl Shown {
    pub(crate) fn code(&self) -> &Code {
        &self.code
    }
}

/// Where the comments are in a diff.
pub struct Cards {
    /// With what [`Shown::past`] and [`Shown::deleted`] say.
    at: HashMap<u32, (Located, bool, bool)>,
    /// Those of new ones, and whether each is of the diff ([`Draft::here`]).
    drafts: HashMap<u32, (Option<Located>, bool)>,
}

/// The lines a new comment is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewOn {
    pub side: Side,
    pub at: Located,
    /// The commented file, once read, and its name ([`stored::name_of`]): it is kept on disk with
    /// the comment's text.
    code: Option<Code>,
    source: Option<String>,
    /// The code isn't in a commit.
    uncommitted: bool,
}

impl NewOn {
    /// Its file was read.
    fn came(&mut self, code: Code, source: String) {
        self.at.written = excerpt(&code.text, code.start, code.end);
        (self.code, self.source) = (Some(code), Some(source));
    }

    /// Its file, if that is in memory.
    fn file(&self) -> Option<Named> {
        Some((self.source.clone()?, self.code.as_ref()?.text.clone()))
    }
}

/// What a draft becomes. `instead`: a comment on the lines of the one it is to, should that be
/// deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftOn {
    New(NewOn),
    Reply {
        thread: u32,
        instead: Option<NewOn>,
    },
    Edit {
        thread: u32,
        message: u32,
        /// The message as it was when changing it was begun.
        was: String,
        instead: Option<NewOn>,
    },
}

impl DraftOn {
    /// The comment it is to.
    pub fn thread(&self) -> Option<u32> {
        match self {
            DraftOn::New(_) => None,
            DraftOn::Reply { thread, .. } | DraftOn::Edit { thread, .. } => Some(*thread),
        }
    }

    fn new_mut(&mut self) -> Option<&mut NewOn> {
        if let DraftOn::New(on) = self { Some(on) } else { None }
    }

    /// The lines a new comment is on, or would be.
    fn lines_mut(&mut self) -> Option<&mut NewOn> {
        match self {
            DraftOn::New(on) => Some(on),
            DraftOn::Reply { instead, .. } | DraftOn::Edit { instead, .. } => instead.as_mut(),
        }
    }

    /// Takes the lines to be on should the comment it is to be deleted.
    fn take_instead(&mut self) -> Option<NewOn> {
        match self {
            DraftOn::New(_) => None,
            DraftOn::Reply { instead, .. } | DraftOn::Edit { instead, .. } => instead.take(),
        }
    }
}

/// What a text is for.
#[derive(Clone)]
struct About {
    /// The branch compared when it was begun: a new comment belongs to it, whatever is
    /// compared when it is saved.
    branch: String,
    on: DraftOn,
    /// What was reviewed as it was begun: what is committed while it is written comes after it
    /// ([`dv_core::since`]).
    reviewed: Option<Reviewed>,
}

pub struct Draft {
    pub id: u32,
    /// Its text's on disk ([`crate::drafts`]).
    key: u64,
    about: About,
    pub input: Entity<TextareaState>,
    /// A new comment on what is compared now; else it waits until that is compared again.
    here: bool,
    /// Being saved, or waiting for its file to be read to be.
    pub saving: bool,
    /// A new comment's file, being read: what it is saved with when it is sent before that.
    capture: Option<Arc<Capture>>,
    _sub: Subscription,
}

impl Draft {
    pub fn on(&self) -> &DraftOn {
        &self.about.on
    }
}

/// Text of a comment closed with Esc: its file is left on disk ([`NewOn::source`]).
#[derive(Clone)]
pub struct Kept {
    /// The draft it was.
    draft: u32,
    key: u64,
    about: About,
    text: String,
    /// Its file, if that was being read: where its lines are is known once that is.
    capture: Option<Arc<Capture>>,
}

/// The cards under a row of the diff.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub row: u32,
    pub cards: Vec<CardId>,
    /// What they take under the row: nothing where they are in the columns of its two sides.
    pub h: f32,
    /// What those on each side take.
    pub sides: [f32; 2],
}

/// How far to scroll for a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    /// Only as much as it takes to see it.
    Nearest,
    /// The same for the part of it where this draft is written.
    Writing(u32),
    /// This message of it, and the buttons under the last one: with the commented line a third
    /// down the view if both fit. Of a comment with answers not seen yet, all of them too, from
    /// the first; too tall for that, as many as fit from the first, just under the header, as long
    /// as the message gone to is in view with them. Nothing moves if what is gone to is in view.
    Go(u32),
}

#[derive(Default)]
pub struct Comments {
    pub(crate) store: Option<Arc<Store>>,
    /// The branch's comments, by number.
    pub shown: Vec<Shown>,
    /// The others of the repository.
    others: Vec<Thread>,
    pub drafts: Vec<Draft>,
    next_draft: u32,
    /// Back when the comment is opened again.
    kept: Vec<Kept>,
    /// Kept ones to open at the next frame ([`Review::take_kept_texts`]).
    to_open: Vec<u32>,
    /// Their files being read that are waited for, by where each read is: once each.
    watching: HashSet<usize>,
    /// Resolved comments the user opened.
    opened: HashSet<u32>,
    /// Open ones the user folded.
    folded: HashSet<u32>,
    /// Comments that show their earlier messages too.
    whole: HashSet<u32>,
    /// How far the code in their cards is scrolled.
    pub code: HashMap<u32, crate::sideways::Sideways>,
    /// The message whose delete button was pressed once.
    pub confirm_delete: Option<(u32, u32)>,
    /// The comment whose menu in the list was asked to delete it.
    pub(crate) confirm_listed: Option<u32>,
    /// Comments that list all their messages in the panel.
    listed_whole: HashSet<u32>,
    /// Bumped when what the panel lists changes, or how.
    list_serial: u64,
    /// The panel's list, as last laid out.
    pub listed: Option<crate::comments_panel::Listed>,
    #[cfg(feature = "dev-tools")]
    pub lists_made: usize,
    /// The comment last gone to from the list.
    pub current: Option<u32>,
    /// The message of it that was gone to.
    pub current_message: Option<u32>,
    /// That comment while the keys are about it, and where the pointer was first seen since: until
    /// it is moved over the diff.
    pub(crate) held: Option<(u32, Option<Point<Pixels>>)>,
    /// Scroll the list to it at the next frame.
    pub show_current: bool,
    /// Comments whose file isn't in the diff shown: they have no card in it, and open in the list
    /// (`elsewhere.rs`).
    pub away: HashSet<u32>,
    /// Those opened there, each with the section (the open comments, or not) and the time it is listed
    /// at: it stays where it is meanwhile.
    pub(crate) opened_here: HashMap<u32, (bool, i64)>,
    /// How far to scroll the list for one of them.
    pub(crate) reveal_listed: Option<(u32, Reveal)>,
    /// One to be followed to where it is listed once it is changed.
    pub(crate) follow_listed: Option<u32>,
    /// The diffs that have them, of those opened: none if no diff does.
    pub(crate) ways: HashMap<u32, Option<crate::elsewhere::Way>>,
    /// The last look for those.
    pub(crate) ways_read: u64,
    /// A comment, and its message, gone to in a diff on its way, or before it is known where it is.
    pub(crate) going: Option<(u32, u32)>,
    /// That one is to be answered, once it is there.
    pub(crate) answer_going: Option<u32>,
    /// What of the comparison they were last placed in; none in another comparison.
    pub(crate) placed_in: Option<Selection>,
    /// The draft being typed in, when its comment went from the diff to the list, or to the diff:
    /// to be followed there.
    pub(crate) moved: Option<u32>,
    /// What the list is searched for.
    pub query: String,
    /// The sections of the list that are folded: the open comments, the resolved ones.
    folded_sections: [bool; 2],
    /// Read them again at the next frame.
    pub stale: bool,
    /// They are being read.
    pub reading: bool,
    /// The diff was read again because the files on disk turned out to be others.
    caught_up: bool,
    /// What the changes since the comments are counted from may go with a change being made.
    recount: bool,
    /// Where they are is known for the document shown.
    pub placed: bool,
    generation: u64,
    /// Read for the comparison on its way, by the versions and the branch they are of.
    ahead: Option<((Versions, String), Came)>,
    /// Card heights as last measured, and what for.
    pub heights: HashMap<CardId, f32>,
    pub measured: Option<MeasuredFor>,
    /// Bumped when what the cards show or where they are changes.
    pub serial: u64,
    /// The cards in the diff, by row.
    pub slots: Vec<Slot>,
    /// The cards of comments being written on files that aren't in the diff, shown after it.
    pub end: Vec<CardId>,
    pub end_h: f32,
    /// Comments in the diff whose lines aren't visible: they show them.
    pub off_lines: HashSet<CardId>,
    /// The row of the first line each card in the diff is on.
    pub first_rows: HashMap<CardId, u32>,
    /// Rows and sides covered by a comment on several lines (sorted).
    bars: Vec<(u32, Side)>,
    /// Open comments per file of the diff.
    pub open_in: HashMap<usize, usize>,
    /// The file of each comment in the diff.
    pub files: HashMap<u32, usize>,
    pub reveal: Option<(CardId, Reveal)>,
    /// The draft being typed in.
    pub focused: Option<u32>,
    /// Heights of the drafts' fields, as last measured.
    pub fields: std::cell::RefCell<HashMap<u32, f32>>,
}

/// What card heights depend on: the cards, the area's width, sizes, and the layout.
pub type MeasuredFor = (u64, u32, crate::theme::Metrics, (bool, bool));

/// A change to the comments, and the message it wrote (its comment and number), if any.
type Change = Box<dyn FnOnce(&Store) -> Result<Option<(u32, u32)>, CommentError> + Send>;

/// What a change made: the store it was made in, and the change's result.
type Made = (Result<Arc<Store>, CommentError>, Result<Option<(u32, u32)>, CommentError>);

/// A change to the comments that is made once: where it was asked for, or at quit if it wasn't
/// by then. The changes to the comments of one repository are made in the order they were asked for: an
/// answer opens a comment again that was resolved before it.
#[derive(Clone)]
struct Write {
    repo: RepositoryId,
    make: Arc<Mutex<Option<Make>>>,
}

type Make = Box<dyn FnOnce() + Send>;

/// The writes still to make, or just made, as they were asked for.
static WRITES: Mutex<Vec<Write>> = Mutex::new(Vec::new());

impl Write {
    fn new(repo: RepositoryId, make: impl FnOnce() + Send + 'static) -> Write {
        let w = Write { repo, make: Arc::new(Mutex::new(Some(Box::new(make)))) };
        let mut writes = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        // Those made go; one being made is locked.
        writes.retain(|w| match w.make.try_lock() {
            Ok(make) => make.is_some(),
            Err(std::sync::TryLockError::WouldBlock) => true,
            Err(std::sync::TryLockError::Poisoned(_)) => false,
        });
        writes.push(w.clone());
        w
    }

    /// Makes it, unless it was made, after those of its repository asked for before it.
    fn run(&self) {
        let all: Vec<Write> = WRITES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let before = all.iter().take_while(|w| !Arc::ptr_eq(&w.make, &self.make)).filter(|w| w.repo == self.repo);
        for w in before.chain([self]) {
            w.make();
        }
    }

    /// While another thread makes it, waits for that.
    fn make(&self) {
        let mut make = self.make.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(make) = make.take() {
            make();
        }
    }
}

/// Makes the comment changes that are still to be made, or waits for them: as the app quits,
/// so that none is lost.
pub fn finish_writes() {
    finish(|_| true, QUIT_WAIT);
}

/// How far the pointer moves by itself, a hand resting on the mouse.
const HAND_SHAKE: f64 = 4.;

/// How long quitting waits for comments still being written: a write waits for any other
/// program writing to the store, and one stuck there would keep the app from quitting. One not
/// written by then is offered again at the next start ([`crate::drafts`]).
const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// [`finish_writes`] of `repo` only: a test's, the others' going on.
#[cfg(test)]
pub fn finish_writes_of(repo: &RepositoryId) {
    finish(|r| r == repo, QUIT_WAIT);
}

/// Makes the writes to the repositories that are `meant`, waiting at most `wait` for them: the
/// repositories' side by side, so that one stuck doesn't hold up another's.
fn finish(meant: impl Fn(&RepositoryId) -> bool, wait: std::time::Duration) {
    // The last write to a repository is made after all others to it.
    let mut last: HashMap<RepositoryId, Write> = HashMap::new();
    for w in WRITES.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|w| meant(&w.repo)) {
        last.insert(w.repo.clone(), w.clone());
    }
    let (done, made) = std::sync::mpsc::channel();
    let repos = last.len();
    for w in last.into_values() {
        let done = done.clone();
        std::thread::spawn(move || {
            w.run();
            done.send(()).ok();
        });
    }
    let end = std::time::Instant::now() + wait;
    for _ in 0..repos {
        if made.recv_timeout(end.saturating_duration_since(std::time::Instant::now())).is_err() {
            break;
        }
    }
}

/// Comments were written, by the tab with this id (gone, maybe): the others read them again.
pub struct Written(pub gpui::EntityId);

impl gpui::Global for Written {}

/// The draft a change saves, with its text then.
#[derive(Clone)]
struct Saving {
    draft: u32,
    key: u64,
    text: String,
}

impl Comments {
    pub fn thread(&self, id: u32) -> Option<&Shown> {
        self.shown.iter().find(|s| s.thread.id == id)
    }

    pub fn draft(&self, id: u32) -> Option<&Draft> {
        self.drafts.iter().find(|d| d.id == id)
    }

    /// Whether there is text that isn't saved yet.
    pub fn writing(&self, cx: &gpui::App) -> bool {
        self.drafts.iter().any(|d| !d.input.read(cx).value().trim().is_empty())
    }

    pub fn has_kept(&self) -> bool {
        !self.kept.is_empty()
    }

    /// Kept texts whose file was being read: with the code read, once it is. The keys of those.
    fn settle_kept(&mut self) -> Vec<u64> {
        let mut settled = Vec::new();
        for k in &mut self.kept {
            let Some(read) = k.capture.as_ref().and_then(|c| c.done()) else { continue };
            if let (Some((code, _, source)), Some(on)) = (read, k.about.on.new_mut().filter(|on| on.code.is_none())) {
                on.came(code, source);
            }
            k.capture = None;
            settled.push(k.key);
        }
        settled
    }

    /// Reads another repository's comments from now on, if there is another one here.
    /// How often they were read.
    #[cfg(all(test, feature = "dev-tools"))]
    pub fn reads(&self) -> u64 {
        self.generation
    }

    pub fn forget_store(&mut self) {
        self.store = None;
    }

    /// The draft answering comment `thread`.
    pub fn reply_to(&self, thread: u32) -> Option<&Draft> {
        self.drafts.iter().find(|d| matches!(d.on(), DraftOn::Reply { thread: t, .. } if *t == thread))
    }

    /// The draft changing a message.
    pub fn edit_of(&self, thread: u32, message: u32) -> Option<&Draft> {
        self.drafts.iter().find(|d| matches!(d.on(), DraftOn::Edit { thread: t, message: m, .. } if (*t, *m) == (thread, message)))
    }

    /// Whether a comment shows as a card, not as one line: an open one unless it was folded, a
    /// resolved one if it was opened.
    pub fn expanded(&self, s: &Shown) -> bool {
        let id = s.thread.id;
        let shown = if s.thread.is_open() { !self.folded.contains(&id) } else { self.opened.contains(&id) };
        shown || self.written_in(id).next().is_some()
    }

    /// The drafts in comment `thread`: an answer, and changes to its messages.
    pub(crate) fn written_in(&self, thread: u32) -> impl Iterator<Item = &Draft> {
        self.drafts.iter().filter(move |d| d.on().thread() == Some(thread))
    }

    /// Shows comment `id` as a card, or as one line.
    fn set_expanded(&mut self, id: u32, on: bool) {
        let open = self.thread(id).is_some_and(|s| s.thread.is_open());
        let (set, is_in) = if open { (&mut self.folded, !on) } else { (&mut self.opened, on) };
        if is_in { set.insert(id) } else { set.remove(&id) };
    }

    /// Whether a comment shows its earlier messages too.
    pub fn is_whole(&self, thread: u32) -> bool {
        self.whole.contains(&thread)
    }

    /// Whether the panel lists all the messages of a comment.
    pub fn is_listed_whole(&self, thread: u32) -> bool {
        self.listed_whole.contains(&thread)
    }

    pub fn list_serial(&self) -> u64 {
        self.list_serial
    }

    /// What the list shows changed, or how.
    pub(crate) fn list_changed(&mut self) {
        self.list_serial += 1;
    }

    pub fn toggle_listed_whole(&mut self, thread: u32) {
        self.list_changed();
        if !self.listed_whole.remove(&thread) {
            self.listed_whole.insert(thread);
        }
    }

    /// The first message a comment's card shows: of the [`earlier`] ones, one being changed.
    pub fn first_shown(&self, t: &Thread) -> usize {
        let earlier = if self.is_whole(t.id) { 0 } else { earlier(&t.messages) };
        (0..earlier).find(|&i| self.edit_of(t.id, t.messages[i].id).is_some()).unwrap_or(earlier)
    }

    /// Whether the list's `open` comments, or its resolved ones, are folded.
    pub fn is_section_folded(&self, open: bool) -> bool {
        self.folded_sections[usize::from(!open)]
    }

    pub fn fold_section(&mut self, open: bool, fold: bool) {
        self.list_changed();
        self.folded_sections[usize::from(!open)] = fold;
    }

    pub fn open_count(&self) -> usize {
        self.shown.iter().filter(|s| s.thread.is_open()).count()
    }

    /// The side a card's lines are on.
    pub fn side(&self, card: CardId) -> Side {
        match card {
            CardId::Thread(id) => self.thread(id).map_or(Side::New, |s| s.thread.side),
            CardId::Draft(id) => match self.draft(id).map(Draft::on) {
                Some(DraftOn::New(on)) => on.side,
                _ => Side::New,
            },
        }
    }

    pub fn slot(&self, row: usize) -> Option<&Slot> {
        self.slots.binary_search_by_key(&(row as u32), |s| s.row).ok().map(|i| &self.slots[i])
    }

    pub fn is_covered(&self, row: usize, side: Side) -> bool {
        self.bars.binary_search(&(row as u32, side)).is_ok()
    }

    /// The comments are those of `repository` (its common git directory), as far as known.
    pub fn may_be_of(&self, repository: &Path) -> bool {
        self.store.as_ref().is_none_or(|s| s.repository() == repository)
    }

    /// Where they are in the diff shown, for when it is shown again.
    pub fn cards(&self) -> Option<Cards> {
        let at = || self.shown.iter().map(|s| (s.thread.id, (s.at.clone(), s.past, s.deleted))).collect();
        let drafts = || self.drafts.iter().map(|d| (d.id, (if let DraftOn::New(on) = &d.about.on { Some(on.at.clone()) } else { None }, d.here))).collect();
        self.placed.then(|| Cards { at: at(), drafts: drafts() })
    }

    /// No card is in the diff, until they are placed.
    pub(crate) fn clear_cards(&mut self) {
        self.slots.clear();
        self.end.clear();
        self.bars.clear();
        self.off_lines.clear();
        self.first_rows.clear();
        self.open_in.clear();
        self.files.clear();
        self.serial += 1;
    }

    /// Back in the diff `cards` are of: until they are read again they are where they were.
    pub fn put_back(&mut self, mut cards: Cards) {
        for s in &mut self.shown {
            if let Some((at, past, deleted)) = cards.at.remove(&s.thread.id) {
                (s.at, s.past, s.deleted) = (at, past, deleted);
            }
        }
        for d in &mut self.drafts {
            if let Some((at, here)) = cards.drafts.remove(&d.id) {
                d.here = here;
                if let (Some(on), Some(at)) = (d.about.on.new_mut(), at) {
                    on.at = at;
                }
            }
        }
        self.placed = true;
    }

    /// Where comments and new ones are in a later read of the diff, until they are looked for again:
    /// `now` says the number that a line of a path on a side has, and the path.
    pub(crate) fn carry(&mut self, now: impl Fn(Side, &str, u32) -> Option<(u32, String)>) {
        let shown = self.shown.iter_mut().map(|s| (s.thread.side, &mut s.at));
        let new = self.drafts.iter_mut().filter_map(|d| d.about.on.new_mut()).map(|on| (on.side, &mut on.at));
        for (side, at) in shown.chain(new) {
            let on = |no: u32| now(side, &at.path, no);
            let moved = match at.place {
                Some(Place::Lines { start, end, changed }) => on(start).zip(on(end)).map(|((start, _), (end, path))| (Place::Lines { start, end: end.max(start), changed }, path)),
                Some(Place::Removed { after }) => on(after).map(|(after, path)| (Place::Removed { after }, path)),
                None => None,
            };
            if let Some((place, path)) = moved {
                (at.place, at.path) = (Some(place), path);
            }
        }
    }

    /// Finds the rows the cards go under, and which comments have none for want of their file.
    /// Where a file is folded (or hidden by the filter) its cards aren't shown. `whole`: the
    /// comparison, while `doc` is a part of it.
    pub fn place(&mut self, doc: &DiffDocument, view: &Selection, whole: Option<&crate::shown::Aside>) {
        self.clear_cards();
        if !self.placed {
            return;
        }
        let before = self.placed_in.replace(view.clone());
        struct Want {
            card: CardId,
            side: Side,
            place: Place,
            bar: bool,
        }
        let mut files: HashMap<usize, Vec<Want>> = HashMap::new();
        let in_commit = matches!(view, Selection::Commit(_));
        let file_of = |side: Side, path: &str| file_in(doc, side, path);
        // One commit's diff lacks nearly all of the comments: a click on one goes to the whole
        // comparison, if that has it.
        let is_away = |s: &Shown| !in_commit || !in_whole(s, whole);
        let mut away: HashSet<u32> = HashSet::new();
        let typed_in = self.focused.and_then(|d| if let CardId::Thread(id) = self.card_of(d)? { Some(id) } else { None });
        // Those answered in the list stay there until that is done, also when a later read of the
        // diff has their file.
        let stays: HashSet<u32> = match before.as_ref() == Some(view) {
            true => self.away.iter().copied().filter(|&id| self.written_in(id).next().is_some()).collect(),
            false => HashSet::new(),
        };
        for s in &self.shown {
            let (id, open) = (s.thread.id, s.thread.is_open());
            // One commit's diff only has the comments whose lines are in it.
            let at = file_of(s.thread.side, &s.at.path).zip(s.at.place).filter(|_| !in_commit || s.at.unchanged());
            match at {
                _ if stays.contains(&id) => drop(away.insert(id)),
                None if is_away(s) => drop(away.insert(id)),
                Some((f, place)) if !s.past || self.opened.contains(&id) || self.written_in(id).next().is_some() => {
                    if open {
                        *self.open_in.entry(f).or_default() += 1;
                    }
                    self.files.insert(id, f);
                    files.entry(f).or_default().push(Want { card: CardId::Thread(id), side: s.thread.side, place, bar: open });
                }
                _ => {}
            }
        }
        for d in &self.drafts {
            let DraftOn::New(NewOn { side, at, .. }) = d.on() else { continue };
            if !d.here {
                continue;
            }
            let card = CardId::Draft(d.id);
            match file_of(*side, &at.path).zip(at.place) {
                Some((f, place)) => files.entry(f).or_default().push(Want { card, side: *side, place, bar: true }),
                None => self.end.push(card),
            }
        }
        let mut under: HashMap<u32, Vec<CardId>> = HashMap::new();
        for (file, wants) in files {
            if !doc.is_shown(file) || doc.display(file) == FileDisplay::Folded {
                continue;
            }
            let span = file_span(doc, file);
            let rows: Vec<(u32, u32, u32)> = span
                .clone()
                .filter(|&r| matches!(doc.rows[r].kind, RowKind::Line | RowKind::Read))
                .map(|r| {
                    let (old, new) = numbers(doc, r);
                    (r as u32, old, new)
                })
                .collect();
            for w in wants {
                let no = |r: &(u32, u32, u32)| if w.side == Side::Old { r.1 } else { r.2 };
                let (start, end, gone) = match w.place {
                    Place::Lines { start, end, .. } => (start, end, false),
                    Place::Removed { after } => (after, after, true),
                };
                // Its last line, or the last one the diff shows before it.
                let at = rows.iter().rev().find(|r| (1..=end).contains(&no(r)));
                let exact = at.is_some_and(|r| match doc.read_row(r.0 as usize) {
                    // A block is all of its lines; of those left out, nothing is shown.
                    Some(b) => b.says.iter().any(Option::is_some) && (if w.side == Side::Old { b.old } else { b.new }).1 >= end,
                    None => no(r) == end,
                });
                if in_commit && !exact {
                    if let CardId::Thread(id) = w.card && self.thread(id).is_some_and(is_away) {
                        away.insert(id);
                    }
                    continue;
                }
                if !exact && !gone {
                    self.off_lines.insert(w.card);
                }
                let first = (span.start + 1).min(span.end - 1) as u32;
                let under_row = at.map_or(first, |r| r.0);
                self.first_rows.insert(w.card, rows.iter().find(|r| (start.max(1)..=end).contains(&no(r))).map_or(under_row, |r| r.0));
                under.entry(under_row).or_default().push(w.card);
                if w.bar && start < end {
                    self.bars.extend(rows.iter().filter(|r| (start..=end).contains(&no(r))).map(|r| (r.0, w.side)));
                }
            }
        }
        if away != self.away {
            if typed_in.is_some_and(|id| away.contains(&id) != self.away.contains(&id)) {
                self.moved = self.focused;
            }
            self.away = away;
            self.list_changed();
        }
        self.bars.sort_unstable();
        self.slots = under.into_iter().map(|(row, cards)| Slot { row, cards, h: 0., sides: [0.; 2] }).collect();
        self.slots.sort_unstable_by_key(|s| s.row);
        for s in &mut self.slots {
            s.cards.sort_unstable();
        }
        self.sum_heights();
    }
}

/// The file of `doc` with `path` on `side`.
fn file_in(doc: &DiffDocument, side: Side, path: &str) -> Option<usize> {
    doc.diff.files.iter().position(|f| if side == Side::Old { f.old_path.as_deref() == Some(path) } else { f.new_path.as_deref() == Some(path) })
}

/// Whether the comparison, `whole` while a part of it is shown, has comment `s`. It does until it is
/// known: a part can be read first.
pub(crate) fn in_whole(s: &Shown, whole: Option<&crate::shown::Aside>) -> bool {
    let Some(whole) = whole else { return true };
    let at = whole.left.as_ref().and_then(|l| l.cards.as_ref()?.at.get(&s.thread.id)).map_or(&s.at, |(at, ..)| at);
    at.place.is_some() && whole.shown.doc.as_ref().is_some_and(|d| file_in(d, s.thread.side, &at.path).is_some())
}

/// The line numbers a row shows on the old and the new side (0: none, as for a row that isn't of lines).
pub(crate) fn numbers(doc: &DiffDocument, row: usize) -> (u32, u32) {
    let r = doc.rows[row];
    match r.kind {
        RowKind::Read => return doc.read_row(row).map_or((0, 0), |r| (r.old.0, r.new.0)),
        RowKind::Line => {}
        _ => return (0, 0),
    }
    let line = |l: u32| doc.diff.lines.get(l as usize).filter(|_| l != NO_ROW);
    let left = line(r.index);
    (left.map_or(0, |l| l.old_no), line(r.right).or(left).map_or(0, |l| l.new_no))
}

/// The new side of a file as its diff shows it, without the lines it doesn't show.
struct AsShown {
    /// Of each hunk: where its old side starts and ends, and its new side, from which line on.
    hunks: Vec<(usize, usize, usize, Vec<String>)>,
}

impl AsShown {
    fn of(doc: &DiffDocument, file: usize) -> AsShown {
        // Its hunks aren't of the old side: all of it is known.
        if let Some(s) = &doc.diff.files[file].since_viewed {
            return AsShown { hunks: vec![(0, usize::MAX, 0, s.now.lines().map(str::to_owned).collect())] };
        }
        let side = |lines: std::ops::Range<u32>| {
            let lines = doc.diff.lines[lines.start as usize..lines.end as usize].iter();
            lines.filter(|l| matches!(l.kind, LineKind::Context | LineKind::Added)).map(|l| doc.diff.line_text(l).to_owned()).collect()
        };
        let hunks = doc.diff.files[file].hunks.iter().map(|h| {
            // An empty side starts after the line it names.
            let first = |start: u32, count: u32| if count == 0 { start as usize } else { (start as usize).saturating_sub(1) };
            let old = first(h.old_start, h.old_count);
            (old, old + h.old_count as usize, first(h.new_start, h.new_count), side(h.lines.clone()))
        });
        AsShown { hunks: hunks.collect() }
    }

    /// The whole file, the lines between the hunks from its old side `old`.
    fn over(&self, old: &str) -> String {
        let old: Vec<&str> = old.lines().collect();
        let between = |from: usize, to: usize| old.get(from.min(old.len())..to.clamp(from, old.len().max(from)).min(old.len())).unwrap_or_default();
        let mut out: Vec<&str> = Vec::new();
        let mut at = 0;
        for (start, end, new_start, lines) in &self.hunks {
            out.extend(between(at, *start));
            // Line numbers are what the diff says, whatever the old side turned out to be.
            out.resize(*new_start, "");
            out.extend(lines.iter().map(String::as_str));
            at = *end;
        }
        out.extend(between(at, old.len()));
        out.iter().flat_map(|l| [l, "\n"]).collect()
    }
}

impl Review {
    /// The versions the diff shows; none until they are known, and while another comparison
    /// is loading in its place.
    pub(crate) fn versions_shown(&self) -> Option<Versions> {
        if !matches!(self.state, LoadState::Ready) {
            return None;
        }
        let source = self.shown.source.as_ref()?;
        Some(Versions { old: source.old.clone(), new: source.new.clone() })
    }

    /// What the comparison that is shown next is between, unless a part of it is there before it.
    fn on_its_way(&self) -> Option<&crate::review::Between> {
        self.coming.as_ref().filter(|_| matches!(self.state, LoadState::Loading))
    }

    /// What comments are read for: the versions and the branch shown, or those of the comparison on
    /// its way.
    fn read_for(&self) -> Option<ReadFor> {
        if let Some(b) = self.on_its_way() {
            let branch = self.branch_compared().filter(|branch| self.is_on(b.checkout.as_ref(), branch))?;
            return Some(ReadFor { at: b.versions(), branch, base: b.versions().old });
        }
        Some(ReadFor { at: self.versions_shown()?, branch: self.comment_branch()?, base: self.whole().and_then(|w| w.source.as_ref()?.old.clone()) })
    }

    /// The branch reviewed as it is now: the working tree (none), or its last commit.
    fn latest(&self) -> Option<String> {
        let (Some(info), Some(branch)) = (&self.info, self.branch_compared()) else { return None };
        // In the middle of a rebase the working tree isn't the branch.
        if !info.rebasing && dv_core::comments::branch_on(&info.head, info.linked.as_deref()) == branch {
            return None;
        }
        // One that only a remote has is as it was fetched, or as it is shown.
        let shown = || match self.on_its_way() {
            Some(b) => b.new_side.clone(),
            None => self.whole()?.source.as_ref()?.new.clone(),
        };
        self.latest_commit().or_else(shown)
    }

    /// The last commit of the branch reviewed, if it is a local one: by its hash, as the versions shown
    /// are.
    pub(crate) fn latest_commit(&self) -> Option<String> {
        let (info, branch) = (self.info.as_ref()?, self.branch_compared()?);
        info.branches.iter().find(|b| b.name == branch).map(|b| b.sha.clone())
    }

    /// The branch new comments belong to: the one that was compared when what is shown was
    /// read. None for a working tree read while another branch was checked out (the repository
    /// not read again yet): its lines are none of this one's.
    fn comment_branch(&self) -> Option<String> {
        let read_on = self.shown.source.as_ref().and_then(|s| s.checkout.as_ref());
        self.shown.branch.clone().filter(|b| self.is_on(read_on, b))
    }

    /// Whether what was `checkout` as it was read, if anything was, is of `branch`.
    fn is_on(&self, checkout: Option<&dv_core::repo::Head>, branch: &str) -> bool {
        let linked = self.info.as_ref().and_then(|i| i.linked.as_deref());
        checkout.is_none_or(|h| dv_core::comments::branch_on(h, linked) == branch)
    }

    /// The last commit of what is reviewed, as it was read: that under the working tree, and all
    /// of them where one is shown.
    fn last_commit(&self) -> Option<String> {
        match (&self.shown.sel, &self.commits) {
            (Selection::Commit(_), CommitsState::Ready(c)) => Some(c.target_sha.clone()),
            (Selection::Commit(_), _) => None,
            _ => self.shown.source.as_ref()?.tip.clone(),
        }
    }

    /// What is reviewed, for what is written now: none where it doesn't end at the branch, with
    /// the sides swapped say.
    fn reviewing(&self) -> Option<Reviewed> {
        self.rounds_of(self.loaded_spec.as_ref()?)?;
        Some(Reviewed { branch: self.comment_branch()?, commit: self.last_commit()?, time: dv_core::comments::now() })
    }

    /// The branch compared, if it was given by name, else the one checked out.
    pub(crate) fn branch_compared(&self) -> Option<String> {
        let info = self.info.as_ref()?;
        Some(branch_compared(info, self.subject.as_ref()?, self.explicit.as_ref(), self.comments_of()))
    }

    /// The branch whose comments go with the refs compared, if they were gone to from one.
    pub(crate) fn comments_of(&self) -> Option<&str> {
        let spec = self.explicit.as_ref()?;
        self.comments_of.iter().find(|(s, _)| s == spec).map(|(_, branch)| branch.as_str())
    }

    pub(crate) fn keep_comments_of(&mut self, spec: &DiffSpec, branch: String) {
        self.comments_of.retain(|(s, _)| s != spec);
        self.comments_of.push((spec.clone(), branch));
    }

    /// What the rounds of comments on `spec` are of, if it ends where their branch does. (HEAD on
    /// none is a commit like any other: another one checked out isn't what became of it.)
    pub(crate) fn rounds_of(&self, spec: &DiffSpec) -> Option<since::Query> {
        let (info, subject, branch) = (self.info.as_ref()?, self.subject.as_ref()?, self.branch_compared()?);
        let remote = match &spec.target {
            // In the middle of a rebase neither is where the branch ends.
            Target::WorkingTree if !subject.detached && !info.rebasing => false,
            Target::Rev(t) if !subject.detached && !info.rebasing && matches!(t.as_str(), "HEAD" | "@") => false,
            Target::Rev(t) if self.explicit.is_some() => named_branch(info, t)?.1,
            Target::Rev(t) if *t == subject.revs.remote_branch => true,
            Target::Rev(t) if !subject.detached && *t == subject.revs.branch => false,
            _ => return None,
        };
        let known = [(subject.has.base, &subject.revs.base), (subject.has.remote_base, &subject.revs.remote_base), (self.explicit.is_some() && spec.merge_base, &spec.base)];
        // The branch itself, here or as pushed, is nothing it was begun from.
        let bases: Vec<String> = known.into_iter().filter(|(there, base)| *there && named_branch(info, base).is_none_or(|(b, _)| b != branch)).map(|(_, base)| base.clone()).collect();
        let base = bases.contains(&spec.base).then(|| spec.base.clone());
        let pushed = (subject.has.remote_branch && branch == subject.branch).then(|| subject.revs.remote_branch.clone());
        Some(since::Query { branch, target: spec.target.clone(), remote, bases, base, pushed })
    }

    /// Reads the branch's comments and finds where they are in the diff shown. Those on its commits
    /// are among them: once these are listed.
    pub fn load_comments(&mut self, cx: &mut Context<Self>) {
        let listed = !matches!(self.commits, CommitsState::Loading);
        if listed && self.read_for().is_some() {
            self.comments.stale = false;
            self.read_comments(None, cx);
        }
    }

    /// Whether they are still to come: they never do in a comparison that can't be shown.
    pub(crate) fn comments_are_coming(&self) -> bool {
        matches!(self.state, LoadState::Loading) || self.comments.reading || self.comments.stale && self.read_for().is_some()
    }

    /// Comments read for a comparison on its way go: another is, or it can't be read.
    pub(crate) fn drop_comments_ahead(&mut self) {
        self.comments.ahead = None;
    }

    /// Takes the comments read beside the diff that has come, or being read, as those of it.
    pub(crate) fn take_comments_ahead(&mut self, cx: &mut Context<Self>) {
        let shown = self.versions_shown().zip(self.comment_branch());
        match self.comments.ahead.take() {
            Some((of, (store, found, waiting, delivered))) if Some(&of) == shown.as_ref() => {
                self.comments.stale = false;
                self.comments.store = Some(store);
                self.show_comments(found, cx);
                self.take_kept_texts(waiting, &delivered, cx);
            }
            // They are placed in it once they are read.
            None if self.comments.reading => self.comments.stale = false,
            _ => {}
        }
    }

    /// Nothing else changed: reads them again if there are others than those last read.
    pub(crate) fn look_for_comments(&mut self, cx: &mut Context<Self>) {
        let c = &self.comments;
        let Some(store) = c.store.clone().filter(|_| c.placed && !c.stale) else {
            self.comments.stale = true;
            return cx.notify();
        };
        let mut known: Vec<Thread> = c.shown.iter().map(|s| &s.thread).chain(&c.others).cloned().collect();
        known.sort_by_key(|t| t.id);
        cx.spawn(async move |this, cx| {
            let same = cx.background_executor().spawn(async move {
                let mut now = store.threads().unwrap_or_default();
                now.sort_by_key(|t| t.id);
                now == known
            });
            if !same.await {
                this.update(cx, |this, cx| {
                    this.comments.stale = true;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Whether other comments show now that these commits are listed, or their places are others.
    pub(crate) fn comments_go_with_commits(&self) -> bool {
        let c = &self.comments;
        let (CommitsState::Ready(list), Some(branch), true) = (&self.commits, self.comment_branch(), c.placed && !c.reading) else { return true };
        let own: HashSet<String> = list.list.iter().map(|c| c.sha.to_string()).collect();
        !c.drafts.is_empty() || !c.kept.is_empty() || c.shown.iter().any(|s| !s.thread.is_about(&branch, &own)) || c.others.iter().any(|t| t.is_about(&branch, &own))
    }

    /// [`Review::load_comments`], after making `change` (which ends the draft it saves).
    fn read_comments(&mut self, change: Option<(Change, Option<Saving>)>, cx: &mut Context<Self>) {
        if self.file.is_some() {
            return;
        }
        self.settle_kept_texts(cx);
        // Not known while another branch's checkout isn't read yet: a change is still made, and
        // the comments are read once they can be.
        let read_for = self.read_for().filter(|_| change.is_none() || self.on_its_way().is_none());
        if read_for.is_none() && change.is_none() {
            return;
        }
        let Some(id) = self.repository() else { return };
        // Unknown while the diff is loading: a change is still made.
        let (at, branch, base) = read_for.map_or((None, None, None), |r| (Some(r.at), Some(r.branch), r.base));
        self.comments.generation += 1;
        self.comments.reading = true;
        let generation = self.comments.generation;
        let (store, state_dir, repo) = (self.comments.store.clone(), crate::persist::dir(), self.repo.clone());
        let own: HashSet<String> = match &self.commits {
            CommitsState::Ready(c) => c.list.iter().map(|c| c.sha.to_string()).collect(),
            _ => HashSet::new(),
        };
        let latest = Latest { rev: self.latest(), commit: self.latest_commit() };
        // Kept texts' files are on disk: read for where their lines are, and let go.
        let drafts: Vec<(u32, Code, Option<Option<String>>)> = self
            .comments
            .drafts
            .iter()
            .map(|d| (d.id, d.on(), false))
            .chain(self.comments.kept.iter().map(|k| (k.draft, &k.about.on, true)))
            .filter_map(|(id, on, kept)| match on {
                DraftOn::New(on) => Some((id, on.code.clone()?, kept.then(|| on.source.clone()))),
                _ => None,
            })
            .collect();
        let kept_dir = Drafts::new(&state_dir);
        let held = crate::drafts::held(cx.entity_id(), cx);
        let changes = change.is_some();
        let (change, saving) = change.unzip();
        let read_for = at.clone().zip(branch.clone());
        let read_at = at.clone();
        let open = {
            let (repo, id) = (repo.clone(), id.clone());
            Arc::new(move || match &store {
                Some(s) => Ok(s.clone()),
                None => Store::open_of(&state_dir, &repo, &id).map(Arc::new),
            })
        };
        // Made whatever becomes of the tab: at quit, if not before.
        let made: Arc<Mutex<Option<Made>>> = Arc::default();
        let write = change.map(|f| {
            let (made, open) = (made.clone(), open.clone());
            Write::new(id.clone(), move || {
                let result = match open() {
                    Ok(s) => {
                        let changed = f(&s);
                        (Ok(s), changed)
                    }
                    Err(e) => (Err(e), Ok(None)),
                };
                *made.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            })
        });
        let by = cx.entity_id();
        // That of a text shows on its button.
        let begun = (changes && !saving.as_ref().is_some_and(Option::is_some)).then(|| self.begin("Saving…", cx));
        cx.spawn(async move |this, cx| {
            if write.is_some() {
                crate::pause("write").await;
            }
            let (changed, found, stored) = cx
                .background_executor()
                .spawn(async move {
                    let made = write.and_then(|w| {
                        w.run();
                        made.lock().unwrap_or_else(|e| e.into_inner()).take()
                    });
                    let (store, changed) = made.unwrap_or_else(|| (open(), Ok(None)));
                    let store = match store {
                        Ok(s) => s,
                        Err(e) => return (Err(e), Ok(None), None),
                    };
                    let (Some(at), Some(branch)) = (read_at, branch) else {
                        let stored = if changes { store.threads().ok() } else { None };
                        return (changed, Ok(None), stored);
                    };
                    let drafts: Vec<(u32, Code)> = drafts
                        .into_iter()
                        .filter_map(|(id, code, source)| match source {
                            None => Some((id, code)),
                            Some(name) => Some((id, Code { text: kept_dir.source(&name?).ok()?, ..code })),
                        })
                        .collect();
                    let found = read(&store, &repo, &branch, &own, base.as_deref(), &drafts, (&at, &latest));
                    drop(drafts);
                    // The texts kept for the branch that no tab shows, as last written, and which
                    // of those sent are saved: none while what was asked for isn't written yet.
                    let waiting: Vec<Waiting> = match crate::drafts::flush_texts() {
                        true => kept_dir
                            .of(store.id(), &branch)
                            .into_iter()
                            .filter(|r| !held.contains(&r.key) && !crate::drafts::sending(r.key))
                            .map(|record| Waiting { file: file_of(&kept_dir, &record), record })
                            .collect(),
                        false => Vec::new(),
                    };
                    let sent: Vec<&Record> = waiting.iter().map(|w| &w.record).filter(|r| r.state == stored::State::Sent).collect();
                    let delivered: HashSet<u64> = match sent.is_empty() {
                        true => HashSet::new(),
                        false => store.threads().map(|t| sent.iter().filter(|r| stored::delivered(r, &t)).map(|r| r.key).collect()).unwrap_or_default(),
                    };
                    (changed, found.map(|f| Some((store, f, waiting, delivered))), None)
                })
                .await;
            crate::pause("read-comments").await;
            // Whatever became of this tab.
            if changes && changed.is_ok() {
                cx.update(|cx| cx.set_global(Written(by)));
            }
            let lost = saving.as_ref().is_some_and(|s| s.is_some()) && changed.is_err();
            let open = this.update(cx, |this, cx| {
                if let Some(begun) = begun {
                    this.end(begun, cx);
                }
                if let Some(s) = saving.flatten() {
                    let (draft, key) = (s.draft, s.key);
                    crate::drafts::end_send(key);
                    this.draft_saved(s, &changed, cx);
                    // Still to be sent, or sent and gone. Its tab closed, or on another repository, it is
                    // kept as the save left it.
                    let c = &this.comments;
                    match (this.closed || this.repository().as_ref() != Some(&id), c.drafts.iter().any(|d| d.id == draft) || c.kept.iter().any(|k| k.draft == draft)) {
                        (true, _) => {}
                        (false, true) => this.keep_on_disk(key, None, cx),
                        (false, false) => crate::drafts::remove(key),
                    }
                }
                match (&changed, &found) {
                    (Err(CommentError::Changed(now)), _) => {
                        let now = now.lines().next().unwrap_or_default();
                        this.say(format!("Changed meanwhile to “{now}”. Save again to replace it.").into(), cx)
                    }
                    (Err(e), _) | (_, Err(e)) => this.say(format!("Comments: {e}").into(), cx),
                    _ => {}
                }
                this.comments.reading &= this.comments.generation != generation;
                let on_its_way = this.on_its_way().is_some_and(|b| Some(b.versions()) == at);
                if this.comments.generation == generation && on_its_way {
                    if let (Some(of), Ok(Some(read))) = (read_for, found) {
                        this.comments.ahead = Some((of, read));
                    }
                } else if this.comments.generation != generation || this.versions_shown() != at {
                    // A later read may have come before this change.
                    this.comments.stale |= changes;
                } else if let Ok(Some((store, found, waiting, delivered))) = found {
                    this.comments.store = Some(store);
                    this.show_comments(found, cx);
                    this.take_kept_texts(waiting, &delivered, cx);
                } else if let Some(stored) = stored {
                    // With no diff to place them in, they are where they were, as they are now.
                    let mut stored: HashMap<u32, Thread> = stored.into_iter().map(|t| (t.id, t)).collect();
                    this.comments.shown.retain_mut(|s| stored.remove(&s.thread.id).map(|t| s.thread = t).is_some());
                    this.comments.list_changed();
                    this.heights_changed();
                    this.follow_seen(cx);
                }
                if changes && std::mem::take(&mut this.comments.recount) && let (CommitsState::Ready(_), Some(spec)) = (&this.commits, this.loaded_spec.clone()) {
                    this.load_commits(&spec, None, cx);
                }
                cx.notify();
                !this.closed
            });
            // Its tab closed meanwhile: what wasn't saved, kept with why, is offered to the others.
            if !open.unwrap_or(false) && lost {
                cx.update(|cx| cx.set_global(Written(by)));
            }
        })
        .detach();
    }

    /// Draft `s.draft` was saved as the message `saved` says, or wasn't.
    fn draft_saved(&mut self, s: Saving, saved: &Result<Option<(u32, u32)>, CommentError>, cx: &mut Context<Self>) {
        let current = self.comment_branch();
        let c = &mut self.comments;
        c.serial += 1;
        let open = c.drafts.iter().position(|d| d.id == s.draft);
        // Closed meanwhile, its text was kept.
        let kept = c.kept.iter().position(|k| k.draft == s.draft);
        let about = match (open, kept) {
            (Some(i), _) => &mut c.drafts[i].about,
            (_, Some(i)) => &mut c.kept[i].about,
            _ => return,
        };
        if let (Err(CommentError::Changed(now)), DraftOn::Edit { was, .. }) = (saved, &mut about.on) {
            was.clone_from(now);
        }
        let text = match (open, kept) {
            (Some(i), _) => c.drafts[i].input.read(cx).value().trim().to_owned(),
            (_, Some(i)) => c.kept[i].text.trim().to_owned(),
            _ => return,
        };
        if saved.is_err() {
            if let Some(i) = open {
                c.drafts[i].saving = false;
            }
        } else if text.is_empty() || text == s.text {
            let about = match (open, kept) {
                (Some(i), _) => c.drafts.remove(i).about,
                (_, Some(i)) => c.kept.remove(i).about,
                _ => return,
            };
            if matches!(about.on, DraftOn::New(_)) && current.is_some_and(|b| b != about.branch) {
                self.say_done(format!("Saved on {}", about.branch).into(), cx);
            }
        } else if let Ok(Some((thread, message))) = *saved {
            // Typing went on: what was added changes the message.
            let about = match (open, kept) {
                (Some(i), _) => {
                    c.drafts[i].saving = false;
                    &mut c.drafts[i].about
                }
                (_, Some(i)) => &mut c.kept[i].about,
                _ => return,
            };
            let instead = about.on.lines_mut().cloned();
            about.on = DraftOn::Edit { thread, message, was: s.text, instead };
        }
    }

    fn show_comments(&mut self, found: Found, cx: &mut Context<Self>) {
        let branch = self.comment_branch().unwrap_or_default();
        let c = &mut self.comments;
        (c.shown, c.others) = (found.shown, found.others);
        c.list_serial += 1;
        c.placed = true;
        // What an answer is to can be deleted: the message changed, then it is a reply; the
        // whole comment, then it is one of its own (if anything was written).
        c.drafts.retain(|d| d.on().thread().is_none_or(|t| found.all.contains(&t) || !d.input.read(cx).value().trim().is_empty()));
        let mut answered: HashSet<u32> = c.drafts.iter().filter_map(|d| if let DraftOn::Reply { thread, .. } = d.on() { Some(*thread) } else { None }).collect();
        let shown = &c.shown;
        let abouts = c.drafts.iter_mut().map(|d| &mut d.about).chain(c.kept.iter_mut().map(|k| &mut k.about));
        for about in abouts {
            let gone = match about.on {
                DraftOn::New(_) => false,
                DraftOn::Reply { thread, .. } => !found.all.contains(&thread),
                DraftOn::Edit { thread, message, .. } if found.all.contains(&thread) => {
                    let there = shown.iter().find(|s| s.thread.id == thread).is_none_or(|s| s.thread.messages.iter().any(|m| m.id == message));
                    if !there && answered.insert(thread) {
                        about.on = DraftOn::Reply { thread, instead: about.on.take_instead() };
                        false
                    } else {
                        !there
                    }
                }
                DraftOn::Edit { .. } => true,
            };
            if gone && let Some(instead) = about.on.take_instead() {
                about.on = DraftOn::New(instead);
                // Where that is now is still to be found.
                c.stale = true;
            }
        }
        for d in &mut c.drafts {
            let Some(NewOn { at, .. }) = d.about.on.new_mut() else { continue };
            d.here = d.about.branch == branch;
            if let Some((_, now, own)) = found.drafts.iter().find(|f| f.0 == d.id) {
                // Also where its code is the same (a new branch was begun from here).
                d.here |= *own || now.unchanged();
                *at = now.clone();
            }
        }
        for k in &mut c.kept {
            if let Some(NewOn { at, .. }) = k.about.on.new_mut()
                && let Some((_, now, _)) = found.drafts.iter().find(|f| f.0 == k.draft)
            {
                *at = now.clone();
            }
        }
        self.heights_changed();
        self.comments_came(cx);
        self.catch_up(cx);
        // What was seen of comments that are gone goes with them.
        if let Some(id) = self.repository() {
            crate::marks::change_seen(&id, cx, |s| {
                let had = s.comments.len();
                s.keep_only(&found.all);
                s.comments.len() != had
            });
        }
        self.follow_seen(cx);
    }

    /// Comments are placed in the files as they are on disk: reads the diff again if it shows
    /// others (once: what git makes of a file can differ from it for good).
    fn catch_up(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.shown.doc.as_ref().filter(|_| self.versions_shown().is_some_and(|v| v.new.is_none())) else { return };
        let on_disk = self.comments.shown.iter().filter(|s| s.thread.side == Side::New).map(|s| &s.at);
        let fits = |at: &Located| {
            let Some(f) = doc.diff.files.iter().position(|f| f.new_path.as_ref() == Some(&at.path)) else { return true };
            let shown = doc.lines_of(f).map(|l| &doc.diff.lines[l as usize]).filter(|l| l.new_no > 0);
            let now: HashMap<u32, &str> = at.now.iter().map(|l| (l.no, l.text.trim_end_matches('\r'))).collect();
            shown.filter_map(|l| Some((doc.diff.line_text(l), now.get(&l.new_no)?))).all(|(shown, now)| shown.trim_end_matches('\r') == *now)
        };
        if on_disk.into_iter().all(fits) {
            self.comments.caught_up = false;
        } else if !std::mem::replace(&mut self.comments.caught_up, true) {
            self.catch_up_with_files(cx);
        }
    }

    /// Makes `change` to the comments, then shows them.
    fn change_comments(
        &mut self,
        change: impl FnOnce(&Store) -> Result<Option<(u32, u32)>, CommentError> + Send + 'static,
        saving: Option<Saving>,
        cx: &mut Context<Self>,
    ) {
        (self.comments.confirm_delete, self.comments.confirm_listed) = (None, None);
        self.read_comments(Some((Box::new(change), saving)), cx);
    }

    // ---- writing ---------------------------------------------------------------------

    /// Starts a comment on lines `start..=end` of `file`.
    pub fn comment_on(&mut self, file: usize, side: Side, start: u32, end: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.shown.doc.as_ref().filter(|_| self.file.is_none()) else { return };
        let (Some(at), Some(branch)) = (self.versions_shown(), self.comment_branch()) else { return };
        let f = &doc.diff.files[file];
        let Some(path) = (if side == Side::Old { f.old_path.clone() } else { f.new_path.clone() }) else { return };
        let place = Place::Lines { start, end, changed: false };
        let uncommitted = side == Side::New && at.new.is_none();
        let at_lines = Located { path: path.clone(), place: Some(place), written: Vec::new(), now: Vec::new() };
        let on = DraftOn::New(NewOn { side, at: at_lines, code: None, source: None, uncommitted });
        // One being written for another branch waits for it, hidden.
        if let Some(d) = self.comments.drafts.iter().find(|d| d.about.branch == branch && same_target(d.on(), &on)) {
            let id = d.id;
            return self.focus_draft(id, window, cx);
        }
        // A file of the working tree can be another by now.
        let in_diff = uncommitted.then(|| {
            let numbered = doc.lines_of(file).map(|l| &doc.diff.lines[l as usize]).filter(|l| (start..=end).contains(&l.new_no));
            let lines = numbered.map(|l| (l.new_no as usize, doc.diff.line_text(l).to_owned())).collect();
            InDiff { file: AsShown::of(doc, file), lines, old_path: f.old_path.clone(), old_rev: at.old.clone() }
        });
        // Of uncommitted changes: the last one before them.
        let commit = at.new.clone().or_else(|| self.last_commit());
        self.clear_selection();
        let id = self.add_draft(on, window, cx);
        // The whole file: what the comment's lines are followed from.
        let rev = if side == Side::Old { at.old } else { at.new };
        let Some(key) = self.comments.draft(id).map(|d| d.key) else { return };
        let state_dir = crate::persist::dir();
        let capture = Arc::new(Capture { repo: self.repo.clone(), rev, path, commit, side, start, end, in_diff, key, state_dir, read: Default::default() });
        crate::drafts::begin_read(key);
        if let Some(d) = self.comments.drafts.iter_mut().find(|d| d.id == id) {
            d.capture = Some(capture.clone());
        }
        let by = cx.entity_id();
        cx.spawn(async move |this, cx| {
            crate::pause("capture").await;
            let code = cx.background_executor().spawn(async move { capture.read() }).await;
            crate::pause("comment").await;
            // Its tab closed meanwhile: its text, if it was kept, is offered to the others.
            if !this.update(cx, |this, _| !this.closed).unwrap_or(false) {
                return cx.update(|cx| cx.set_global(Written(by)));
            }
            this.update(cx, |this, cx| {
                let Some((code, differs, source)) = code else {
                    this.keep_text(id, cx);
                    this.say("The file can't be read".into(), cx);
                    this.catch_up_with_files(cx);
                    return this.heights_changed();
                };
                if let Some(d) = this.comments.drafts.iter_mut().find(|d| d.id == id)
                    && let Some(on) = d.about.on.new_mut()
                {
                    on.came(code, source);
                    d.capture = None;
                    this.keep_draft_on_disk(id, cx);
                }
                // Closed with Esc meanwhile.
                this.settle_kept_texts(cx);
                if differs {
                    this.catch_up_with_files(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The comment gone to, while the keys are about it.
    pub fn held_comment(&self) -> Option<u32> {
        self.comments.held.map(|(id, _)| id).filter(|&id| self.comments.thread(id).is_some())
    }

    /// The pointer is moved to `p`, over the diff: the keys are about what is under it.
    pub fn let_go_of_comment(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((_, from)) = &mut self.comments.held else { return };
        let from = *from.get_or_insert(p);
        if (p - from).magnitude() > HAND_SHAKE {
            self.comments.held = None;
            cx.notify();
        }
    }

    /// The comment that C and ⇧C are about: the one gone to, else the one under the pointer. (Out
    /// of sight, the one gone to is meant where there is no other.)
    fn comment_meant(&self, window: &Window, cx: &gpui::App) -> Option<u32> {
        let held = self.held_comment();
        held.filter(|&id| self.comment_in_view(id, cx)).or_else(|| self.comment_at(window.mouse_position())).or(held)
    }

    /// Goes back to comment `id`, out of sight: to the message of it gone to, or its last.
    fn back_to_comment(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(last) = self.comments.thread(id).and_then(|s| s.thread.messages.last()).map(|m| m.id) else { return };
        self.go_to_message(id, self.comments.current_message.filter(|_| self.comments.current == Some(id)).unwrap_or(last), cx);
    }

    /// Answers the comment gone to, gone back to first if it is out of sight: folded away, or not
    /// in what is shown, there is nothing to write in.
    pub fn reply_to_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.held_comment() else { return };
        if !self.comment_in_view(id, cx) {
            self.back_to_comment(id, cx);
        }
        self.reply_to_comment(id, window, cx);
    }

    /// ⇧C: resolves the comment meant, or reopens it; one out of sight is gone back to first.
    pub fn toggle_resolved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.comment_meant(window, cx) else {
            if self.file.is_none() {
                self.say("Go to a comment to resolve it".into(), cx);
            }
            return;
        };
        let Some(open) = self.comments.thread(id).map(|s| s.thread.is_open()) else { return };
        if !self.comment_in_view(id, cx) {
            self.back_to_comment(id, cx);
        } else if self.comments.reply_to(id).is_some() {
            // As its buttons: what is written in it comes first.
            self.reply_to_comment(id, window, cx);
        } else if open {
            self.be_done_with(id, cx);
        } else {
            self.reopen_comment(id, cx);
        }
    }

    /// C: answers the comment gone to; else comments on the selected lines, answers the comment
    /// under the pointer, or comments on the line there.
    pub fn comment_on_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.held_comment().filter(|&id| self.comment_in_view(id, cx));
        let selected = self.selected_lines().filter(|_| held.is_none());
        if selected.is_none() && let Some(id) = held.or_else(|| self.comment_at(window.mouse_position())) {
            return self.reply_to_comment(id, window, cx);
        }
        let target = selected.or_else(|| {
            let p = window.mouse_position();
            if !self.diff_scroll.bounds().contains(&p) {
                return None;
            }
            let side = self.side_at(f32::from(p.x));
            let row = self.pos_at(p, side, true)?.row as usize;
            self.line_of_row(row, side)
        });
        match target {
            Some((file, side, start, end)) => self.comment_on(file, side, start, end, window, cx),
            None if self.file.is_none() => self.say("Select the lines to comment on".into(), cx),
            None => {}
        }
    }

    /// The line a row shows on `side`: its file, side and number (as a range).
    fn line_of_row(&self, row: usize, side: SelSide) -> Option<(usize, Side, u32, u32)> {
        let doc = self.shown.doc.as_ref()?;
        let r = doc.rows.get(row).filter(|r| matches!(r.kind, RowKind::Line | RowKind::Read))?;
        let (old, new) = numbers(doc, row);
        let (side, no) = match side {
            SelSide::Old if doc.split_file(r.file as usize) => (Side::Old, old),
            SelSide::New if doc.split_file(r.file as usize) => (Side::New, new),
            _ if new > 0 => (Side::New, new),
            _ => (Side::Old, old),
        };
        let last = doc.read_row(row).map_or(no, |r| if side == Side::Old { r.old.1 } else { r.new.1 });
        (no > 0).then_some((r.file as usize, side, no, last))
    }

    /// The lines a click on the plus of `row` comments on: the selected ones if it is one of
    /// them, else its own.
    pub fn plus_lines(&self, row: usize, side: SelSide) -> Option<(usize, Side, u32, u32)> {
        self.versions_shown()?;
        let own = self.line_of_row(row, side)?;
        // A passage in one column is of both versions.
        let both = self.shown.doc.as_ref().filter(|d| !d.split_file(own.0)).and_then(|d| d.read_row(row));
        let on = |s: Side| match both {
            Some(r) => Some(if s == Side::Old { r.old } else { r.new }).filter(|lines| lines.0 > 0),
            None => (s == own.1).then_some((own.2, own.3)),
        };
        let selected = self.selected_lines().filter(|s| s.0 == own.0 && on(s.1).is_some_and(|(from, to)| s.2 <= to && from <= s.3));
        Some(selected.unwrap_or(own))
    }

    /// The selected lines, of the first file they are in: on the new side, unless all of them
    /// were removed (or the old side of a split view is selected).
    fn selected_lines(&self) -> Option<(usize, Side, u32, u32)> {
        let sel = self.shown.text_sel.filter(|s| !s.is_empty())?;
        let doc = self.shown.doc.as_ref()?;
        let (s, mut e) = sel.ordered();
        // Up to the start of a line doesn't take that line.
        if e.offset == 0 && e.row > s.row {
            e.row -= 1;
        }
        let rows = (s.row as usize..=e.row as usize).filter(|&r| doc.rows.get(r).is_some_and(|r| r.kind == RowKind::Line) || doc.read_row(r).is_some_and(|r| r.says[0].is_some() || r.says[1].is_some()));
        let file = doc.rows[rows.clone().next()?].file;
        let split = doc.split_file(file as usize);
        let (mut old, mut new) = (Vec::new(), Vec::new());
        for r in rows.filter(|&r| doc.rows[r].file == file) {
            if let Some(text) = doc.said(r, sel.side == SelSide::New)
                && let Some((range, _)) = sel.in_row(r, text.text.len())
                && !range.is_empty() && range != (0..text.text.len())
                && let Some((base, (start, end))) = self.selected_source(r, sel.side, range) {
                if base { &mut old } else { &mut new }.extend([start, end]);
                continue;
            }
            let (o, n) = doc.read_row(r).map_or_else(|| { let (o, n) = numbers(doc, r); ((o, o), (n, n)) }, |r| (r.old, r.new));
            old.extend([o.0, o.1]);
            new.extend([n.0, n.1]);
        }
        let range = |v: &[u32]| {
            let v = || v.iter().copied().filter(|&n| n > 0);
            v().min().zip(v().max())
        };
        let (side, (start, end)) = match sel.side {
            SelSide::Old if split => (Side::Old, range(&old)?),
            SelSide::New if split => (Side::New, range(&new)?),
            _ => match range(&new) {
                Some(r) => (Side::New, r),
                None => (Side::Old, range(&old)?),
            },
        };
        Some((file as usize, side, start, end))
    }

    pub fn reply_to_comment(&mut self, thread: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.mean_listed(thread, cx);
        match self.comments.reply_to(thread).map(|d| d.id) {
            Some(id) => self.focus_draft(id, window, cx),
            None => {
                let instead = self.comments.in_place_of(thread);
                self.add_draft(DraftOn::Reply { thread, instead }, window, cx);
            }
        }
    }

    pub fn edit_message(&mut self, thread: u32, message: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.mean_listed(thread, cx);
        if let Some(id) = self.comments.edit_of(thread, message).map(|d| d.id) {
            return self.focus_draft(id, window, cx);
        }
        let Some(was) = self.comments.thread(thread).and_then(|s| s.thread.messages.iter().find(|m| m.id == message)).map(|m| m.text.clone())
        else {
            return;
        };
        let instead = self.comments.in_place_of(thread);
        self.add_draft(DraftOn::Edit { thread, message, was, instead }, window, cx);
    }

    /// Opens a composer for `on` and types in it.
    fn add_draft(&mut self, mut on: DraftOn, window: &mut Window, cx: &mut Context<Self>) -> u32 {
        // Ones left empty go.
        self.comments.drafts.retain(|d| d.saving || !d.input.read(cx).value().trim().is_empty());
        let branch = self.comment_branch().unwrap_or_default();
        let kept = self.comments.kept.iter().position(|k| k.about.branch == branch && same_target(&k.about.on, &on));
        let (text, key, reviewed) = match (kept.map(|i| self.comments.kept.remove(i)), &mut on) {
            (Some(k), on) => {
                if let (DraftOn::Edit { was, .. }, DraftOn::Edit { was: then, .. }) = (on, k.about.on) {
                    *was = then;
                }
                (k.text, k.key, k.about.reviewed)
            }
            (None, DraftOn::Edit { was, .. }) => (was.clone(), stored::new_key(), self.reviewing()),
            (None, _) => (String::new(), stored::new_key(), self.reviewing()),
        };
        let about = About { branch, on, reviewed };
        self.comments.next_draft += 1;
        let id = self.comments.next_draft;
        self.new_draft(id, key, about, text, window, cx);
        self.comments.hold_open();
        self.focus_draft(id, window, cx);
        id
    }

    /// A composer for `about`, with `text` in it.
    fn new_draft(&mut self, id: u32, key: u64, about: About, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = match about.on {
            DraftOn::New(_) => "Comment",
            DraftOn::Reply { .. } => "Reply",
            DraftOn::Edit { .. } => "",
        };
        let input = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx).placeholder(placeholder);
            s.set_value(text, window, cx);
            s
        });
        let sub = cx.subscribe_in(&input, window, move |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change | InputEvent::Focus | InputEvent::Blur => {
                if matches!(ev, InputEvent::Change) {
                    this.keep_draft_on_disk(id, cx);
                }
                this.comments.serial += 1;
                this.comments.reveal = None;
                if matches!(ev, InputEvent::Change) {
                    this.reveal_draft(id);
                }
                cx.notify();
            }
            InputEvent::PressEnter { secondary: true, .. } => {
                this.save_draft(id, cx);
                this.keys_to_diff(window, cx);
            }
            InputEvent::PressEnter { .. } => {}
        });
        crate::drafts::give(key, &cx.entity(), cx);
        self.comments.drafts.push(Draft { id, key, about, input, here: true, saving: false, capture: None, _sub: sub });
        self.comments.placed = true;
        self.heights_changed();
    }

    fn focus_draft(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.comments.draft(id).map(|d| d.input.clone()) else { return };
        input.update(cx, |s, cx| s.focus(window, cx));
        self.reveal_draft(id);
        cx.notify();
    }

    /// Keeps draft `id` in view as it is written, where its card is.
    fn reveal_draft(&mut self, id: u32) {
        match self.comments.card_of(id) {
            Some(CardId::Thread(t)) if self.comments.away.contains(&t) => self.comments.reveal_listed = Some((t, Reveal::Writing(id))),
            card => self.comments.reveal = card.map(|c| (c, Reveal::Writing(id))),
        }
    }

    /// Saves draft `id`, unless it is empty or being saved.
    pub fn save_draft(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(d) = self.comments.drafts.iter_mut().find(|d| d.id == id && !d.saving) else { return };
        let text = d.input.read(cx).value().trim().to_owned();
        if !text.is_empty() {
            d.saving = true;
            self.send_draft(id, text, cx);
        }
    }

    /// Saves `text` as what draft `id` is for.
    fn send_draft(&mut self, id: u32, text: String, cx: &mut Context<Self>) {
        let Some(d) = self.comments.draft(id) else { return };
        let About { branch, on, reviewed } = d.about.clone();
        let key = d.key;
        // Begun before what came since, it is what that came after.
        if !matches!(on, DraftOn::Edit { .. }) && let (Some(r), CommitsState::Ready(c)) = (&reviewed, &self.commits) {
            self.comments.recount |= r.commit != c.target_sha;
        }
        // Kept as sent until it is saved: if the app quits first, it is offered again.
        let record = self.record(key, Some(stored::State::Sent), cx).map(|(mut r, files)| {
            r.text = text.clone();
            crate::drafts::put(r.clone(), files);
            crate::drafts::begin_send(key);
            r
        });
        let saving = Some(Saving { draft: id, key, text: text.clone() });
        let dir = crate::persist::dir();
        let Some(d) = self.comments.draft(id) else { return };
        match on {
            // Its file is being read: read again for this, whatever becomes of the draft.
            DraftOn::New(NewOn { code: None, uncommitted, .. }) => {
                let Some(capture) = d.capture.clone() else { return };
                let save = move |store: &Store| {
                    let (code, _, _) = capture.read().ok_or_else(|| CommentError::Unreadable(capture.path.clone()))?;
                    add(store, &branch, &code, uncommitted, &text, reviewed).map(|t| Some((t.id, t.last_message)))
                };
                self.change_comments(kept_until_saved(dir, record, save), saving, cx)
            }
            DraftOn::New(NewOn { code: Some(code), uncommitted, .. }) => {
                let save = move |store: &Store| add(store, &branch, &code, uncommitted, &text, reviewed).map(|t| Some((t.id, t.last_message)));
                self.change_comments(kept_until_saved(dir, record, save), saving, cx)
            }
            DraftOn::Reply { thread, .. } => {
                // An answer opens a resolved one again.
                if self.comments.away.contains(&thread) && self.comments.thread(thread).is_some_and(|s| !s.thread.is_open()) {
                    self.comments.follow_listed = Some(thread);
                }
                let save = move |store: &Store| store.reply_on(thread, None, &text, reviewed).map(|t| Some((thread, t.last_message)));
                self.change_comments(kept_until_saved(dir, record, save), saving, cx)
            }
            DraftOn::Edit { thread, message, was, .. } => {
                let save = move |store: &Store| store.edit(thread, message, &was, &text).map(|_| Some((thread, message)));
                self.change_comments(kept_until_saved(dir, record, save), saving, cx)
            }
        }
    }

    /// Closes draft `id`; with `keep`, its text is back when it is opened again.
    pub fn cancel_draft(&mut self, id: u32, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        // One being sent closes when it is saved: its text isn't kept to be sent again.
        if keep && self.comments.draft(id).is_some_and(|d| d.saving) {
            return self.keys_to_diff(window, cx);
        }
        if keep {
            self.keep_text(id, cx);
        } else if let Some(d) = self.comments.draft(id).filter(|d| !d.saving) {
            crate::drafts::remove(d.key);
        }
        self.comments.drafts.retain(|d| d.id != id);
        self.heights_changed();
        self.keys_to_diff(window, cx);
        cx.notify();
    }

    /// Gives the keys to what the tab shows; beside another tab's file, to that.
    pub(crate) fn keys_to_diff(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden { cx.emit(crate::review::ReviewEvent::KeysBack) } else { window.focus(&self.diff_focus, cx) }
    }

    /// Closes draft `id` but keeps its text.
    fn keep_text(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(i) = self.comments.drafts.iter().position(|d| d.id == id) else { return };
        let d = self.comments.drafts.remove(i);
        let text = d.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return crate::drafts::remove(d.key);
        }
        self.comments.kept.push(Kept { draft: d.id, key: d.key, about: d.about, text, capture: d.capture });
        self.keep_on_disk(d.key, None, cx);
        // Its file's text is on disk by now.
        if let Some(k) = self.comments.kept.last_mut().filter(|k| k.capture.is_none()) {
            lighten(&mut k.about);
        }
        self.watch_kept(cx);
    }

    /// Kept texts whose file has been read since: kept on disk with it, which is let go.
    fn settle_kept_texts(&mut self, cx: &mut Context<Self>) {
        for key in self.comments.settle_kept() {
            self.keep_on_disk(key, None, cx);
            if let Some(k) = self.comments.kept.iter_mut().find(|k| k.key == key) {
                lighten(&mut k.about);
            }
        }
    }

    /// What is kept on disk of text `key` (a draft's, or one kept here) as it is now, as `state`
    /// (else open or kept, as it is), and copies of the files it is on that are in memory.
    fn record(&self, key: u64, state: Option<stored::State>, cx: &gpui::App) -> Option<(Record, crate::drafts::Copies)> {
        let c = &self.comments;
        let (about, text, now, capture) = match c.drafts.iter().find(|d| d.key == key) {
            Some(d) => (&d.about, d.input.read(cx).value().to_string(), stored::State::Open, d.capture.as_deref()),
            None => {
                let k = c.kept.iter().find(|k| k.key == key)?;
                (&k.about, k.text.clone(), stored::State::Kept, k.capture.as_deref())
            }
        };
        let (target, file) = target_of(&about.on, capture)?;
        // While its text is in memory, it is kept on disk with this.
        let files = file.into_iter().filter(|(_, text)| !text.is_empty()).collect();
        let (branch, reviewed, time) = (about.branch.clone(), about.reviewed.clone(), dv_core::comments::now());
        Some((Record { key, repository: self.repository()?, branch, target, text, reviewed, state: state.unwrap_or(now), time }, files))
    }

    /// Keeps text `key` on disk as it is now (as `state`); an empty one is forgotten. One being
    /// saved stays as it was sent.
    fn keep_on_disk(&self, key: u64, state: Option<stored::State>, cx: &gpui::App) {
        if self.comments.drafts.iter().any(|d| d.key == key && d.saving) {
            return;
        }
        match self.record(key, state, cx) {
            Some((r, _)) if r.text.trim().is_empty() => crate::drafts::remove(key),
            Some((r, files)) => crate::drafts::put(r, files),
            None => {}
        }
    }

    /// [`Review::keep_on_disk`] for draft `id`, or the text kept of it.
    fn keep_draft_on_disk(&self, id: u32, cx: &gpui::App) {
        let c = &self.comments;
        let key = c.drafts.iter().find(|d| d.id == id).map(|d| d.key).or_else(|| c.kept.iter().find(|k| k.draft == id).map(|k| k.key));
        if let Some(key) = key {
            self.keep_on_disk(key, None, cx);
        }
    }

    /// Its tab is closing: the texts being written in it are put away on disk, to come back when
    /// their branch is shown again.
    pub fn put_away_texts(&self, cx: &gpui::App) {
        for d in &self.comments.drafts {
            self.keep_on_disk(d.key, Some(stored::State::Kept), cx);
        }
    }

    /// Another repository is in the place of the one shown: what is written here for that one is kept on
    /// disk, and is back with it. Its comments aren't this one's.
    pub(crate) fn leave_repository(&mut self, cx: &mut Context<Self>) {
        let c = &self.comments;
        for key in c.drafts.iter().map(|d| d.key).chain(c.kept.iter().map(|k| k.key)).collect::<Vec<_>>() {
            self.keep_on_disk(key, None, cx);
            crate::drafts::let_go(key, cx);
        }
        self.named = Default::default();
        // Nor are any of its numbers. What is still being read is of that one: a later reading counts.
        let c = std::mem::take(&mut self.comments);
        self.comments = Comments {
            generation: c.generation + 1,
            next_draft: c.next_draft,
            ways_read: c.ways_read + 1,
            serial: c.serial + 1,
            list_serial: c.list_serial + 1,
            query: c.query,
            folded_sections: c.folded_sections,
            stale: true,
            ..Comments::default()
        };
        self.heights_changed();
    }

    /// Takes the texts kept on disk for the branch shown that no other tab has: those put away
    /// are kept here, the others opened (being written, or not saved, which is said), and those
    /// sent are forgotten if they are saved by now.
    fn take_kept_texts(&mut self, waiting: Vec<Waiting>, delivered: &HashSet<u64>, cx: &mut Context<Self>) {
        let me = cx.entity();
        let here: HashSet<u64> = self.comments.drafts.iter().map(|d| d.key).chain(self.comments.kept.iter().map(|k| k.key)).collect();
        let (mut failed, mut taken) = (Vec::new(), false);
        for Waiting { record: r, file } in waiting {
            let key = r.key;
            let busy = crate::drafts::sending(key) || crate::drafts::reading(key);
            if here.contains(&key) || busy || crate::drafts::forgotten(key) || !crate::drafts::claim(key, &me, cx) {
                continue;
            }
            if r.state == stored::State::Sent && delivered.contains(&key) {
                crate::drafts::remove(key);
                continue;
            }
            let why = match &r.state {
                stored::State::Open | stored::State::Kept => None,
                stored::State::Sent => Some("the app quit while it was being saved".to_owned()),
                stored::State::Failed(why) => Some(why.clone()),
            };
            self.comments.next_draft += 1;
            let draft = self.comments.next_draft;
            let open = r.state != stored::State::Kept;
            let mut kept = kept_from(r, draft);
            // To be written on: with the code it was begun on, if that is kept.
            if open && with_file(&mut kept.about.on, file) {
                self.comments.to_open.push(draft);
                failed.extend(why);
            }
            self.comments.kept.push(kept);
            taken = true;
        }
        match failed.as_slice() {
            [] => {}
            [why] => self.say(format!("Not saved: {why}").into(), cx),
            more => self.say(format!("{} comments not saved", more.len()).into(), cx),
        }
        if taken {
            self.comments.stale = true;
            cx.notify();
        }
    }

    /// Opens the texts taken to be written on ([`Review::take_kept_texts`]), with the code they
    /// were begun on; without focus.
    pub fn open_taken_texts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comments.to_open.is_empty() {
            return;
        }
        for draft in std::mem::take(&mut self.comments.to_open) {
            let Some(i) = self.comments.kept.iter().position(|k| k.draft == draft) else { continue };
            let Kept { key, about, text, .. } = self.comments.kept.remove(i);
            self.new_draft(draft, key, about, text, window, cx);
            // Not sent: being written again.
            self.keep_on_disk(key, None, cx);
        }
        self.hold_written(cx);
    }

    /// Kept texts whose file is still being read are placed again once it is: where their lines
    /// are in what is shown by then, before they are found again by line.
    fn watch_kept(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.comments;
        let reading: Vec<Arc<Capture>> =
            c.kept.iter().filter_map(|k| k.capture.clone()).filter(|r| r.done().is_none() && c.watching.insert(Arc::as_ptr(r) as usize)).collect();
        if reading.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let reading = cx
                .background_executor()
                .spawn(async move {
                    for r in &reading {
                        r.read();
                    }
                    reading
                })
                .await;
            this.update(cx, |this, cx| {
                for r in &reading {
                    this.comments.watching.remove(&(Arc::as_ptr(r) as usize));
                }
                this.settle_kept_texts(cx);
                this.comments.stale = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- the cards' buttons ----------------------------------------------------------

    /// Folds a comment to one line, or opens it again. What is being written in it is kept, as
    /// with Esc.
    pub fn toggle_comment(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(on) = self.comments.thread(id).map(|s| !self.comments.expanded(s)) else { return };
        if !on && !self.put_away_in(id, window, cx) {
            return;
        }
        self.comments.set_expanded(id, on);
        self.comments.reveal = Some((CardId::Thread(id), Reveal::Nearest));
        self.heights_changed();
        cx.notify();
    }

    /// Closes what is being written in comment `id`, as Esc does: not while it is being sent.
    pub(crate) fn put_away_in(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.comments.written_in(id).any(|d| d.saving) {
            return false;
        }
        for draft in self.comments.written_in(id).map(|d| d.id).collect::<Vec<_>>() {
            self.cancel_draft(draft, true, window, cx);
        }
        true
    }

    /// Shows the earlier messages of a comment, or hides them again.
    pub fn toggle_earlier(&mut self, id: u32, cx: &mut Context<Self>) {
        if !self.comments.whole.remove(&id) {
            self.comments.whole.insert(id);
        }
        self.heights_changed();
        cx.notify();
    }

    /// Resolves comment `id` where all of it can be read: what is said in it is seen, though it folds.
    pub(crate) fn be_done_with(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(last) = self.comments.thread(id).and_then(|s| s.thread.messages.last()).map(|m| m.id) {
            self.see_comment(id, last, cx);
        }
        self.resolve_comment(id, cx);
    }

    pub fn resolve_comment(&mut self, id: u32, cx: &mut Context<Self>) {
        self.comments.opened.remove(&id);
        self.comments.folded.remove(&id);
        // What is left of its card stays in view; resolved in the list, the diff stays where it is.
        if !self.comments.away.contains(&id) && self.comment_in_view(id, cx) {
            self.comments.reveal = Some((CardId::Thread(id), Reveal::Nearest));
        }
        self.close_listed(id);
        self.change_comments(move |store| store.resolve(id, None, None).map(|_| None), None, cx);
    }

    pub fn reopen_comment(&mut self, id: u32, cx: &mut Context<Self>) {
        self.comments.opened.remove(&id);
        // Opened in the list it is listed elsewhere then, and stays opened.
        self.comments.follow_listed = self.comments.away.contains(&id).then_some(id);
        self.change_comments(move |store| store.reopen(id).map(|_| None), None, cx);
    }

    /// The first press asks, the second deletes.
    pub fn delete_message(&mut self, thread: u32, message: u32, cx: &mut Context<Self>) {
        if self.comments.confirm_delete != Some((thread, message)) {
            self.comments.confirm_delete = Some((thread, message));
            return cx.notify();
        }
        self.delete_now(thread, message, cx);
    }

    /// Deletes a message; the first one takes the whole comment with it.
    pub(crate) fn delete_now(&mut self, thread: u32, message: u32, cx: &mut Context<Self>) {
        // It may be what the changes since the comments are counted from.
        self.comments.recount = true;
        self.change_comments(move |store| store.delete(thread, message).map(|_| None), None, cx);
    }

    /// Shows `message` of comment `id`: opened, in the whole comparison if it isn't in the
    /// commit shown; in the list if the diff doesn't have it.
    pub fn go_to_message(&mut self, id: u32, message: u32, cx: &mut Context<Self>) {
        self.comments.answer_going = None;
        let Some(s) = self.comments.thread(id) else { return };
        if !self.comments.placed {
            // Once it is known where it is.
            (self.comments.current, self.comments.current_message, self.comments.going) = (Some(id), Some(message), Some((id, message)));
            return cx.notify();
        }
        if self.comments.away.contains(&id) {
            return self.open_here(id, Reveal::Go(message), cx);
        }
        // Among the earlier ones, which the card hides.
        let earlier = s.thread.messages.iter().take(self.comments.first_shown(&s.thread)).any(|m| m.id == message);
        self.select(self.part_shown().clone(), cx);
        if earlier {
            self.comments.whole.insert(id);
        }
        self.comments.set_expanded(id, true);
        (self.comments.current, self.comments.current_message) = (Some(id), Some(message));
        self.comments.held = Some((id, None));
        self.show_card(id, Reveal::Go(message), cx);
        let missing = self.card_top(CardId::Thread(id)).is_none();
        if missing && *self.part_shown() != Selection::All {
            self.select(Selection::All, cx);
            if *self.part_shown() == Selection::All {
                return self.go_to_message(id, message, cx);
            }
        }
        cx.notify();
    }

    /// Shows comment `id`'s card in the diff, as much of it as `how` says: its file isn't hidden or
    /// folded.
    pub(crate) fn show_card(&mut self, id: u32, how: Reveal, cx: &mut Context<Self>) {
        self.comments.reveal = Some((CardId::Thread(id), how));
        let file = self.comments.thread(id).zip(self.shown.doc.as_ref()).and_then(|(s, doc)| file_in(doc, s.thread.side, &s.at.path));
        if let Some(f) = file {
            self.show_hidden(&[f], cx);
            if let Some(doc) = self.shown.doc.as_mut() {
                doc.set_folded(f, false);
                doc.set_card_open(f, true);
            }
        }
        self.rows_changed();
        cx.notify();
    }
}

/// How many of a comment's messages are earlier than what was said last: what the user wrote
/// last and what an agent did, each with the messages right before it by the same side.
pub fn earlier(messages: &[Message]) -> usize {
    let side = |m: &Message| m.agent.is_some();
    let turns = messages.chunk_by(|a, b| side(a) == side(b));
    messages.len() - turns.rev().take(2).map(<[Message]>::len).sum::<usize>()
}

impl Comments {
    /// The card draft `id` is in.
    pub(crate) fn card_of(&self, id: u32) -> Option<CardId> {
        Some(self.draft(id)?.on().thread().map_or(CardId::Draft(id), CardId::Thread))
    }

    /// The lines `thread` is on, for a new comment.
    fn in_place_of(&self, thread: u32) -> Option<NewOn> {
        let s = self.thread(thread)?;
        let (code, source) = (Some(s.code.clone()), Some(s.thread.saved.clone()));
        Some(NewOn { side: s.thread.side, at: s.at.clone(), code, source, uncommitted: s.thread.uncommitted })
    }

    /// Slot and end heights from the cards'.
    pub fn sum_heights(&mut self) {
        let heights = &self.heights;
        let of = |card: &CardId| heights.get(card).copied().unwrap_or(crate::comment_cards::GUESS_H);
        let on = |s: &Slot, side: Side| s.cards.iter().filter(|&&card| self.side(card) == side).map(of).sum();
        let sums: Vec<_> = self.slots.iter().map(|s| (s.cards.iter().map(of).sum(), [on(s, Side::Old), on(s, Side::New)])).collect();
        self.end_h = self.end.iter().map(of).sum();
        for (s, sums) in self.slots.iter_mut().zip(sums) {
            (s.h, s.sides) = sums;
        }
    }
}

/// Whether two drafts are for the same thing.
fn same_target(a: &DraftOn, b: &DraftOn) -> bool {
    match (a, b) {
        (DraftOn::New(a), DraftOn::New(b)) => {
            let lines = |on: &NewOn| if let Some(Place::Lines { start, end, .. }) = on.at.place { Some((start, end)) } else { None };
            a.side == b.side && a.at.path == b.at.path && lines(a).is_some() && lines(a) == lines(b)
        }
        (DraftOn::Reply { thread: a, .. }, DraftOn::Reply { thread: b, .. }) => a == b,
        (DraftOn::Edit { thread: a, message: m, .. }, DraftOn::Edit { thread: b, message: n, .. }) => (a, m) == (b, n),
        _ => false,
    }
}

/// `about` with no file's text in it: that is on disk.
fn lighten(about: &mut About) {
    if let Some(code) = about.on.lines_mut().and_then(|on| on.code.as_mut()) {
        code.text = Arc::from("");
    }
}

/// A file's name ([`stored::name_of`]) and its text.
type Named = (String, Arc<str>);

/// What is kept on disk of what a text is for (its file being read by `capture`), and that file, as
/// far as it is read.
fn target_of(on: &DraftOn, capture: Option<&Capture>) -> Option<(Aim, Option<Named>)> {
    let lines = |on: &NewOn, source: Option<String>| {
        let (path, commit, start, end) = match (&on.code, capture) {
            (Some(c), _) => (c.path.clone(), c.commit.clone(), c.start, c.end),
            (None, Some(c)) => (c.path.clone(), c.commit.clone().unwrap_or_default(), c.start, c.end),
            (None, None) => return None,
        };
        Some(stored::NewOn { side: on.side, path, start, end, commit, uncommitted: on.uncommitted, source })
    };
    let other = |instead: &Option<NewOn>| instead.as_ref().and_then(|on| Some((lines(on, on.source.clone())?, on.file()))).unzip();
    Some(match on {
        DraftOn::New(on) => {
            // Read by its capture, if that is done, though its tab hasn't seen it yet.
            let file = on.file().or_else(|| capture.and_then(Capture::done).flatten().map(|(code, _, name)| (name, code.text)));
            (Aim::New(lines(on, file.as_ref().map(|f| f.0.clone()))?), file)
        }
        DraftOn::Reply { thread, instead } => {
            let (instead, file) = other(instead);
            (Aim::Reply { thread: *thread, instead }, file.flatten())
        }
        DraftOn::Edit { thread, message, was, instead } => {
            let (instead, file) = other(instead);
            (Aim::Edit { thread: *thread, message: *message, was: was.clone(), instead }, file.flatten())
        }
    })
}

/// A text kept on disk, as one closed with Esc (numbered `draft` here).
fn kept_from(r: Record, draft: u32) -> Kept {
    let lines = |on: stored::NewOn| {
        let stored::NewOn { side, path, start, end, commit, uncommitted, source } = on;
        let at = Located { path: path.clone(), place: Some(Place::Lines { start, end, changed: false }), written: Vec::new(), now: Vec::new() };
        NewOn { side, at, code: Some(Code { commit, path, side, start, end, text: Arc::from("") }), source, uncommitted }
    };
    let on = match r.target {
        Aim::New(on) => DraftOn::New(lines(on)),
        Aim::Reply { thread, instead } => DraftOn::Reply { thread, instead: instead.map(lines) },
        Aim::Edit { thread, message, was, instead } => DraftOn::Edit { thread, message, was, instead: instead.map(lines) },
    };
    Kept { draft, key: r.key, about: About { branch: r.branch, on, reviewed: r.reviewed }, text: r.text, capture: None }
}

/// A text kept on disk that no tab shows, and the file it is on, read if it is to be written
/// on ([`file_of`]).
struct Waiting {
    record: Record,
    file: Option<Arc<str>>,
}

/// The file text `r` is on, unless it was put away (read when it is opened again).
fn file_of(drafts: &Drafts, r: &Record) -> Option<Arc<str>> {
    let name = r.target.lines().filter(|_| r.state != stored::State::Kept)?.source.as_ref()?;
    drafts.source(name).ok()
}

/// `on` with the text of the file it is on: whether it can be written on (a new comment's file is
/// kept).
fn with_file(on: &mut DraftOn, file: Option<Arc<str>>) -> bool {
    let there = match (on.lines_mut().and_then(|on| on.code.as_mut()), file) {
        (Some(code), Some(text)) => {
            code.text = text;
            true
        }
        _ => false,
    };
    if !there {
        // Its comment deleted, it is gone too: nothing to be written on instead.
        on.take_instead();
    }
    there || !matches!(on, DraftOn::New(_))
}

/// `save`, of the text kept as `record` while it is saved (in the app's folder `dir`): once
/// saved, it is forgotten; not saved, it is kept as that, with why (also as the app quits).
fn kept_until_saved(
    dir: std::path::PathBuf,
    record: Option<Record>,
    save: impl FnOnce(&Store) -> Result<Option<(u32, u32)>, CommentError> + Send + 'static,
) -> impl FnOnce(&Store) -> Result<Option<(u32, u32)>, CommentError> + Send + 'static {
    move |store| {
        let saved = save(store);
        let Some(mut r) = record else { return saved };
        let key = r.key;
        match &saved {
            Ok(_) => crate::drafts::remove_in(dir, key),
            Err(e) => {
                // Changed meanwhile: saved again, it replaces what it says now.
                if let (CommentError::Changed(now), Aim::Edit { was, .. }) = (e, &mut r.target) {
                    was.clone_from(now);
                }
                let why = match e {
                    CommentError::Changed(now) => format!("changed meanwhile to “{}”", now.lines().next().unwrap_or_default()),
                    e => e.to_string(),
                };
                (r.state, r.time) = (stored::State::Failed(why), dv_core::comments::now());
                crate::drafts::put_in(dir, r, Vec::new());
            }
        }
        crate::drafts::end_send(key);
        saved
    }
}

/// Adds the user's comment `text` on `code`.
fn add(store: &Store, branch: &str, code: &Code, uncommitted: bool, text: &str, reviewed: Option<Reviewed>) -> Result<Thread, CommentError> {
    let Code { commit, path, side, start, end, text: content } = code;
    store.add_on(&NewThread { branch, commit, uncommitted, path, side: *side, start: *start, end: *end, text, content: content.as_bytes() }, reviewed)
}

/// A new comment's file: read for what its lines are followed from.
struct Capture {
    repo: Repo,
    rev: Option<String>,
    path: String,
    /// The commit reviewed, if any.
    commit: Option<String>,
    side: Side,
    start: u32,
    end: u32,
    /// Of a file of the working tree.
    in_diff: Option<InDiff>,
    /// The text of the comment ([`crate::drafts`]), and the app's folder it is kept in.
    key: u64,
    state_dir: std::path::PathBuf,
    /// What [`Capture::read`] found: the file is read once, for all that want it.
    read: std::sync::OnceLock<Option<Captured>>,
}

/// A file of the working tree as the diff shows it.
struct InDiff {
    file: AsShown,
    /// The comment's lines (1-based number and text).
    lines: Vec<(usize, String)>,
    old_path: Option<String>,
    old_rev: Option<String>,
}

/// The code a comment is on, whether its file differs from what the diff shows, and the name
/// of a copy of the file ([`stored::name_of`]).
type Captured = (Code, bool, String);

impl Capture {
    /// The code the comment is on, and whether the file differs from what the diff shows:
    /// changed or gone since it was read, the comment is on what was. Read once; one asking
    /// while it is read waits for it.
    fn read(&self) -> Option<Captured> {
        let read = || {
            let read = self.read_now();
            let file = read.as_ref().map(|(code, _, name)| (name.clone(), code.text.clone()));
            crate::drafts::end_read(self.state_dir.clone(), self.key, file);
            read
        };
        self.read.get_or_init(read).clone()
    }

    /// What was read, once it has been.
    fn done(&self) -> Option<Option<Captured>> {
        self.read.get().cloned()
    }

    fn read_now(&self) -> Option<Captured> {
        let text = |rev: Option<&str>, path: &str| {
            match self.repo.read_file(rev, path).ok()? {
                Some(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
                None => follow::submodule(&self.repo, rev, path),
            }
        };
        let now = text(self.rev.as_deref(), &self.path);
        let (text, differs) = match (now, &self.in_diff) {
            (Some(now), None) => (now, false),
            (Some(now), Some(d)) if has_lines(&now, &d.lines) => (now, false),
            (_, Some(d)) => {
                let old = d.old_path.as_deref().and_then(|p| text(Some(d.old_rev.as_deref()?), p)).unwrap_or_default();
                (d.file.over(&old), true)
            }
            (None, None) => return None,
        };
        let commit = self.commit.clone().unwrap_or_default();
        let name = stored::name_of(&text);
        Some((Code { commit, path: self.path.clone(), side: self.side, start: self.start, end: self.end, text: text.into() }, differs, name))
    }
}

/// Whether `text` has each of `lines` (1-based number and text) at its number.
fn has_lines(text: &str, lines: &[(usize, String)]) -> bool {
    let text: Vec<&str> = text.lines().collect();
    lines.iter().all(|(no, l)| text.get(no - 1).is_some_and(|t| t.trim_end_matches('\r') == l.trim_end_matches('\r')))
}

/// What comments are read for.
struct ReadFor {
    at: Versions,
    branch: String,
    /// Where the branch was begun from.
    base: Option<String>,
}

/// What was read of comments: where they are kept, what was found, and the texts kept for the branch
/// with those of them that were saved.
type Came = (Arc<Store>, Found, Vec<Waiting>, HashSet<u64>);

struct Found {
    shown: Vec<Shown>,
    /// Where the drafts are, and whether they are on one of the range's own commits.
    drafts: Vec<(u32, Located, bool)>,
    /// Every comment of the repository.
    all: HashSet<u32>,
    others: Vec<Thread>,
}

/// The branch reviewed as it is now.
struct Latest {
    /// None: the working tree.
    rev: Option<String>,
    /// Its last commit, if it is a local one.
    commit: Option<String>,
}

/// The comments of `branch` (or on one of its `own` commits), and where they and `drafts`
/// are in `at`; `latest`: the branch as it is now.
fn read(store: &Store, repo: &Repo, branch: &str, own: &HashSet<String>, base: Option<&str>, drafts: &[(u32, Code)], (at, latest): (&Versions, &Latest)) -> Result<Found, CommentError> {
    let repo = &repo.for_one_read();
    let mut threads = store.threads()?;
    let all = threads.iter().map(|t| t.id).collect();
    let others = threads.extract_if(.., |t| !t.is_about(branch, own)).collect();
    let mut code = threads.iter().map(|t| Code::of(store, t)).collect::<Result<Vec<_>, _>>()?;
    code.extend(drafts.iter().map(|(_, c)| c.clone()));
    let resolved: Vec<String> = threads.iter().filter(|t| !t.is_open()).map(|t| t.commit.clone()).collect();
    let (found, behind) = std::thread::scope(|s| {
        let behind = s.spawn(|| base.map(|b| follow::behind(repo, &resolved, b)).unwrap_or_default());
        (follow::locate(repo, &code, at), behind.join().expect("git thread panicked"))
    });
    let mut found = found?;
    let found_drafts = found.split_off(threads.len());
    let drafts = drafts.iter().zip(found_drafts).map(|((id, c), at)| (*id, at, own.contains(&c.commit))).collect();
    // Not in what is shown, which may be older than them.
    let missing: Vec<usize> = (0..threads.len()).filter(|&i| found[i].place.is_none() && threads[i].side == Side::New).collect();
    let deleted: HashSet<usize> = if latest.rev == at.new || missing.is_empty() {
        missing.into_iter().collect()
    } else {
        // They were looked for in the last commit already, if that is what is shown.
        let known = (latest.rev.is_none() && latest.commit == at.new).then(|| missing.iter().map(|&i| found[i].clone()).collect());
        // It is only what they are called: not known, they aren't.
        let gone = follow::gone(repo, &missing.iter().map(|&i| code[i].clone()).collect::<Vec<_>>(), latest.rev.as_deref(), known).unwrap_or_else(|_| vec![false; missing.len()]);
        missing.into_iter().zip(gone).filter(|&(_, gone)| gone).map(|(i, _)| i).collect()
    };
    let shown = threads
        .into_iter()
        .zip(found)
        .zip(code)
        .enumerate()
        .map(|(i, ((thread, at), code))| Shown { past: !thread.is_open() && behind.contains(&thread.commit), deleted: deleted.contains(&i), thread, at, code })
        .collect();
    Ok(Found { shown, drafts, all, others })
}

/// Whether a comment can be on a line of this kind.
pub fn takes_comments(kind: LineKind) -> bool {
    kind != LineKind::NoNewline
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(path: &str) -> RepositoryId {
        RepositoryId::of(Path::new(path))
    }

    #[test]
    fn quitting_waits_for_a_write_only_so_long() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let h = held.clone();
        let w = super::Write::new(named("/r"), move || {
            wait.recv_timeout(std::time::Duration::from_secs(10)).ok();
            h.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        let start = std::time::Instant::now();
        // These alone: a test's of the app's own are left to it.
        super::finish(|r| *r == named("/r"), std::time::Duration::from_millis(100));
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
        go.send(()).unwrap();
        // Made all the same once it can be.
        w.run();
        assert!(!held.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// One stuck (another program writing to its comments) doesn't keep another repository's
    /// from being made.
    #[test]
    fn a_write_stuck_at_quit_doesnt_hold_up_another_repositorys() {
        use std::sync::mpsc::channel;
        let (go, wait) = channel::<()>();
        let (ready, started) = channel::<()>();
        let stuck = super::Write::new(named("/a"), move || {
            ready.send(()).ok();
            wait.recv_timeout(std::time::Duration::from_secs(10)).ok();
        });
        let busy = std::thread::spawn({
            let stuck = stuck.clone();
            move || stuck.run()
        });
        started.recv().unwrap();
        let (done, made) = channel::<&str>();
        let (one, two) = (done.clone(), done.clone());
        let after = super::Write::new(named("/a"), move || one.send("a, after").unwrap());
        let _other = super::Write::new(named("/b"), move || two.send("b").unwrap());
        super::finish(|r| [named("/a"), named("/b")].contains(r), std::time::Duration::from_millis(250));
        assert_eq!(made.try_recv(), Ok("b"));
        go.send(()).ok();
        busy.join().unwrap();
        // One of the same repository waits its turn.
        after.run();
        assert_eq!(made.try_recv(), Ok("a, after"));
    }

    #[test]
    fn a_file_is_put_together_again_from_its_diff() {
        let rebuilt = |old: &str, patch: &str| {
            let head = "diff --git a/f b/f\n--- a/f\n+++ b/f\n";
            let doc = DiffDocument::new(dv_core::parse::parse(format!("{head}{patch}").as_bytes()).unwrap());
            AsShown::of(&doc, 0).over(old)
        };
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n";
        assert_eq!(rebuilt(old, "@@ -2,1 +2,2 @@\n-2\n+two\n+2.5\n@@ -7,1 +7,0 @@\n-7\n"), "1\ntwo\n2.5\n3\n4\n5\n6\n8\n");
        assert_eq!(rebuilt(old, "@@ -0,0 +1,1 @@\n+0\n"), "0\n1\n2\n3\n4\n5\n6\n7\n8\n", "added at the top");
        assert_eq!(rebuilt(old, "@@ -8,1 +8,2 @@\n 8\n+9\n"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        assert_eq!(rebuilt("", "@@ -0,0 +1,2 @@\n+a\n+b\n"), "a\nb\n", "a new file");
        assert_eq!(rebuilt("1\n", "@@ -5,1 +5,1 @@\n-5\n+five\n"), "1\n\n\n\nfive\n", "another old side: the line numbers hold");
    }
}

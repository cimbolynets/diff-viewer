//! A review: one comparison of one feature (a worktree, or a branch without one), shown
//! in a tab.

use crate::actions::*;
use crate::assets::icon;
use crate::diff_pane;
use crate::entrance::Arrival;
use crate::file_tab::FileRef;
use crate::hold::{Anchor, On, Why};
use crate::palette::{Mode, Palette, PaletteEvent};
use crate::part::Part;
use crate::searching::{Place, Searching, What};
use crate::shown::{Aside, ShownDiff, Source};
use crate::previews::Previewed;
use crate::side_panel::{TreeAt, TreePlace};
use crate::glass::Glass;
use crate::theme::*;
use crate::vlist::{At, Layout, Scroll, Wanted};
use dv_core::carried::Carried;
use dv_core::compare::{Comparison, Loc, Preset, Subject};
use dv_core::model::Diff;
use dv_core::since_viewed::Marked;
use dv_core::repo::{self, RepoInfo};
use dv_core::search::{SearchOptions, SearchResult, literal, matcher};
use dv_core::tree::FileTree;
use dv_core::doc::{Layout as DocLayout, NO_ROW, ReadAt};
use dv_core::highlight::Work;
use crate::commits_view::{CommitsState, Panel, Selection};
use dv_core::{DiffDocument, DiffSpec, Match, Repo, RowKind, Target};
use crate::persist::{Folders, TabSpec, TabTitle};
use crate::selection::SelSide;
use crate::workspace::FeatureKey;
use futures::FutureExt;
use gpui::{
    AnyView, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, SharedString, Styled, Subscription, Window, div, point, prelude::FluentBuilder, px,
};
use gpui_component::Icon;
use gpui_component::input::{InputEvent, InputState};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Matches a search stops at: no one steps through more, and one letter can be everywhere.
pub const MAX_MATCHES: usize = 100_000;

/// Lines highlighted while a document loads, so that its first screen shows in color.
pub const FIRST_SCREEN_LINES: u32 = 150;
/// And of the files that changed, before a later read is shown.
const CHANGED_LINES: u32 = 4_000;
/// What is read again as files change can fail once or twice, in the middle of what git does. The user is
/// told of the failure that makes it this many in a row: what they see may be old.
const FAILS: usize = 3;

/// What a context menu was opened on (paths are relative to the repository).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    /// A changed file, and the line of the new file (or the deleted one) under the pointer; of
    /// the diff with this serial.
    File { path: String, file: usize, line: Option<u32>, serial: u64 },
    /// A folder in the file tree.
    Dir { path: String },
    /// A file of the version beside which the explorer is.
    Listed { path: String },
    /// A commit in the list, by its sha.
    Commit(Arc<str>),
    /// A comment in the list, and the message of it under the pointer, if one is.
    Comment { id: u32, message: Option<u32> },
}

pub enum ReviewEvent {
    /// The repository was read: project, branch and comparison are known. `first`: the
    /// tab's first read (opening it adds its repository to the workspace). `read`: its diff is
    /// read from now on, not since before.
    Loaded { first: bool, read: bool },
    ComparisonChanged,
    Fetched,
    /// One-file or split mode changed (the title bar shows them).
    LayoutChanged,
    /// Folders of the file tree were closed or opened by hand.
    FoldersChanged,
    /// The comparison's diff was loaded (or failed to).
    DiffLoaded,
    /// The tab's Close button (in the error panel).
    CloseRequested,
    /// Show a whole file in the temporary tab, or in one that stays, at a line.
    /// `preview`: as it reads or by its lines, if not as files are shown anyway.
    OpenFile { file: FileRef, line: Option<u32>, keep: bool, preview: Option<bool> },
    /// Show a comparison in a tab of its own.
    Compare(DiffSpec),
    /// Show a list of places in a tab, beside the first of them.
    Locations { name: crate::navigation::Name, list: crate::navigation::Locations },
    /// A definition or a hit selected in the side panel.
    Go { to: crate::navigation::Spot, rev: Option<String>, beside: bool },
    /// The user goes somewhere else in what this tab shows, from there.
    Jump(Option<crate::history::Look>),
    /// The keys are done with a field of its panel, which shows beside another tab.
    KeysBack,
    /// Show the file of this tab as it is in another revision.
    Revision(FileRef),
    Settings(crate::settings::Section),
}

pub enum LoadState {
    Loading,
    Ready,
    Failed(SharedString),
}

#[derive(Clone)]
pub enum FetchState {
    Idle,
    /// Fetching that remote.
    Running,
    /// Why, and when.
    Failed(SharedString, SystemTime),
}

pub struct Review {
    /// The diff on screen.
    pub shown: ShownDiff,
    /// Diffs shown so far: each has another number ([`ShownDiff::serial`]).
    pub(crate) serials: u64,
    /// The directory the review was opened in.
    pub repo: Repo,
    branch_override: Option<String>,
    /// The diff the tab showed last session, loaded first on start.
    last_spec: Option<DiffSpec>,
    /// The diff being loaded or shown (the comparison's, not a single commit's).
    pub loaded_spec: Option<DiffSpec>,
    /// Repository of the saved title, until the repository is read.
    pub title_repo: Option<PathBuf>,
    /// Comparison asked for when the tab was opened, applied once the repository is read.
    pub(crate) initial: Option<Comparison>,
    /// File (and line) to show once the diff is loaded.
    pub(crate) pending_target: Option<(String, Option<u32>)>,
    /// The pending target was asked for without a comparison: not in this one, it is looked
    /// for in the default one.
    pub(crate) pending_default: bool,
    started: bool,
    sidebar: AnyView,
    /// One file at a time instead of all files in one scroll.
    pub one_file: bool,
    /// Old and new side by side.
    pub split: bool,
    pub ruler: crate::ruler::Ruler,
    /// A short message in the status bar (e.g. the editor failed to start).
    pub notice: Option<SharedString>,
    /// The notice says something was done, not that something went wrong.
    pub notice_done: bool,
    /// What is going on that shows nowhere else, each with its number.
    under_way: Vec<(u64, SharedString)>,
    begun: u64,
    /// Notices said so far: each new one rises into view.
    notice_count: u64,
    /// The notice going away, as it was (what it said, whether done, its count): it sinks out
    /// of view.
    notice_leaving: Option<(SharedString, bool, u64)>,
    pub project: SharedString,
    pub branch: SharedString,
    pub info: Option<RepoInfo>,
    pub subject: Option<Subject>,
    pub cmp: Comparison,
    /// Whether uncommitted files are wanted, as last set: a comparison has them wherever it can.
    pub(crate) wants_wip: bool,
    /// Refs given on the command line, used instead of a preset.
    pub explicit: Option<DiffSpec>,
    /// Uncommitted files in the worktree.
    pub dirty: usize,
    /// What of the worktree isn't its: ignored, or another repository.
    pub(crate) left_out: std::sync::Arc<HashSet<PathBuf>>,
    /// It was read again as files changed: when that fails, nothing is said, unless it goes on.
    pub(crate) quietly: bool,
    /// How often it failed since it last didn't.
    failed: usize,
    /// What the diff shown was read from, if that is known: while it is the same, there is nothing to
    /// read again.
    state_read: Option<repo::State>,
    /// What it is to be read from next.
    state_next: Option<repo::State>,
    /// Short sha of the merge base of the current comparison.
    pub merge_base: Option<SharedString>,
    pub fetch: FetchState,
    /// When each remote was last fetched, the latest known ([`repo::fetch_times`], and the
    /// fetches made here).
    pub(crate) fetch_times: HashMap<String, SystemTime>,
    pub compare_open: bool,
    pub state: LoadState,
    /// The first diff came, and the repository: they fade in.
    pub doc_came: Arrival,
    pub repo_came: Arrival,
    /// Files or commits in the side panel.
    pub panel: Panel,
    pub commits: CommitsState,
    pub comments: crate::comments::Comments,
    /// What the user picked in the commits panel, and what the diff shows (they differ
    /// while a commit loads).
    pub selection: Selection,
    /// The whole comparison while a part of it is shown.
    pub aside: Option<Aside>,
    pub select_generation: u64,
    /// Search in the Commits tab: the selected commit or all of them.
    pub commit_scope: crate::commit_search::CommitScope,
    pub all_hits: Option<crate::commit_search::AllHits>,
    pub hits_generation: u64,
    /// [`Review::hits_generation`], as a search of all commits running in the background sees it.
    pub hits_live: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Every commit's patch (oldest first) in that range.
    pub patches: Option<(crate::commit_search::Range, crate::commit_search::Patches)>,
    /// The patches being read for the search, and of which range.
    pub patches_loading: Option<(crate::commit_search::Range, crate::commit_search::PatchRead)>,
    /// Match to show once the commit being loaded, whose document it is in, is shown.
    pub pending_match: Option<(Selection, Match)>,
    /// The branches whose comments go with refs compared that don't say: with commits gone to from one.
    pub(crate) comments_of: Vec<(DiffSpec, String)>,
    pub leads: crate::mentions::Leads,
    pub(crate) named: crate::mentions::Commits,
    /// The comments with answers not seen yet ([`crate::unseen`]), and how far each is seen.
    pub unseen: HashMap<u32, u32>,
    /// Bumped when `unseen` changes.
    pub unseen_serial: u64,
    /// The answers on screen, by comment and message, each with the token of its wait to be seen.
    pub seeing: HashMap<(u32, u32), u64>,
    pub seeing_token: u64,
    /// Answers just seen, by comment and message, with when they were: their marks fade out.
    pub fading: HashMap<(u32, u32), std::time::Instant>,
    /// Bumped whenever highlighting restarts: an older job stops taking work.
    pub(crate) hl_job: u64,
    /// The folders of the tree that the reader closed.
    pub collapsed_dirs: HashSet<String>,
    /// Those whose files are all viewed, which are closed too, but for the ones opened again: by
    /// what the marks are of ([`Review::viewed_key`]).
    pub(crate) viewed_dirs: HashSet<String>,
    pub(crate) opened_dirs: HashMap<String, HashSet<String>>,
    /// While paths are looked for, the ones closed among those found.
    pub(crate) found_closed: HashSet<String>,
    pub search_input: Entity<InputState>,
    pub filter_input: Entity<InputState>,
    /// Searches the comments' list.
    pub comments_input: Entity<InputState>,
    /// Which files are shown.
    pub filter: crate::file_filter::FileFilter,
    /// The menu under the funnel is open; where the funnel was last drawn.
    pub filter_open: bool,
    pub(crate) filter_button: crate::ui::Bounds,
    pub query: String,
    pub search_opts: SearchOptions,
    pub search: SearchResult,
    pub search_error: bool,
    pub current_match: Option<usize>,
    /// The search goes on: nothing is found yet.
    pub searching: Option<Searching>,
    /// Side panel rows while searching: a header per file, then its matches.
    pub results_layout: Layout,
    /// Row of each file header in the results list.
    pub result_headers: Vec<u32>,
    pub diff_scroll: ScrollHandle,
    pub preset_scroll: ScrollHandle,
    /// The preset in use when they were scrolled by hand.
    pub presets_scrolled: std::cell::Cell<Option<usize>>,
    /// Trackpad input for the diff and the side list, shown in step with frames.
    pub wheel_input: crate::smooth::Smooth,
    pub side_wheel_input: crate::smooth::Smooth,
    pub(crate) compare_wheel_input: crate::smooth::Smooth,
    pub(crate) compare_scroll: gpui::ScrollHandle,
    /// Word wrap and sizes the layouts were last made for (from settings).
    laid_out_for: Option<(bool, crate::theme::Metrics)>,
    /// Another tab is shown: what changes the layout of every tab waits for this one to be
    /// shown again ([`Review::come_into_sight`]).
    pub(crate) hidden: bool,
    /// Its list is shown all the same, beside a file's tab.
    pub(crate) listed_aside: bool,
    /// Under what the window shows over its tab (the settings, say): its answers aren't seen.
    pub(crate) covered: bool,
    /// Closed: a comment it was saving that can't be is the window's to tell of.
    pub(crate) closed: bool,
    /// The ⌘F bar.
    pub find: Option<crate::find::Find>,
    /// Picking a base or target ref.
    pub ref_picker: Option<crate::ref_picker::RefPicker>,
    /// What a file's tab goes through, the pop-up to choose one of them, and what it is under.
    pub revisions: Option<crate::revisions::Followed>,
    pub revision_picker: Option<crate::revision_picker::RevisionPicker>,
    pub(crate) revision_chip: crate::ui::Bounds,
    /// Where the comparison's options are, for what they open to be under them.
    pub(crate) compare_options_at: crate::ui::Bounds,
    /// Where that was as the compare window opened, in a window so wide.
    pub(crate) compare_at: std::cell::Cell<Option<(gpui::Pixels, gpui::Bounds<gpui::Pixels>)>>,
    /// Those of the buttons that pick the base and the target.
    pub(crate) ref_chips: [crate::ui::Bounds; 2],
    pub(crate) ref_fields: [crate::ui::Bounds; 2],
    /// Settings that shape scrolling and the layout (copied from the global on change).
    pub wrap: bool,
    pub smooth: bool,
    /// Where in a horizontal scrollbar's thumb its drag took it.
    pub hgrab: f32,
    /// Where the pointer was during the selecting drag (window coordinates).
    pub sel_pointer: gpui::Point<gpui::Pixels>,
    /// File paths in the headers drawn this frame (to find the character under the pointer).
    pub header_text: std::cell::RefCell<Vec<crate::selection::HeaderText>>,
    /// Beside the diff, and the diff.
    pub side: Entity<Part>,
    pub pane: Entity<Part>,
    /// The current file as the first was last drawn, and where the diff was scrolled to as that was.
    side_drawn: Option<usize>,
    pane_drawn: Option<f32>,
    /// The lines in it, as they were shaped.
    pub(crate) lines_held: crate::code_line::Held,
    /// How far what the diff brought has faded in.
    doc_shows: f32,
    /// Around a file gone to, in this frame.
    pub flash_drawn: Option<crate::cards::Line>,
    /// The cards in view.
    pub cards: crate::cards::Cards,
    /// The row the pointer was on as the diff was last drawn.
    pub pointed: std::cell::Cell<Option<usize>>,
    /// What a context menu acts on: set by the right-click that opens it.
    pub menu_target: Option<MenuTarget>,
    /// The name it was opened on.
    pub menu_name: Option<crate::navigation::Name>,
    /// The line of the diff it was opened on (and the side), if it takes comments.
    pub menu_row: Option<(usize, SelSide)>,
    /// Width of the diff's scroll area at the last render, and the width the rows were
    /// last wrapped for.
    pub area_w: f32,
    /// The side panel's list, but for the tree of the diff's files: that has its own, and is where
    /// it was left after another list.
    pub side_scroll: Scroll,
    pub(crate) tree_scroll: Scroll,
    pub diff_focus: FocusHandle,
    pub palette: Option<Entity<Palette>>,
    /// The diff the open palette was opened on, once another took its place (by the serial it
    /// had): its files are found again by their paths.
    palette_diff: Option<(u64, std::sync::Arc<dv_core::model::Diff>)>,
    /// The tab whose place this one took, which it looks like until it has come.
    pub in_place_of: Option<Entity<Review>>,
    /// What its diff's room was measured in, with all there that takes some of it.
    measured_in: Option<Around>,
    /// The room the diff is laid out for.
    fits: Option<(gpui::Size<gpui::Pixels>, crate::theme::Metrics)>,
    /// Changes whenever the search's or the find bar's matches do.
    pub results_serial: u64,
    /// The app was in the background since this tab was last read: read it again when shown.
    pub stale: bool,
    /// A refresh came while a commit was shown: "All changes" reads again when shown.
    pub refresh_all: bool,
    /// The whole file this tab shows, instead of a comparison.
    pub file: Option<FileRef>,
    /// The tab a file was opened from: shown again when this one closes.
    pub opener: Option<gpui::WeakEntity<Review>>,
    /// A file gone to from a list in another's side panel: that list shows beside it.
    pub has_panel: bool,
    /// The files beside it otherwise.
    pub explorer: Option<crate::explorer::Beside>,
    /// A file's tab that the next file gone to takes, until it is kept.
    pub temporary: bool,
    /// The file whose list shows beside this one: it was in this tab before, and may be in none now.
    pub lists: Option<Entity<Review>>,
    pub nav: crate::navigation::Navigation,
    pub finder: crate::found::Finder,
    /// Where to go back to once it is there.
    pub pending_look: Option<crate::history::Look>,
    /// Where its tree is to be, once that is there.
    pub(crate) pending_tree: Option<TreeAt>,
    /// The filter was cleared without a window: the input still shows the old text.
    pub(crate) filter_input_stale: bool,
    pub(crate) generation: u64,
    /// Bumped with each read of the repository: an older one that ends later is dropped.
    pub(crate) repo_reads: u64,
    /// The repository is being read.
    reading_repo: bool,
    /// It was read before: a file is read again if it changed since.
    read_before: bool,
    /// The same for refreshes of the diff shown.
    pub(crate) diff_reads: u64,
    /// The latest of them is on its way.
    pub(crate) diff_reading: bool,
    /// Bumped by each read of the commits: only the latest counts.
    pub(crate) commit_reads: u64,
    pub(crate) commits_reading: bool,
    /// Read the diff again once it is loaded: it was asked for meanwhile.
    read_again: bool,
    /// What the comparison on its way is between, once that is known: its commits and comments
    /// are read beside its diff.
    pub(crate) coming: Option<Between>,
    /// The Markdown files shown as they read.
    pub(crate) previews: crate::previews::Previews,
    /// Tells where characters are, for what is under the pointer.
    pub(crate) text_system: Option<std::rc::Rc<gpui::WindowTextSystem>>,
    /// A whole file's tab is reading it.
    pub(crate) reading_file: bool,
    /// The branch a working tree read found checked out that the repository was read again
    /// for ([`Review::catch_up_checkout`]).
    caught_up_to: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// A file, whatever its name is by now ([`dv_core::marks::which`]).
pub(crate) type Which = (bool, String);

/// The commits that the sides of a comparison are.
#[derive(Clone)]
pub(crate) struct Between {
    /// Its merge base, if it starts from one.
    merge_base: Option<String>,
    old_side: String,
    /// `None`: the working tree.
    pub new_side: Option<String>,
    /// The base and the target, or the last commit under the working tree.
    pub ends: (String, String),
    /// What the working tree was on as it was read: another branch can be checked out by then,
    /// the repository not read again yet. `None`: a revision's, or not known.
    pub checkout: Option<dv_core::repo::Head>,
}

/// A comparison's diff, and the commits its sides were then.
pub(crate) struct Read {
    pub doc: DiffDocument,
    pub previewed: Previewed,
    pub between: Between,
    /// What became of what was read before it.
    pub carried: Option<Box<Carried>>,
    #[cfg_attr(not(feature = "bench"), allow(dead_code))]
    timings: dv_core::doc::LoadTimings,
}

/// What a diff is read with, besides what it compares.
#[derive(Default)]
pub(crate) struct Reading<'a> {
    /// What was read of it before.
    pub then: Option<&'a Diff>,
    /// The files marked viewed, for what is new in them.
    pub marked: Option<&'a Marked>,
    /// Reads the files shown as they read.
    pub previews: Option<crate::previews::Reader>,
    /// Where it was read: what is highlighted first.
    pub at: Option<ReadAt>,
    /// Its sides are shown side by side.
    pub split: bool,
}

impl Between {
    /// Short sha of its merge base.
    fn merge_base_shown(&self) -> Option<SharedString> {
        self.merge_base.as_deref().map(|s| dv_core::commits::short(s).to_owned().into())
    }

    /// What it was read from, as `spec`, the comparison, or a part of that ([`Source::from`]).
    pub(crate) fn source(&self, spec: Option<DiffSpec>, from: Option<String>) -> Source {
        let old = Some(self.old_side.clone());
        Source { spec, file: None, from: from.or_else(|| old.clone()), old, new: self.new_side.clone(), tip: Some(self.ends.1.clone()), checkout: self.checkout.clone() }
    }

    pub(crate) fn versions(&self) -> dv_core::follow::Versions {
        dv_core::follow::Versions { old: Some(self.old_side.clone()), new: self.new_side.clone() }
    }

    /// Where its files are read from.
    pub(crate) fn sides(&self) -> crate::previews::Sides {
        crate::previews::Sides { old: Some(self.old_side.clone()), new: self.new_side.clone(), whole: false }
    }
}

/// A document as it was loaded, and what the new sides of its files are read through.
type Loaded<T> = (DiffDocument, T, Option<dv_core::snapshot::Texts>);

/// Loads a document with `load`, while git gets ready to read its files' new sides at `rev` (none:
/// on disk).
fn load_with_texts<T, E>(repo: &Repo, rev: Option<&str>, load: impl FnOnce() -> Result<(DiffDocument, T), E>) -> Result<Loaded<T>, E> {
    std::thread::scope(|s| {
        let texts = s.spawn(|| dv_core::snapshot::Texts::open(repo, rev).ok());
        let loaded = load();
        let texts = texts.join().expect("git thread panicked");
        loaded.map(|(doc, t)| (doc, t, texts))
    })
}

/// Loads a document with `load`, its first screen highlighted: each hunk from where it is in its
/// file's new side at `rev`. `beside` reads what else there is of the diff at the same time.
pub(crate) fn load_with_head<T, B: Send, E>(
    repo: &Repo,
    (rev, split): (Option<&str>, bool),
    load: impl FnOnce() -> Result<(DiffDocument, T), E>,
    beside: impl FnOnce(&Diff) -> B + Send,
) -> Result<(DiffDocument, B), E> {
    let (mut doc, _, texts) = load_with_texts(repo, rev, load)?;
    doc.set_layout(if split { DocLayout::Split } else { DocLayout::Unified });
    let (_, beside) = make_ready(repo, rev, &mut doc, texts, (None, None), beside);
    Ok((doc, beside))
}

/// Highlights what is seen first of `doc`, read at `rev`: where it was read `at`, or the files that
/// changed since it was `then`, with what became of the others.
fn make_ready<B: Send>(
    repo: &Repo,
    rev: Option<&str>,
    doc: &mut DiffDocument,
    mut texts: Option<dv_core::snapshot::Texts>,
    (then, at): (Option<&Diff>, Option<&ReadAt>),
    beside: impl FnOnce(&Diff) -> B + Send,
) -> (Option<Box<Carried>>, B) {
    let diff = doc.diff.clone();
    std::thread::scope(|s| {
        let beside = s.spawn(move || beside(&diff));
        let read = |paths: &[&str]| texts.as_mut().map(|t| t.read(paths)).unwrap_or_default();
        let carried = then.map(|then| Box::new(Carried::between(then, &doc.diff)));
        match (&carried, at) {
            (Some(c), _) => doc.highlight_first_of(|f| !c.is_same(f), CHANGED_LINES, read),
            (None, Some(at)) => doc.highlight_from(at, FIRST_SCREEN_LINES, read),
            (None, None) => doc.highlight_head_in(FIRST_SCREEN_LINES, read),
        }
        // Untracked binary files are told apart in the working tree.
        let untracked = rev.is_none() && doc.diff.files.iter().any(|f| f.binary && f.index.is_none());
        let tree = untracked.then(|| repo.toplevel().ok()).flatten();
        doc.find_changes(tree.as_deref());
        (carried, beside.join().expect("reading thread panicked"))
    })
}

/// A comparison's refs, read once: they can move while it is read. (Git says what is wrong with
/// others.)
#[derive(Clone)]
struct Refs {
    /// The comparison of these.
    spec: DiffSpec,
    /// The base, and the target or the last commit under the working tree.
    ends: (Option<String>, Option<String>),
}

impl Refs {
    /// Those of `spec`; what else git is to say of `repo` for its diff is asked for meanwhile.
    fn read(repo: &Repo, spec: &DiffSpec) -> Refs {
        let commit = |rev: &str| repo::resolve(repo, rev).ok().flatten();
        let target = match &spec.target {
            Target::Rev(t) => t,
            Target::WorkingTree => "HEAD",
        };
        let ends = std::thread::scope(|s| {
            let base = s.spawn(|| commit(&spec.base));
            s.spawn(|| repo.ask_settings());
            let target = commit(target);
            (base.join().expect("git thread panicked"), target)
        });
        let mut spec = spec.clone();
        if let (Some(b), Some(t)) = &ends {
            spec.base = b.clone();
            if let Target::Rev(rev) = &mut spec.target {
                *rev = t.clone();
            }
        }
        Refs { spec, ends }
    }

    /// `None`: the working tree.
    fn new_side(&self) -> Option<&str> {
        if let Target::Rev(t) = &self.spec.target { Some(t) } else { None }
    }

    fn between(&self, repo: &Repo) -> Between {
        let (merge_base, on) = std::thread::scope(|s| {
            // What the working tree is on: another branch can be checked out by now.
            let on = self.new_side().is_none().then(|| s.spawn(|| repo::worked_on(repo).ok()));
            (merge_base(repo, &self.spec), on.and_then(|on| on.join().expect("git thread panicked")))
        });
        let (base, target) = self.ends.clone();
        let checkout = on.map(|symref| repo::head_from(symref, target.clone()));
        let ends = (base.unwrap_or_else(|| self.spec.base.clone()), target.unwrap_or_default());
        Between { old_side: merge_base.clone().unwrap_or_else(|| ends.0.clone()), merge_base, new_side: self.new_side().map(str::to_owned), ends, checkout }
    }

    fn load(&self, repo: &Repo, marked: Option<&Marked>) -> Result<Loaded<dv_core::doc::LoadTimings>, dv_core::doc::LoadError> {
        load_with_texts(repo, self.new_side(), || DiffDocument::load_since(repo, &self.spec, marked))
    }
}

impl Read {
    fn of(repo: &Repo, (mut doc, timings, texts): Loaded<dv_core::doc::LoadTimings>, between: Between, with: Reading) -> Read {
        doc.set_layout(if with.split { DocLayout::Split } else { DocLayout::Unified });
        let previews = with.previews;
        let previewed = |diff: &Diff| previews.map(|p| p.read(repo, diff, &between.sides())).unwrap_or_default();
        let (carried, previewed) = make_ready(repo, between.new_side.as_deref(), &mut doc, texts, (with.then, with.at.as_ref()), previewed);
        Read { doc, previewed, between, carried, timings }
    }
}

/// Reads `spec`'s diff.
pub(crate) fn read_diff(repo: &Repo, spec: &DiffSpec, with: Reading) -> Result<Read, dv_core::doc::LoadError> {
    let repo = &repo.for_one_read();
    let refs = Refs::read(repo, spec);
    let (loaded, between) = std::thread::scope(|s| {
        let between = s.spawn(|| refs.between(repo));
        (refs.load(repo, with.marked), between.join().expect("git thread panicked"))
    });
    Ok(Read::of(repo, loaded?, between, with))
}

/// What went wrong, in git's words.
fn reason(e: dv_core::GitError) -> String {
    match e {
        dv_core::GitError::Failed { stderr, .. } => stderr,
        other => other.to_string(),
    }
}

fn load_reason(e: dv_core::doc::LoadError) -> String {
    match e {
        dv_core::doc::LoadError::Git(e) => reason(e),
        other => other.to_string(),
    }
}

/// Whether `rev` is what is checked out where `subject` is reviewed: uncommitted files there are its own.
fn is_here(rev: &str, info: &RepoInfo, subject: &Subject) -> bool {
    subject.checked_out && (matches!(rev, "HEAD" | "@") || dv_core::comments::named_branch(info, rev) == Some((&subject.branch, false)))
}

/// `spec` with the uncommitted files that are wanted with its target, where that is checked out.
fn with_own_wip(spec: DiffSpec, info: &RepoInfo, subject: &Subject) -> DiffSpec {
    let Some(rev) = &spec.wip_of else { return spec };
    let target = if is_here(rev, info, subject) { Target::WorkingTree } else { Target::Rev(rev.clone()) };
    DiffSpec { target, ..spec }
}

impl Review {
    /// A review of `spec`; reading starts now when `load`, else on [`Review::ensure_loaded`].
    pub fn new(spec: TabSpec, load: bool, sidebar: AnyView, window: &mut Window, cx: &mut Context<Self>) -> Review {
        let searched = if spec.file.is_some() { "Search repository" } else { "Search diff" };
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder(searched));
        // A file opened in its own tab is shown, whatever it is.
        let hidden = if spec.file.is_none() { crate::settings::settings(cx).hidden_files } else { Vec::new() };
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("*.ts  !legacy"));
        let comments_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search comments"));
        let subs = vec![
            cx.subscribe_in(&search_input, window, Self::on_search_input),
            cx.subscribe_in(&comments_input, window, Self::on_comment_search),
            cx.subscribe_in(&filter_input, window, Self::on_filter_input),
            cx.observe_global::<crate::persist::Settings>(|this, cx| this.settings_changed(cx)),
            cx.observe_global_in::<crate::persist::Settings>(window, |this, window, cx| this.servers_changed(window, cx)),
            cx.observe_global_in::<crate::language_servers::Servers>(window, |this, window, cx| this.servers_changed(window, cx)),
            cx.observe_global::<crate::marks::Marks>(|this, cx| {
                this.follow_views(cx);
                this.follow_seen(cx);
                // Lists show those of files the diff doesn't have.
                cx.notify();
            }),
            // Answers are seen in the active window only.
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            cx.on_release(|this, cx| this.release_previews(cx)),
        ];
        let diff_focus = cx.focus_handle();
        let explicit = spec.explicit.clone();
        let title = spec.title.clone();
        let weak = cx.weak_entity();
        let mut review = Review {
            shown: Default::default(),
            serials: 0,
            title_repo: title.as_ref().map(|t| t.repo.clone()),
            last_spec: spec.last.clone(),
            loaded_spec: None,
            repo: Repo::new(spec.path.clone()),
            branch_override: spec.branch.clone(),
            initial: spec.comparison,
            pending_target: None,
            pending_default: false,
            started: false,
            sidebar,
            one_file: false,
            split: false,
            panel: Panel::Files,
            commits: CommitsState::Loading,
            comments: Default::default(),
            selection: Selection::All,
            aside: None,
            select_generation: 0,
            commit_scope: Default::default(),
            all_hits: None,
            hits_generation: 0,
            hits_live: Default::default(),
            patches: None,
            patches_loading: None,
            pending_match: None,
            leads: Default::default(),
            named: Default::default(),
            comments_of: spec.explicit.clone().zip(spec.comments_of.clone()).into_iter().collect(),
            unseen: HashMap::new(),
            unseen_serial: 0,
            seeing: HashMap::new(),
            seeing_token: 0,
            fading: HashMap::new(),
            hl_job: 0,
            ruler: crate::ruler::Ruler::default(),
            notice: None,
            notice_done: false,
            under_way: Vec::new(),
            begun: 0,
            notice_count: 0,
            notice_leaving: None,
            project: title.as_ref().map(|t| SharedString::from(t.project.clone())).unwrap_or_default(),
            branch: title.as_ref().map(|t| SharedString::from(t.branch.clone())).unwrap_or_default(),
            info: None,
            subject: None,
            cmp: Comparison::new(Preset::Uncommitted),
            wants_wip: spec.wip || spec.comparison.is_some_and(|c| c.include_wip) || explicit.as_ref().is_some_and(|e: &DiffSpec| e.wip_of.is_some()),
            explicit,
            dirty: 0,
            left_out: Default::default(),
            quietly: false,
            failed: 0,
            state_read: None,
            state_next: None,
            merge_base: None,
            fetch: FetchState::Idle,
            fetch_times: HashMap::new(),
            compare_open: false,
            state: LoadState::Loading,
            doc_came: Arrival::default(),
            repo_came: Arrival::default(),
            collapsed_dirs: spec.folders.closed.iter().cloned().collect(),
            search_input,
            filter_input,
            comments_input,
            filter: crate::file_filter::FileFilter::hiding(&hidden),
            filter_open: false,
            filter_button: Default::default(),
            query: String::new(),
            search_opts: SearchOptions { limit: MAX_MATCHES, ..SearchOptions::default() },
            search: SearchResult::default(),
            search_error: false,
            current_match: None,
            searching: None,
            results_layout: Layout::default(),
            result_headers: Vec::new(),
            diff_scroll: ScrollHandle::new(),
            preset_scroll: ScrollHandle::new(),
            presets_scrolled: Default::default(),
            wheel_input: Default::default(),
            side_wheel_input: Default::default(),
            compare_wheel_input: Default::default(),
            compare_scroll: Default::default(),
            laid_out_for: None,
            hidden: false,
            listed_aside: false,
            covered: false,
            closed: false,
            find: None,
            ref_picker: None,
            revisions: None,
            revision_picker: None,
            revision_chip: Default::default(),
            compare_options_at: Default::default(),
            compare_at: Default::default(),
            ref_chips: Default::default(),
            ref_fields: Default::default(),
            wrap: crate::settings::settings(cx).word_wrap,
            smooth: crate::settings::settings(cx).smooth_scroll,
            hgrab: 0.,
            sel_pointer: point(px(0.), px(0.)),
            header_text: Default::default(),
            side: cx.new(|_| Part::new(weak.clone(), Review::draw_side)),
            pane: cx.new(|_| Part::new(weak, Review::draw_pane)),
            side_drawn: None,
            pane_drawn: None,
            lines_held: Default::default(),
            doc_shows: 1.,
            flash_drawn: None,
            cards: Default::default(),
            pointed: Default::default(),
            menu_target: None,
            menu_name: None,
            menu_row: None,
            area_w: 0.,
            side_scroll: Scroll::default(),
            tree_scroll: Scroll::default(),
            diff_focus,
            palette: None,
            palette_diff: None,
            in_place_of: None,
            measured_in: None,
            fits: None,
            opened_dirs: spec.folders.opened.iter().map(|(key, dirs)| (key.clone(), dirs.iter().cloned().collect())).collect(),
            found_closed: HashSet::new(),
            viewed_dirs: HashSet::new(),
            results_serial: 0,
            stale: false,
            refresh_all: false,
            file: spec.file.clone(),
            opener: None,
            has_panel: false,
            explorer: spec.file.as_ref().map(|f| crate::explorer::Beside::of(&spec.path, f, &spec.folders.listed, cx)),
            temporary: spec.temporary,
            lists: None,
            nav: Default::default(),
            finder: crate::found::Finder::of(spec.file.is_some()),
            pending_look: spec.look.clone(),
            pending_tree: spec.tree.clone(),
            filter_input_stale: false,
            generation: 0,
            repo_reads: 0,
            reading_repo: false,
            read_before: false,
            diff_reads: 0,
            diff_reading: false,
            commit_reads: 0,
            commits_reading: false,
            read_again: false,
            coming: None,
            previews: crate::previews::Previews::new(crate::settings::settings(cx).markdown_preview),
            text_system: None,
            reading_file: false,
            caught_up_to: None,
            _subscriptions: subs,
        };
        if load {
            review.ensure_loaded(cx);
        }
        review
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// Starts reading the repository if that hasn't happened yet.
    pub fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        self.start_at(None, cx);
    }

    /// A file opened from a lookup first reads what that lookup saw.
    pub fn start_at(&mut self, commit: Option<String>, cx: &mut Context<Self>) {
        if !self.started {
            self.started = true;
            if self.file.is_some() {
                self.commits = CommitsState::Failed("".into());
                self.load_file(commit, cx);
                return self.load_repo(true, cx);
            }
            // Start on the diff it showed last (or the refs it was given) while the
            // repository is read; `load_repo` reloads only if the comparison differs.
            if let Some(spec) = self.explicit.clone().or_else(|| self.last_spec.clone()) {
                self.load_doc(spec, cx);
            }
            self.load_repo(true, cx);
        }
    }

    /// Whether what it shows is there (or can't be). Not its comments, which can be read again.
    pub fn has_come(&mut self, cx: &mut Context<Self>) -> bool {
        let files = self.explorer.as_ref().map(|b| b.files.clone()).filter(|_| crate::ui::panels(cx).side_open);
        self.subject.is_some()
            && !matches!(self.state, LoadState::Loading)
            && !matches!(self.commits, CommitsState::Loading)
            && files.is_none_or(|f| f.update(cx, |f, cx| f.ready(cx)))
    }

    /// Whether how much room its diff has now is known: another tab can have been shown since, in a
    /// window of another size or beside other panels.
    fn is_measured(&self, window: &Window, cx: &gpui::App) -> bool {
        self.measured_in == Some(around(window, cx))
    }

    /// Whether it was shown before, and is there: all it can need is to be laid out anew.
    pub fn was_shown(&mut self, cx: &mut Context<Self>) -> bool {
        self.measured_in.is_some() && self.has_come(cx)
    }

    /// Whether its next frame shows it as it stays, but for what is still being read of it.
    pub fn is_laid_out(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        self.has_come(cx) && self.is_measured(window, cx)
    }

    /// Whether it can take the place of the tab shown before it: it is there, where it was read, and
    /// nothing is still to come that would change that.
    fn is_ready(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let come = self.has_come(cx);
        // Drawing does this otherwise.
        if come && self.comments.stale {
            self.load_comments(cx);
        }
        if !come || !self.is_measured(window, cx) {
            // Its room is laid out in this frame.
            self.measured_in = come.then(|| around(window, cx));
            if come {
                cx.defer_in(window, |_, _, cx| cx.notify());
            }
            return false;
        }
        // Read before it had any room, it couldn't go there then.
        self.apply_pending_target(cx);
        self.apply_pending_look(cx);
        // Drawing begins this otherwise.
        if !self.is_colored() && (std::mem::take(&mut self.shown.hl_after_frame) || !self.shown.hl_running) {
            self.highlight(cx);
        }
        self.has_all()
    }

    /// Looks like `before` until it has come, with its own keys all along: for
    /// [`HOLD`](crate::entrance::HOLD) at most, or [`REST`](crate::entrance::REST) once its diff is
    /// there, which is shown whole rather than bit by bit.
    pub fn take_place_of(&mut self, before: Entity<Review>, cx: &mut Context<Self>) {
        self.in_place_of = Some(before.clone());
        cx.spawn(async move |this, cx| {
            use crate::entrance::{HOLD, REST};
            cx.background_executor().timer(HOLD).await;
            if this.update(cx, |this, cx| this.has_come(cx)).unwrap_or(false) {
                cx.background_executor().timer(REST - HOLD).await;
            }
            this.update(cx, |this, cx| {
                if this.in_place_of.as_ref() == Some(&before) {
                    this.in_place_of = None;
                    if this.has_come(cx) {
                        this.doc_came = Arrival::default();
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A tab made from `from`: what that one read of the repository is there from the start (and
    /// read again all the same), and it goes through the same revisions.
    pub fn start_from(&mut self, from: &Entity<Review>, cx: &mut Context<Self>) {
        let r = from.read(cx);
        if r.repo.path() == self.repo.path() && r.branch_override == self.branch_override && self.subject.is_none() {
            (self.project, self.branch, self.dirty) = (r.project.clone(), r.branch.clone(), r.dirty);
            (self.info, self.subject, self.left_out) = (r.info.clone(), r.subject.clone(), r.left_out.clone());
            self.fetch_times = r.fetch_times.clone();
        }
        self.follow_revisions_of(from, cx);
    }

    /// Whether the diff is there, or can't be.
    pub fn settle(&mut self, cx: &mut Context<Self>) -> bool {
        let there = !matches!(self.state, LoadState::Loading);
        // Drawing does this otherwise.
        if there {
            self.apply_pending_look(cx);
            if self.comments.stale {
                self.load_comments(cx);
            }
            if std::mem::take(&mut self.shown.hl_after_frame) {
                self.highlight(cx);
            }
        }
        there
    }

    /// Whether the code in view has its colors, or has none.
    fn is_colored(&self) -> bool {
        let Some(doc) = &self.shown.doc else { return true };
        !self.lines_in_view(self.scroll_y()).into_iter().any(|(file, line)| doc.is_plain_yet(file, line))
    }

    /// Whether nothing is still to come that would change the code in view: what was read of the diff
    /// (one of its commits, say, or lines around its hunks), its comments, which files were viewed,
    /// as they are folded, and its colors.
    pub(crate) fn has_all(&self) -> bool {
        let Some(doc) = &self.shown.doc else { return true };
        let place = self.pending_target.is_none() && self.pending_look.is_none() && self.shown.pending_line.is_none();
        if self.file.is_some() {
            return place && self.is_colored();
        }
        let c = &self.comments;
        let comments = c.placed || !(c.stale || c.reading);
        let views = self.views_known() || doc.diff.files.is_empty() || self.viewed_key().is_none();
        place && comments && views && self.is_colored()
    }

    /// Re-targets an open tab: a new comparison and/or a file to show.
    pub fn apply(&mut self, spec: &TabSpec, cx: &mut Context<Self>) {
        // Asked for after it: a file asked for before goes.
        (self.pending_target, self.pending_default) = (None, false);
        if self.pending_look.as_ref().is_some_and(|l| !l.is_of(spec.explicit.as_ref(), spec.comparison)) {
            self.give_up_look();
        }
        if let Some(e) = &spec.explicit {
            if let Some(branch) = &spec.comments_of {
                self.keep_comments_of(e, branch.clone());
            }
            (self.explicit, self.initial) = (Some(self.at_hand(e.clone())), None);
            self.wants_wip |= e.wip_of.is_some();
            if self.subject.is_some() {
                self.reload(cx);
            }
        } else if let Some(cmp) = spec.comparison {
            // A preset replaces explicit refs (also those of a tab not read yet).
            if self.subject.as_ref().is_some_and(|s| s.is_available(cmp.preset)) {
                self.set_comparison(cmp, cx);
                return self.select(Selection::All, cx);
            }
            self.explicit = None;
            self.initial = Some(cmp);
            self.wants_wip = cmp.wants_wip(self.wants_wip, self.subject.as_ref().map(Subject::ref_context).as_ref());
            if self.subject.is_some() {
                // Its refs may be there since the repository was read.
                self.load_repo(true, cx);
            }
        }
    }

    /// Shows `path` (and `line`, new side) once the diff is loaded (the one being loaded,
    /// if a comparison is on its way).
    pub fn show_file(&mut self, path: String, line: Option<u32>, cx: &mut Context<Self>) {
        self.pending_default = false;
        self.want_file(path, line, cx);
    }

    /// [`Review::show_file`], asked for without a comparison: in the default one if it isn't in
    /// this one.
    pub fn show_file_anywhere(&mut self, path: String, line: Option<u32>, cx: &mut Context<Self>) {
        self.pending_default = true;
        self.want_file(path, line, cx);
    }

    fn want_file(&mut self, path: String, line: Option<u32>, cx: &mut Context<Self>) {
        // Not where the tab was read before.
        self.give_up_look();
        self.pending_target = Some((path, line));
        self.apply_pending_target(cx);
    }

    /// The default comparison, if it isn't the one shown.
    fn default_elsewhere(&self) -> Option<Comparison> {
        let subject = self.subject.as_ref()?;
        let cmp = self.at_preset(subject.default_preset()?, subject);
        (self.explicit.is_some() || self.cmp != cmp).then_some(cmp)
    }

    /// Goes to the pending target once the comparison is settled and its diff shown (and
    /// laid out: render tries again). A hidden file is shown.
    pub fn apply_pending_target(&mut self, cx: &mut Context<Self>) {
        let settled = match self.file {
            // The repository read again may have another version of it, but not as it is read first,
            // beside the file: that can take long.
            Some(_) => !self.reading_file && !(self.reading_repo && self.read_before),
            // A preset asked for with it is still to be read; the comparison read again may
            // have it, or have more of it.
            None => self.subject.is_some() && self.initial.is_none() && !self.reading_repo && !self.diff_reading,
        };
        if self.pending_target.is_none() || !settled {
            return;
        }
        // The comparison couldn't be read: a file asked for without one is in the default one.
        if matches!(self.state, LoadState::Failed(_)) && self.file.is_none() {
            if std::mem::take(&mut self.pending_default)
                && let Some(cmp) = self.default_elsewhere()
            {
                return self.compare(cmp, cx);
            }
            self.pending_target = None;
            return;
        }
        let (Some((path, line)), Some(doc)) = (&self.pending_target, &self.shown.doc) else { return };
        if !matches!(self.state, LoadState::Ready) {
            return;
        }
        // The file at that path now; else one it was the path of (deleted, or renamed since).
        let files = &doc.diff.files;
        let now = files.iter().position(|f| f.new_path.as_ref() == Some(path));
        let Some(file) = now.or_else(|| files.iter().position(|f| f.path() == path || f.old_path.as_ref() == Some(path))) else {
            if std::mem::take(&mut self.pending_default)
                && self.file.is_none()
                && let Some(cmp) = self.default_elsewhere()
            {
                // Looked for again once that diff is there.
                return self.compare(cmp, cx);
            }
            self.pending_default = false;
            let gone = format!("Not in this diff: {path}");
            self.pending_target = None;
            return self.say(gone.into(), cx);
        };
        let line = *line;
        self.show_hidden(&[file], cx);
        // Only now: without a file to show, the diff's list isn't there and never has a size.
        if self.diff_scroll.bounds().size.height <= px(0.) {
            cx.notify();
            return;
        }
        // The first landing needs the measured width for horizontal scrolling as well as wrapping.
        if self.area_w <= 0. {
            self.area_w = f32::from(self.diff_scroll.bounds().size.width);
            if self.wrap {
                self.rows_changed();
            }
        }
        self.pending_target = None;
        match line {
            Some(n) => self.go_to_line(file, n, cx),
            None => self.go_to_file(file, cx),
        }
        self.check_landing(cx);
    }

    pub fn spec_path(&self) -> &Path {
        self.repo.path()
    }

    pub fn branch_override(&self) -> Option<&str> {
        self.branch_override.as_deref()
    }

    /// Directory name, for a tab whose repository isn't read yet.
    pub fn spec_name(&self) -> String {
        self.repo.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The worktree the tab reads, or the directory it was given until that is known.
    pub fn root(&self) -> PathBuf {
        self.info.as_ref().map_or_else(|| self.repo.path().to_owned(), |i| i.root.clone())
    }

    /// The worktree or branch this tab reviews, once the repository is read.
    pub fn feature_key(&self) -> Option<FeatureKey> {
        let info = self.info.as_ref()?;
        let subject = self.subject.as_ref()?;
        Some(if subject.checked_out {
            let branch = match &info.head {
                dv_core::Head::Detached(sha) => format!("HEAD@{}", dv_core::commits::short(sha)),
                _ => subject.branch.clone(),
            };
            FeatureKey { repo: info.common_dir.clone(), worktree: Some(info.root.clone()), branch }
        } else {
            FeatureKey { repo: info.common_dir.clone(), worktree: None, branch: subject.branch.clone() }
        })
    }

    /// What opens this tab again, as it is.
    pub fn tab_spec(&self, cx: &gpui::App) -> TabSpec {
        TabSpec {
            path: self.root(),
            branch: self.branch_override.clone(),
            comparison: if self.subject.is_some() { Some(self.cmp) } else { self.initial },
            wip: self.wants_wip,
            explicit: self.explicit.clone(),
            comments_of: self.comments_of().map(str::to_owned),
            last: match self.state {
                LoadState::Ready => self.loaded_spec.clone(),
                _ => self.last_spec.clone(),
            },
            title: match (&self.info, &self.subject) {
                (Some(info), Some(subject)) => Some(TabTitle {
                    repo: info.main_root.clone(),
                    project: info.name.clone(),
                    branch: subject.branch.clone(),
                }),
                _ => self.title_repo.clone().map(|repo| TabTitle {
                    repo,
                    project: self.project.to_string(),
                    branch: self.branch.to_string(),
                }),
            },
            file: self.file.clone(),
            temporary: self.temporary,
            folders: self.folders(cx),
            // What is on screen while another comparison is on its way isn't of that one.
            look: self.look().filter(|_| self.file.is_some() || self.pending_look.is_some() || self.shown.of == self.generation),
            tree: self.tree_at(cx),
        }
    }

    fn folders(&self, cx: &gpui::App) -> Folders {
        if let Some(e) = &self.explorer {
            return Folders { listed: e.files.read(cx).open_dirs().cloned().collect(), ..Folders::default() };
        }
        // Without marks, those of a comparison say nothing any more.
        let marks = self.repository().and_then(|id| crate::marks::of(&id, cx));
        let marked = |key: &str| marks.is_none_or(|m| m.viewed.comparisons.contains_key(key));
        let opened = self.opened_dirs.iter().filter(|(key, dirs)| !dirs.is_empty() && marked(key));
        Folders {
            closed: self.collapsed_dirs.iter().cloned().collect(),
            opened: opened.map(|(key, dirs)| (key.clone(), dirs.iter().cloned().collect())).collect(),
            ..Folders::default()
        }
    }

    /// Reads the repository (branches, remotes, base, dirty files) in the background,
    /// then loads the diff. `first` picks the starting preset.
    pub fn load_repo(&mut self, first: bool, cx: &mut Context<Self>) {
        let path = self.repo.path().to_owned();
        let branch = self.branch_override.clone();
        self.repo_reads += 1;
        self.reading_repo = true;
        self.read_before = !first;
        let (read, generation) = (self.repo_reads, self.generation);
        // At first the diff is read beside it: that can be of another state.
        let spec = self.loaded_spec.clone().filter(|_| !first);
        // Begun here: what is drawn first would hold it up.
        let loaded = cx.background_executor().spawn(async move {
            let info = RepoInfo::load(&path)?;
            let (subject, status, fetched) = std::thread::scope(|s| {
                let status = s.spawn(|| repo::status_and_left_out(&info.root).ok());
                let fetched = s.spawn(|| repo::fetch_times(&Repo::new(&info.root), &info));
                let subject = match &branch {
                    Some(b) => Subject::for_branch(&info, b),
                    None => Subject::detect(&info),
                };
                let join = "git thread panicked";
                (subject, status.join().expect(join), fetched.join().expect(join))
            });
            let subject = subject?;
            let state = status.as_ref().zip(spec).and_then(|((s, _), spec)| repo::State::read(&info, s, &spec));
            let (dirty, left_out) = status.map(|(s, out)| (s.len(), out)).unwrap_or_default();
            Ok::<_, dv_core::GitError>((info, subject, dirty, left_out, fetched, state))
        });
        cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            crate::pause("info").await;
            this.update(cx, |this, cx| {
                if this.repo_reads != read {
                    return;
                }
                this.reading_repo = false;
                match loaded {
                    Ok((info, subject, dirty, left_out, fetched, state)) => {
                        this.project = info.name.clone().into();
                        this.branch = subject.branch.clone().into();
                        (this.dirty, this.left_out) = (dirty, left_out.into());
                        // One fetched from here is still known once another remote is fetched.
                        for (remote, t) in fetched {
                            let known = this.fetch_times.entry(remote).or_insert(t);
                            *known = (*known).max(t);
                        }
                        // With nothing to compare a branch with, the base it lacks is shown.
                        let nothing = if subject.checked_out { Preset::Uncommitted } else { Preset::LocalBase };
                        let default = || Comparison::new(subject.default_preset().unwrap_or(nothing));
                        this.explicit = this.explicit.take().map(|e| with_own_wip(e, &info, &subject));
                        // What is on disk isn't of a branch that isn't checked out (any more).
                        let elsewhere = match &this.explicit {
                            Some(e) => e.target == Target::WorkingTree,
                            None => this.cmp.preset == Preset::Uncommitted,
                        } && !subject.checked_out;
                        // Or asked for since, by a read that this one came after. One picked
                        // since a read was asked for (by a request) stays.
                        if (first && this.subject.is_none()) || this.initial.is_some() {
                            this.cmp = match this.initial.take() {
                                Some(c) if subject.is_available(c.preset) => c,
                                _ => default(),
                            };
                        } else if elsewhere {
                            this.cmp = default();
                        }
                        if elsewhere {
                            this.explicit = None;
                        }
                        // It can be another repository by now, in the same place too.
                        if this.repository().is_some_and(|id| id != info.id()) {
                            this.leave_repository(cx);
                        }
                        // Or the same one elsewhere.
                        if this.info.as_ref().is_none_or(|i| i.common_dir != info.common_dir) {
                            this.comments.forget_store();
                        }
                        this.info = Some(info);
                        // Marks are of its repository: a diff that came first has them now.
                        this.want_marks(cx);
                        this.follow_views(cx);
                        this.follow_seen(cx);
                        // The working tree can be another branch's by now, or its own again.
                        this.cmp = Comparison { include_wip: this.wants_wip, ..this.cmp }.fit(&subject.ref_context());
                        if this.subject.replace(subject).is_none() {
                            this.repo_came = Arrival::now(cx);
                        }
                        this.follow_checkout(cx);
                        // Fetched since a fetch failed (from a terminal, say): that is over.
                        if let FetchState::Failed(_, at) = this.fetch
                            && this.fetched().is_some_and(|t| t > at)
                        {
                            this.fetch = FetchState::Idle;
                        }
                        let mut read = true;
                        if this.file.is_some() {
                            this.follow_revisions(cx);
                            // Unless it was read again since (as a diff read it, say).
                            if (!first || matches!(this.state, LoadState::Failed(_))) && this.generation == generation {
                                this.load_file(None, cx);
                            } else {
                                read = false;
                            }
                            this.apply_pending_target(cx);
                        } else if this.loaded_spec.is_some() && this.loaded_spec == this.spec() {
                            if first {
                                // Already loading (or showing) this diff; the dirty count is new.
                                read = false;
                                this.shown.branch = this.branch_compared();
                                this.shown.asked = Some((this.cmp, this.explicit.clone()));
                                this.commit_rows_changed();
                                this.branch_known(cx);
                                // The uncommitted changes looked at can be listed by now.
                                this.look_into_commit(cx);
                                this.comments.stale = true;
                                this.read_beside(cx);
                                this.apply_pending_target(cx);
                            } else if matches!(this.state, LoadState::Failed(_)) {
                                this.reload(cx);
                            } else if state.is_some() && state == this.state_read && this.is_whole() {
                                // Neither moved on.
                                this.failed = 0;
                                this.forget_failed_texts();
                                this.look_for_comments(cx);
                            } else {
                                this.state_next = state;
                                // The same comparison: its refs or files may have moved on.
                                this.refresh_diff(cx);
                            }
                        } else {
                            this.reload(cx);
                        }
                        cx.emit(ReviewEvent::Loaded { first, read });
                    }
                    // What was read before stays: a file asked for meanwhile is looked for in it.
                    Err(e) if this.shown.doc.is_some() => {
                        this.initial = None;
                        this.not_refreshed(&reason(e), cx);
                        this.apply_pending_target(cx);
                    }
                    Err(e) => {
                        this.state = LoadState::Failed(reason(e).into());
                        cx.emit(ReviewEvent::DiffLoaded);
                    }
                }
                // A file asked for while it was read, unless a read of the diff is on its way.
                this.apply_pending_target(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the repository and the comparison again, keeping the reader's place. What could
    /// not be read is tried again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        (self.stale, self.quietly) = (false, false);
        if self.started && self.subject.is_some() {
            self.load_repo(false, cx);
        } else if self.started && !self.reading_repo {
            self.load_repo(true, cx);
        }
    }

    /// Whether something is being read, which reading again would begin anew.
    pub(crate) fn is_reading(&self) -> bool {
        let on_its_way = self.selection != *self.part_shown() || matches!(self.state, LoadState::Loading);
        self.reading_repo || self.diff_reading || self.reading_file || self.commits_reading || self.comments.reading || on_its_way
    }

    /// Whether all there is to read of what is shown was read.
    fn is_whole(&self) -> bool {
        let shown = matches!(self.state, LoadState::Ready) && matches!(self.commits, CommitsState::Ready(_)) && self.selection == self.shown.sel;
        shown && !(self.diff_reading || self.commits_reading || self.refresh_all || self.read_again || self.shown.again_once_read)
    }

    /// [`Review::refresh`], once it is known that the files are others than those shown.
    pub(crate) fn catch_up_with_files(&mut self, cx: &mut Context<Self>) {
        self.state_read = None;
        self.refresh(cx);
    }

    /// Whether the reader is in the middle of what another diff would take from them.
    pub(crate) fn in_hand(&self) -> bool {
        let picks = self.ref_picker.is_some() || self.revision_picker.is_some();
        self.shown.selecting || self.shown.glide.is_some() || !self.shown.pending_reveals.is_empty() || picks
    }

    fn not_refreshed(&mut self, why: &str, cx: &mut Context<Self>) {
        let why = why.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
        self.failed += 1;
        if self.quietly && self.failed != FAILS {
            return log::info!("not refreshed: {why}");
        }
        self.say(format!("Not refreshed: {}", why.trim_start_matches("fatal: ")).into(), cx);
    }

    /// Reads the shown diff again (the repository may have changed meanwhile). One that
    /// changed replaces it where the reader is ([`Review::replace_doc`]); an unchanged one
    /// changes nothing. A commit's diff doesn't change.
    pub fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, LoadState::Loading) {
            // What is being read may be older than what there is to see now.
            self.read_again = true;
        }
        if !matches!(self.state, LoadState::Ready) || self.shown.doc.is_none() {
            return;
        }
        let Some(whole) = self.loaded_spec.clone() else { return };
        // Uncommitted changes on their way may be committed or undone by now: read again, if
        // anything is still uncommitted.
        if self.selection == Selection::Wip && self.shown.sel != Selection::Wip {
            self.select_generation += 1;
            self.selection = self.shown.sel.clone();
            if self.dirty > 0 {
                self.select(Selection::Wip, cx);
            }
        }
        let shown = self.shown.sel.clone();
        // The whole comparison is read again when it is shown.
        self.refresh_all |= shown != Selection::All;
        let spec = match shown {
            Selection::All => whole.clone(),
            // Committed, or undone: there is nothing left of them to show.
            Selection::Wip if self.dirty == 0 && self.selection == shown => return self.back_to_all(cx),
            Selection::Wip => DiffSpec::working_tree("HEAD", false),
            // What changed since the comments is read again once it is known what that is now.
            Selection::Commit(_) | Selection::Since => {
                self.comments.stale = true;
                self.forget_failed_texts();
                return self.load_commits(&whole, None, cx);
            }
        };
        self.read_again(spec, None, cx);
    }

    /// Reads what is shown again, which is `spec` now, with the comparison's commits. `from`:
    /// [`crate::commits_view::Part::from`].
    pub(crate) fn read_again(&mut self, spec: DiffSpec, from: Option<String>, cx: &mut Context<Self>) {
        let (Some(whole), shown) = (self.loaded_spec.clone(), self.shown.sel.clone()) else { return };
        self.diff_reads += 1;
        self.diff_reading = true;
        self.state_read = None;
        let state = self.state_next.take();
        let (generation, serial, read_no) = (self.generation, self.shown.serial, self.diff_reads);
        let repo = self.repo.clone();
        let around = self.texts_shown();
        let then = self.shown.doc.as_ref().map(|d| d.diff.clone());
        let again = spec.clone();
        let marked = self.marked(cx);
        let (previews, split) = (self.preview_reader(cx), self.split);
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let read = read_diff(&repo, &spec, Reading { then: then.as_deref(), marked: marked.as_ref(), previews: Some(previews), split, ..Reading::default() })?;
                    // The patch doesn't have the lines shown around it.
                    let now = |path: &str| {
                        let was = then.as_ref()?.files.iter().position(|f| f.new_path.as_deref() == Some(path))?;
                        read.doc.diff.files[read.carried.as_ref()?.file(was)?].new_path.clone()
                    };
                    let around = crate::context::read_again(&repo, read.between.new_side.as_deref(), around, now);
                    Ok::<_, dv_core::doc::LoadError>((read, around))
                })
                .await;
            crate::pause("refresh").await;
            this.update(cx, |this, cx| {
                // A later read begun meanwhile.
                if this.diff_reads != read_no {
                    return;
                }
                this.diff_reading = false;
                'read: {
                    // Another comparison.
                    if this.generation != generation {
                        break 'read;
                    }
                    // Something else is shown now: this is read again when it is shown, and its
                    // commits are listed now. All of them shown again by now are read again now.
                    if this.shown.serial != serial || this.shown.sel != shown {
                        this.comments.stale = true;
                        if this.shown.sel == Selection::All && this.selection == Selection::All {
                            this.refresh_diff(cx);
                        } else {
                            this.refresh_all = true;
                            this.load_commits(&whole, None, cx);
                        }
                        break 'read;
                    }
                    // The comments may have changed even if the diff didn't.
                    this.comments.stale = true;
                    cx.notify();
                    let (mut read, around) = match loaded {
                        Ok(r) => {
                            this.failed = 0;
                            r
                        }
                        Err(e) => {
                            this.not_refreshed(&load_reason(e), cx);
                            this.since_viewed_unread();
                            break 'read;
                        }
                    };
                    let carried = read.carried.take().unwrap_or_default();
                    let same = carried.all_same() && this.shown.doc.as_ref().is_some_and(|d| d.changes == read.doc.changes);
                    let same = same && around.values().all(|(_, same)| *same);
                    // Lines asked for meanwhile aren't in what was read: once more, with them, after
                    // their files are read.
                    if this.waits_for_text() {
                        this.shown.again_once_read = true;
                        break 'read;
                    }
                    if this.texts_shown().iter().any(|(path, _)| !around.contains_key(path)) {
                        this.read_again(again, from, cx);
                        break 'read;
                    }
                    this.shown.branch = this.branch_compared();
                    this.catch_up_checkout(read.between.checkout.clone(), cx);
                    if shown == Selection::All {
                        this.merge_base = read.between.merge_base_shown();
                    }
                    let moved = this.shown.read_from(read.between.source(Some(whole.clone()), from));
                    if !same || moved {
                        this.finder.refreshed();
                    }
                    if !same {
                        this.replace_doc(read.doc, read.previewed, &around, &carried, cx);
                        this.follow_views(cx);
                    } else {
                        this.update_previews(read.previewed);
                        let news = std::mem::replace(&mut this.shown.doc.as_mut().expect("the same").news, read.doc.news);
                        if moved {
                            this.drop_texts();
                        } else {
                            this.forget_failed_texts();
                        }
                        if moved || this.shown.doc.as_ref().is_some_and(|d| d.news != news) {
                            this.follow_views(cx);
                        }
                    }
                    this.since_viewed_read();
                    // The range may have other commits, or the same ones may be pushed now. (Of
                    // what changed since the comments, they were read before it.)
                    let ends = (shown == Selection::All).then_some(read.between.ends);
                    if shown != Selection::Since {
                        this.load_commits(&whole, ends, cx);
                    }
                    this.commit_rows_changed();
                    this.keep_state(state, cx);
                }
                if !this.diff_reading {
                    this.shown.left_at = None;
                }
                // A file asked for meanwhile is looked for in what was read.
                this.apply_pending_target(cx);
            })
            .ok();
        })
        .detach();
    }

    /// What is shown was read since the repository was in `state`: it is of that, if it still is.
    fn keep_state(&mut self, state: Option<repo::State>, cx: &mut Context<Self>) {
        let Some(state) = state else { return };
        let read = self.diff_reads;
        cx.spawn(async move |this, cx| {
            let held = cx.background_executor().spawn(async move { state.holds().then_some(state) }).await;
            this.update(cx, |this, _| {
                if this.diff_reads == read {
                    this.state_read = held;
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows `doc`, a newer read of the shown comparison, where the reader is: the same code at the
    /// same place on screen ([`crate::place`]), in the colours it had; the same files folded and
    /// cards open, the same file alone (one-file mode), current and in the find bar, also where it
    /// has another name now; the same text selected, and the same match of a search. Lines revealed
    /// around the hunks are from the files' `texts` now.
    pub fn replace_doc(&mut self, doc: DiffDocument, mut previewed: Previewed, texts: &HashMap<String, (Option<String>, bool)>, carried: &Carried, cx: &mut Context<Self>) {
        self.settle_scroll();
        let (places, held, tree) = (self.places(), self.held_file(), self.tree_place());
        // A part of a file shown as it reads can be none of the diff's lines. Not at the file's start,
        // which is what stays then.
        let at_header = self.shown.doc.as_ref().and_then(|d| d.rows.get(self.top_row())).is_some_and(|r| r.kind == RowKind::FileHeader);
        let read = match self.written_at() {
            Some((row, side)) => self.block_anchor(row, side == SelSide::Old),
            None => self.top_anchor().filter(|_| !at_header),
        };
        // Not of one marked viewed meanwhile.
        let asked = self.shown.header_kept.take().filter(|&(f, _)| self.view(f) != dv_core::marks::View::Yes);
        let here = (self.scroll_y(), self.current_file());
        let header = asked.and_then(|(f, at)| {
            let top = self.shown.layout.top(*self.shown.doc.as_ref()?.file_rows.get(f)? as usize);
            Some((f, (at == here).then_some(top - here.0)))
        });
        self.keep_for_palette();
        let ShownDiff {
            doc: old, view_file, mut left_at, scroll_x, text_sel: selected, selecting, views, since_viewed, previews,
            // It is of the same comparison, and read from these by now.
            sel, source, branch, of: _, asked: _,
            // Asked for above.
            nav_file: _, hold: _, header_kept: _,
            // Of its rows, which are others.
            serial: _, source_serial: _, layout: _, laid_out_for: _, wrapped_w: _, file_cols: _, widths: _, tree: _, tree_rows: _, tree_layout: _,
            hl_after_frame: _, hl_running: _, goes: _, flash: _, glide: _, viewed_kept: _, news_asked: _,
            // Its files were read again, with the lines shown of them: `texts`.
            file_texts: _, texts_reading: _, pending_reveals: _, pending_line: _, doubted: _, again_once_read: _,
            trailing: _, trailing_done: _, trailing_idle: _,
        } = std::mem::take(&mut self.shown);
        let shows = |doc, previewed| ShownDiff { since_viewed, ..ShownDiff::new(doc, previewed, sel, source.unwrap_or_default(), branch) };
        let Some(mut old) = old else { return self.show(shows(doc, previewed), cx) };
        // Unless they went on from there.
        let left = left_at.take_if(|l| l.2 == here.0);
        let states: Vec<Option<(bool, bool)>> = (0..doc.diff.files.len()).map(|f| carried.was(f).map(|w| (old.is_folded(w), old.is_card_open(w)))).collect();
        let (placed, came) = (self.comments.placed, std::mem::take(&mut self.doc_came));
        // Instead of one that isn't there any more, the next one that is.
        let next = |file: usize| {
            let at = old.order.iter().position(|&f| f as usize == file)?;
            old.order[at..].iter().chain(old.order[..at].iter().rev()).find_map(|&f| carried.file(f as usize))
        };
        let (next_place, view_file) = (places.first().and_then(|p| next(p.file)), next(view_file));
        let (view_file, find_file) = (view_file, self.find.as_ref().and_then(|f| carried.file(f.file)));
        let side = self.side_scroll.offset();
        let tree = tree.and_then(|t| Some(TreePlace { file: next(t.file)?, ..t }));
        let mut read_before = previews.read;
        let kept = Review::keep_previews(&mut read_before, &mut previewed, |f| carried.file(f));
        let (found, found_in_file) = (self.current(), self.find.as_ref().and_then(crate::find::Find::current_match));
        self.show(shows(doc, previewed), cx);
        self.doc_came = came;
        // The panel lists nearly the same.
        self.side_scroll.set_offset(side);
        self.put_tree_back(tree);
        self.shown.scroll_x = scroll_x.into_iter().filter_map(|(f, x)| Some((carried.file(f)?, x))).collect();
        // As they were of the same files: those that change since are unfolded.
        if !views.is_empty() {
            self.shown.views = (0..states.len()).map(|f| carried.was(f).and_then(|w| views.get(w).copied()).unwrap_or_default()).collect();
        }
        self.reveal_again(&old, texts, carried);
        let Some(doc) = self.shown.doc.as_mut() else { return };
        doc.take_colours(&mut old, carried);
        // Where the comments are is nearly right until they are read again.
        self.comments.placed = placed;
        self.comments.carry(|side, path, no| {
            let base = side == dv_core::comments::Side::Old;
            let of = |f: &dv_core::model::FileDiff| if base { f.old_path.clone() } else { f.new_path.clone() };
            let was = old.diff.files.iter().position(|f| of(f).as_deref() == Some(path))?;
            let f = carried.file(was).filter(|&f| !carried.is_same(f))?;
            Some((carried.number(&old.diff, &doc.diff, f, base, no)?, of(&doc.diff.files[f])?))
        });
        doc.set_displays(|f| states[f]);
        let passages = self.carry_previews(read_before, kept, |f| carried.file(f));
        let Some(doc) = self.shown.doc.as_mut() else { return };
        // What is asked for of a file is to be seen.
        let header = header.and_then(|(f, y)| Some((carried.file(f).filter(|&f| doc.is_shown(f))?, y)));
        if let Some((f, _)) = header {
            doc.set_folded(f, false);
            doc.set_card_open(f, true);
        }
        if let Some(f) = view_file.filter(|&f| doc.is_shown(f)) {
            self.shown.view_file = f;
        }
        if let (Some(find), Some(f)) = (self.find.as_mut(), find_file) {
            find.file = f;
        }
        let doc = &*doc;
        let line = |l: u32| doc.line_then(&old, carried, l);
        let again = |m: Option<Match>| m.and_then(|m| Some(Match { line: line(m.line)?, ..m }));
        let (found, found_in_file) = (again(found), again(found_in_file));
        self.shown.text_sel = selected.and_then(|s| s.carried(line, |f| carried.file(f), |f, base, block| passages.get(f, base, block)));
        self.shown.selecting = selecting && self.shown.text_sel.is_some();
        self.run_find(cx);
        self.once_found(Place::FindBar, cx, move |r, _| r.stay_at_found(found_in_file));
        self.once_found(Place::Panel, cx, move |r, _| r.stay_at_match(found));
        self.lay_out_previews();
        self.rows_changed();
        self.keep_marks(self.pending_target.is_some());
        if let Some((f, Some(y))) = header {
            let top = self.shown.doc.as_ref().map_or(0., |d| self.shown.layout.top(d.file_rows[f] as usize));
            self.set_scroll_y(top - y.max(0.));
            // The one the keys are about, however little of it there is now.
            return self.went_to(f);
        }
        let doc = self.shown.doc.as_ref();
        let there = places.iter().find_map(|p| Some((p, carried.file(p.file).filter(|&f| doc.is_some_and(|d| d.is_shown(f)))?)));
        let read = read.and_then(|anchor| {
            let (base, block, y) = anchor.block()?;
            let (f, block) = passages.get(anchor.file, base, block)?;
            doc.filter(|d| d.is_shown(f))?.block_row(f, base, block)?;
            Some(Anchor::new(f, On::Block { base, block }, y))
        });
        if let Some((path, place, _)) = left
            && self.go_to_left(&path, &place)
        {
            return;
        }
        match (there, next_place) {
            _ if let Some(anchor) = read => self.hold_at(anchor, Why::Relaid),
            (Some((place, file)), _) => self.go_back_to(place, file),
            (None, Some(file)) => self.go_to_header(file),
            (None, None) => {}
        }
        self.still_at(held.and_then(|f| carried.file(f)));
    }

    /// Tries again after a failed read: the repository if it was never read, else the diff.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.state = LoadState::Loading;
        if self.file.is_some() {
            self.load_file(None, cx);
        }
        if self.subject.is_none() {
            self.load_repo(true, cx);
        } else if self.file.is_none() {
            self.reload(cx);
        }
        cx.notify();
    }

    /// Which repository it is of, once that was read.
    pub(crate) fn repository(&self) -> Option<dv_core::RepositoryId> {
        self.info.as_ref().map(RepoInfo::id)
    }

    /// The diff the current comparison asks for.
    pub fn spec(&self) -> Option<DiffSpec> {
        if let Some(e) = &self.explicit {
            return Some(e.clone());
        }
        // None either for a branch elsewhere that there is nothing to compare with.
        let subject = self.subject.as_ref().filter(|s| s.checked_out || !s.available.is_empty())?;
        Some(self.cmp.spec(&subject.ref_context()))
    }

    /// Loads the diff for the current comparison on a background thread.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(spec) = self.spec() {
            return self.load_doc(spec, cx);
        }
        let Some(subject) = &self.subject else { return };
        self.state = LoadState::Failed(format!("No branch {} to compare {} with", subject.base, subject.branch).into());
        self.generation += 1;
        self.drop_refresh();
        self.select_generation += 1;
        (self.selection, self.loaded_spec) = (Selection::All, None);
        self.drop_aside();
        self.show(ShownDiff::default(), cx);
        self.commits = CommitsState::Failed("".into());
        cx.emit(ReviewEvent::DiffLoaded);
        cx.notify();
    }

    /// The one file of the diff shown with these old and new paths, if no other has them.
    pub(crate) fn file_by_paths(&self, old: Option<&str>, new: Option<&str>) -> Option<usize> {
        let files = &self.shown.doc.as_ref()?.diff.files;
        only((0..files.len()).filter(|&f| (files[f].old_path.as_deref(), files[f].new_path.as_deref()) == (old, new)))
    }

    /// Loads `spec`'s diff on a background thread, then the commits in its range.
    pub fn load_doc(&mut self, spec: DiffSpec, cx: &mut Context<Self>) {
        self.loaded_spec = Some(spec.clone());
        self.generation += 1;
        self.drop_refresh();
        let generation = self.generation;
        self.state = LoadState::Loading;
        self.selection = Selection::All;
        self.pending_match = None;
        // What is on screen stays until it is read.
        self.drop_aside();
        (self.comments.going, self.comments.answer_going, self.comments.placed_in) = (None, None, None);
        self.comments.ways.clear();
        self.select_generation += 1;
        self.refresh_all = false;
        self.read_again = false;
        // A search of the previous range's commits may still be running: drop its results.
        self.next_hits();
        self.all_hits = None;
        self.patches = None;
        self.patches_loading = None;
        self.commits = CommitsState::Loading;
        self.commit_reads += 1;
        self.commits_reading = false;
        self.coming = None;
        self.drop_comments_ahead();
        let commits_spec = spec.clone();
        let branch = self.branch_compared();
        let (previews, split) = (self.preview_reader(cx), self.split);
        let at = self.pending_look.as_ref().filter(|l| l.shown == Selection::All).and_then(|l| l.read_at());
        // Begun here: what is drawn first would hold it up.
        let (executor, repo) = (cx.background_executor(), self.repo.for_one_read());
        let refs = executor.spawn({
            let repo = repo.clone();
            async move { Refs::read(&repo, &spec) }
        });
        let refs = refs.shared();
        let between = executor.spawn({
            let (repo, refs) = (repo.clone(), refs.clone());
            async move { refs.await.between(&repo) }
        });
        let between = between.shared();
        let loaded = executor.spawn({
            let between = between.clone();
            async move {
                let loaded = refs.await.load(&repo, None)?;
                let with = Reading { previews: Some(previews), at, split, ..Reading::default() };
                Ok::<_, dv_core::doc::LoadError>(Read::of(&repo, loaded, between.await, with))
            }
        });
        cx.spawn(async move |this, cx| {
            let between = between.await;
            this.update(cx, |this, cx| {
                if this.generation == generation && matches!(this.state, LoadState::Loading) {
                    this.coming = Some(between);
                    this.read_beside(cx);
                }
            })
            .ok();
            let loaded = loaded.await;
            crate::pause("diff").await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let coming = this.coming.take();
                let stale = this.comments.stale || coming.is_none();
                match loaded {
                    Ok(read) => {
                        #[cfg(feature = "bench")]
                        crate::bench_hook::loaded(read.timings, read.doc.rows.len());
                        this.catch_up_checkout(read.between.checkout.clone(), cx);
                        this.merge_base = read.between.merge_base_shown();
                        let source = read.between.source(Some(commits_spec.clone()), None);
                        let shown = ShownDiff::new(read.doc, read.previewed, Selection::All, source, branch.or_else(|| this.branch_compared()));
                        if *this.part_shown() == Selection::All || this.selection == Selection::All {
                            this.show(shown, cx);
                            if !stale {
                                this.take_comments_ahead(cx);
                            }
                            this.follow_views(cx);
                        } else {
                            // A part of it was picked and read first: kept for "All changes".
                            this.aside = Some(Aside { shown, left: None });
                        }
                        // Listed again meanwhile: by what the refs are now.
                        let ends = (!this.refresh_all).then_some(read.between.ends);
                        let listed = coming.is_some() && (this.commits_reading || matches!(this.commits, CommitsState::Ready(_)));
                        if !listed || ends.is_none() {
                            this.load_commits(&commits_spec, ends, cx);
                        }
                        if std::mem::take(&mut this.read_again) {
                            this.refresh_diff(cx);
                        }
                        // In what is read again, if it is.
                        this.apply_pending_target(cx);
                    }
                    Err(_) if this.subject.is_none() => {
                        // Last session's diff, started before the repository was read: the
                        // comparison may resolve differently now, so let `load_repo` decide.
                        this.loaded_spec = None;
                        return;
                    }
                    Err(e) => {
                        this.state = LoadState::Failed(load_reason(e).into());
                        this.show(ShownDiff::default(), cx);
                        this.commits = CommitsState::Failed("".into());
                    }
                }
                // For what isn't shown, they are read once it is.
                this.drop_comments_ahead();
                cx.emit(ReviewEvent::DiffLoaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads what goes with the comparison on its way, if it is known what that is between and of
    /// which branch: its commits, and then its comments.
    pub(crate) fn read_beside(&mut self, cx: &mut Context<Self>) {
        let Some(ends) = self.coming.as_ref().map(|b| b.ends.clone()).filter(|_| self.subject.is_some()) else { return };
        let Some(spec) = self.loaded_spec.clone() else { return };
        if matches!(self.commits, CommitsState::Loading) {
            if !self.commits_reading {
                self.load_commits(&spec, Some(ends), cx);
            }
        } else if self.comments.stale {
            self.load_comments(cx);
        }
    }

    /// A read of the diff shown again, if on its way, is of no use now: what waits for it doesn't.
    fn drop_refresh(&mut self) {
        self.diff_reads += 1;
        self.diff_reading = false;
        self.shown.again_once_read = false;
        (self.state_read, self.state_next) = (None, None);
    }

    /// Keeps the diff shown, on its way out, for an open palette that lists its files. Kept
    /// from the start, it would be copied when lines are shown meanwhile.
    pub(crate) fn keep_for_palette(&mut self) {
        if self.palette.is_some() && self.palette_diff.is_none() {
            self.palette_diff = self.shown.doc.as_ref().map(|d| (self.shown.serial, d.diff.clone()));
        }
    }

    /// Highlights what has come to show since the last lines were: a file unfolded, say, or what the
    /// view goes to. Its frame waits a moment for that, so that it isn't seen plain first.
    pub(crate) fn highlight_shown(&mut self, cx: &mut Context<Self>) {
        let goes = std::mem::take(&mut self.shown.goes);
        let Some(doc) = self.shown.doc.as_ref().filter(|d| d.highlight_pending()) else { return };
        let there = if goes { doc.highlight_down_to(self.lines_in_view(self.nav_y()).into_iter()) } else { Vec::new() };
        if !there.is_empty() || !self.shown.hl_running && !self.shown.hl_after_frame {
            self.start_highlighting(Some(there), cx);
        }
    }

    /// The lines of the diff in view when it is scrolled to `y`, each with its file.
    fn lines_in_view(&self, y: f32) -> Vec<(usize, u32)> {
        let Some(doc) = &self.shown.doc else { return Vec::new() };
        let rows = &doc.rows[self.shown.layout.visible(y, self.viewport_height(), 0)];
        let lines = rows.iter().filter(|r| r.kind == RowKind::Line).flat_map(|r| [r.index, r.right].map(|l| (r.file as usize, l)));
        lines.filter(|&(_, l)| l != NO_ROW).collect()
    }

    /// Highlights what the document still shows plain, in the background: a few hundred
    /// lines from the current file first, then the rest in larger batches, always
    /// continuing from wherever the view is; each hunk from where it is in its file, whose
    /// new side is read for it. Restarted when lines are added (a snapshot of the diff is
    /// what the job reads).
    pub(crate) fn highlight(&mut self, cx: &mut Context<Self>) {
        self.start_highlighting(None, cx);
    }

    /// `first`: what the next frame waits for, if it does; with nothing in it, the first lines that
    /// show plain.
    fn start_highlighting(&mut self, first: Option<Vec<Work>>, cx: &mut Context<Self>) {
        const WAIT: std::time::Duration = std::time::Duration::from_millis(60);
        const FIRST: u32 = 400;
        const BATCH: u32 = 8_000;
        self.hl_job += 1;
        self.shown.hl_running = false;
        let Some(doc) = self.shown.doc.as_ref().filter(|d| d.highlight_pending()) else { return };
        let (job, serial) = (self.hl_job, self.shown.serial);
        let (diff, lines) = (doc.diff.clone(), doc.diff.lines.len() as u32);
        let (repo, side) = (self.repo.clone(), self.new_side_of_shown());
        let executor = cx.background_executor().clone();
        // The new sides are read through what the first batch that wants one opens.
        let colour = move |batch: Vec<Work>, mut texts: Option<dv_core::snapshot::Texts>| {
            let (d, repo, side) = (diff.clone(), repo.clone(), side.clone());
            executor.spawn(async move {
                let wanted = dv_core::highlight::texts_wanted(&d, &batch);
                if texts.is_none() && !wanted.is_empty() && let Some(rev) = &side {
                    texts = dv_core::snapshot::Texts::open(&repo, rev.as_deref()).ok();
                }
                let read = texts.as_mut().map(|t| t.read(&wanted)).unwrap_or_default();
                let spans = dv_core::highlight::highlight_work_in(&d, &batch, &|p| read.get(p).map(String::as_str));
                (batch, spans, texts)
            })
        };
        let near = self.current_file().unwrap_or(0);
        let first = match first {
            Some(first) => {
                let first = if first.is_empty() { doc.highlight_first(near, FIRST_SCREEN_LINES) } else { first };
                cx.foreground_executor().block_with_timeout(WAIT, colour(first, None)).map_err(FutureExt::boxed_local)
            }
            None => Err(colour(doc.highlight_batch(near, FIRST), None).boxed_local()),
        };
        let first = first.map(|(batch, spans, texts)| {
            self.shown.doc.as_mut().expect("highlighted").apply_highlights(&batch, spans);
            texts
        });
        self.shown.hl_running = true;
        cx.spawn(async move |this, cx| {
            // A newer job's lines are the same lines: what was done is kept.
            let apply = |(batch, spans, texts): (Vec<Work>, _, _), cx: &mut gpui::AsyncApp| {
                let applied = this.update(cx, |this, cx| {
                    this.shown.doc.as_mut().filter(|_| this.shown.serial == serial)?.apply_highlights(&batch, spans);
                    cx.notify();
                    Some(())
                });
                applied.ok().flatten().map(|()| texts)
            };
            let mut texts = match first {
                Ok(texts) => Some(texts),
                Err(rest) => {
                    let first = rest.await;
                    crate::pause("colours").await;
                    apply(first, cx)
                }
            };
            while let Some(reader) = texts {
                let batch = this.update(cx, |this, _| {
                    let doc = this.shown.doc.as_ref().filter(|_| this.hl_job == job && this.shown.serial == serial)?;
                    let batch = doc.highlight_batch(this.current_file().unwrap_or(0), BATCH);
                    let fits = batch.iter().all(|w| !matches!(w, Work::Lines { lines: l, .. } if l.end > lines));
                    (fits && !batch.is_empty()).then_some(batch)
                });
                let Some(batch) = batch.ok().flatten() else { break };
                texts = apply(colour(batch, reader).await, cx);
            }
            this.update(cx, |this, _| this.shown.hl_running &= this.hl_job != job).ok();
        })
        .detach();
    }

    // ---- comparison ------------------------------------------------------------------

    /// Compares `cmp`, as picked: what was asked for before (a file from the command line, or a
    /// comparison waiting for the repository to be read) goes.
    pub fn set_comparison(&mut self, cmp: Comparison, cx: &mut Context<Self>) {
        (self.pending_target, self.pending_default, self.initial) = (None, false, None);
        self.give_up_look();
        self.compare(cmp, cx);
    }

    /// [`Review::set_comparison`], keeping a file asked for: it is looked for in that one.
    fn compare(&mut self, cmp: Comparison, cx: &mut Context<Self>) {
        let cmp = match &self.subject {
            Some(s) => {
                self.wants_wip = cmp.wants_wip(self.wants_wip, Some(&s.ref_context()));
                cmp.fit(&s.ref_context())
            }
            None => cmp,
        };
        if cmp != self.cmp || self.explicit.is_some() {
            self.cmp = cmp;
            self.explicit = None;
            self.reload(cx);
            cx.emit(ReviewEvent::ComparisonChanged);
        }
        cx.notify();
    }

    /// The preset compared: Custom for refs picked by hand.
    pub(crate) fn preset_shown(&self) -> Preset {
        if self.explicit.is_some() { Preset::Custom } else { self.cmp.preset }
    }

    pub fn pick_preset(&mut self, preset: Preset, cx: &mut Context<Self>) {
        if let Some(subject) = self.subject.as_ref().filter(|s| s.offers(preset)) {
            let cmp = self.at_preset(preset, subject);
            self.set_comparison(cmp, cx);
        }
    }

    /// What picking `preset` compares.
    pub(crate) fn at_preset(&self, preset: Preset, subject: &Subject) -> Comparison {
        Comparison { include_wip: self.wants_wip, ..Comparison::new(preset) }.fit(&subject.ref_context())
    }

    /// Whether uncommitted files are compared too, where that can be set: the target is what is checked out
    /// here.
    pub(crate) fn wip(&self) -> Option<bool> {
        let (info, subject) = (self.info.as_ref()?, self.subject.as_ref()?);
        let Some(e) = &self.explicit else {
            return self.cmp.can_include_wip(&subject.ref_context()).then_some(self.cmp.include_wip);
        };
        match &e.target {
            Target::WorkingTree => subject.checked_out.then_some(true),
            Target::Rev(r) => is_here(r, info, subject).then_some(false),
        }
    }

    /// Refs picked by hand, as there are files on disk for them now.
    pub(crate) fn at_hand(&self, spec: DiffSpec) -> DiffSpec {
        let (Some(info), Some(subject)) = (&self.info, &self.subject) else { return spec };
        with_own_wip(spec, info, subject)
    }

    /// Whether the sides have local and remote spellings: a preset's refs, not explicit
    /// refs or the working tree.
    pub fn has_locs(&self) -> bool {
        self.explicit.is_none() && self.cmp.preset != Preset::Uncommitted
    }

    pub fn toggle_loc(&mut self, base: bool, cx: &mut Context<Self>) {
        let shown = self.cmp.shown_locs();
        self.set_loc(base, if base { shown.0 } else { shown.1 }.toggled(), cx);
    }

    /// Whether that side can be the branch at `loc`: there is one.
    pub fn has_loc(&self, base: bool, loc: Loc) -> bool {
        self.has_locs() && self.subject.as_ref().is_some_and(|s| s.has_side(self.cmp, base, loc))
    }

    pub fn set_loc(&mut self, base: bool, loc: Loc, cx: &mut Context<Self>) {
        if self.has_loc(base, loc) {
            let cmp = Comparison { include_wip: self.wants_wip, ..self.cmp };
            self.set_comparison(if base { cmp.set_base_loc(loc) } else { cmp.set_target_loc(loc) }, cx);
        }
    }

    pub fn set_merge_base(&mut self, merge_base: bool, cx: &mut Context<Self>) {
        if let Some(e) = &self.explicit {
            let spec = DiffSpec { merge_base, ..e.clone() };
            return self.set_explicit(spec, cx);
        }
        let cmp = Comparison { merge_base, ..self.cmp };
        self.set_comparison(cmp, cx);
    }

    /// Whether base and target can trade places: a preset that allows it, or explicit refs
    /// (not the working tree).
    pub fn can_swap(&self) -> bool {
        match &self.explicit {
            Some(e) => matches!(e.target, Target::Rev(_)),
            None => self.cmp.can_swap(),
        }
    }

    pub fn swap(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &self.explicit {
            if let Target::Rev(t) = &e.target {
                let spec = DiffSpec { base: t.clone(), target: Target::Rev(e.base.clone()), wip_of: None, ..e.clone() };
                self.set_explicit(spec, cx);
            }
            return;
        }
        if self.cmp.can_swap() {
            let cmp = Comparison { swapped: !self.cmp.swapped, include_wip: self.wants_wip, ..self.cmp };
            self.set_comparison(cmp, cx);
        }
    }

    pub fn toggle_wip(&mut self, cx: &mut Context<Self>) {
        let (Some(on), Some(subject)) = (self.wip(), &self.subject) else { return };
        let Some(e) = &self.explicit else {
            return self.set_comparison(Comparison { include_wip: !on, ..self.cmp }, cx);
        };
        let (target, wip_of) = match &e.target {
            Target::WorkingTree => (Target::Rev(e.wip_of.clone().unwrap_or_else(|| subject.revs.branch.clone())), None),
            Target::Rev(r) => (Target::WorkingTree, Some(r.clone())),
        };
        let spec = DiffSpec { target, wip_of, ..e.clone() };
        self.wants_wip = !on;
        self.set_explicit(spec, cx);
    }

    pub fn toggle_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.compare_open;
        self.close_overlays(cx);
        self.compare_open = open;
        // Not left with a field that is gone.
        window.focus(&self.diff_focus, cx);
        cx.notify();
    }

    /// The remote Fetch fetches: of explicit refs, that of a remote's branch compared (the
    /// target's, else the base's), else that of the branch the target names; else the branch
    /// reviewed's.
    pub(crate) fn fetch_remote(&self) -> Option<String> {
        let info = self.info.as_ref()?;
        if let Some(e) = &self.explicit {
            let target = match &e.target {
                Target::Rev(t) => Some(t.as_str()),
                Target::WorkingTree => None,
            };
            if let Some(r) = target.and_then(|t| remote_of(info, t)).or_else(|| remote_of(info, &e.base)) {
                return Some(r);
            }
            if let Some(b) = target.and_then(|t| local_branch(info, t))
                && let Some(r) = b.upstream_remote.clone().filter(|r| info.remotes.contains(r))
            {
                return Some(r);
            }
        }
        self.subject.as_ref().map(|s| s.remote.clone()).or_else(|| info.remote.clone())
    }

    /// A working tree read found another branch checked out than the repository was read with
    /// (checked out from a terminal meanwhile, the app in front): the repository is read again,
    /// for that branch to be compared and take comments. Once for each such branch, should the
    /// two never agree.
    pub(crate) fn catch_up_checkout(&mut self, read: Option<dv_core::repo::Head>, cx: &mut Context<Self>) {
        let (Some(head), Some(info)) = (read, self.info.as_ref()) else { return };
        let linked = info.linked.as_deref();
        let on = dv_core::comments::branch_on(&head, linked);
        if on == dv_core::comments::branch_on(&info.head, linked) {
            self.caught_up_to = None;
        } else if self.caught_up_to.as_ref() != Some(&on) {
            self.caught_up_to = Some(on);
            self.load_repo(false, cx);
        }
    }

    /// When the remote Fetch fetches was last fetched, if known.
    pub(crate) fn fetched(&self) -> Option<SystemTime> {
        self.fetch_times.get(&self.fetch_remote()?).copied()
    }

    /// Whether there is a remote to fetch from; not known while the repository is first read.
    pub(crate) fn has_remote(&self) -> Option<bool> {
        match &self.info {
            Some(info) => Some(info.remote.is_some()),
            None => (!self.reading_repo).then_some(false),
        }
    }

    /// What is said of the remote that Fetch fetches.
    pub(crate) fn fetch_note(&self) -> String {
        match (&self.fetch, self.fetch_remote(), self.fetched()) {
            (FetchState::Running, ..) => "Fetching…".to_owned(),
            (FetchState::Failed(e, _), ..) => format!("Fetch failed: {e}"),
            (FetchState::Idle, Some(_), Some(t)) => format!("Fetched {}", dv_core::when::ago(t)),
            (FetchState::Idle, ..) => "Never fetched".to_owned(),
        }
    }

    /// `git fetch` of the remote the branch reviewed is on, then a fresh look at the refs and
    /// the diff.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        if self.has_remote() != Some(true) {
            return;
        }
        let Some(remote) = self.fetch_remote() else { return };
        if matches!(self.fetch, FetchState::Running) {
            return;
        }
        self.fetch = FetchState::Running;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let done = {
                let remote = remote.clone();
                cx.background_executor().spawn(async move { repo::fetch(&repo, &remote) }).await
            };
            this.update(cx, |this, cx| {
                this.fetch = match done {
                    Ok(fetched) => {
                        // FETCH_HEAD's time comes with the reload below.
                        this.fetch_times.insert(remote.clone(), SystemTime::now());
                        this.say_done(fetch_result(&remote, fetched).into(), cx);
                        FetchState::Idle
                    }
                    Err(e) => FetchState::Failed(e.reason().into(), SystemTime::now()),
                };
                if let FetchState::Failed(e, _) = &this.fetch {
                    this.say(format!("Fetch failed: {e}").into(), cx);
                }
                this.load_repo(false, cx);
                cx.emit(ReviewEvent::Fetched);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Call after folding changed the document's rows.
    pub fn rows_changed(&mut self) {
        let cols = self.wrap_cols(false).zip(self.wrap_cols(true));
        self.shown.wrapped_w = if cols.is_some() { self.area_w } else { 0. };
        self.shown.file_cols.clear();
        if let Some(doc) = &self.shown.doc {
            self.comments.place(doc, &self.shown.sel, self.aside.as_ref());
        }
        self.measure_previews();
        self.ruler.invalidate();
        if let Some(doc) = &self.shown.doc {
            self.shown.trailing = if self.file.is_some() { Vec::new() } else { crate::context::trailing_rows(doc, &self.shown.trailing_done) };
            if cols.is_some() {
                self.shown.widths.measure(doc);
            }
            let wrap = cols.map(|(full, split)| diff_pane::Wrap { split, full, widths: &self.shown.widths });
            self.shown.layout = diff_pane::layout(doc, self.one_file.then_some(self.shown.view_file), &self.shown.trailing, &self.comments.slots, wrap, self.file.is_some(), |file, ix| self.shown.previews.height(file, ix));
            self.shown.laid_out_for = Some((self.wrap, crate::theme::metrics()));
        }
        self.remap_selection();
    }

    /// [`Review::rows_changed`] when only row heights changed (rows keep their indices):
    /// what is on screen, and where a glide is going, stay put.
    pub fn heights_changed(&mut self) {
        if self.shown.layout.is_empty() {
            return self.rows_changed();
        }
        let anchor = |l: &Layout, y: f32| {
            let r = l.row_at(y);
            (r, y - l.top(r))
        };
        let cur = self.scroll_y();
        // What is behind the header isn't on screen.
        let head = self.head_h();
        let (row, off) = anchor(&self.shown.layout, cur + head);
        // In a flowing run only one side can stay: the one written on, or with a visible selection,
        // whose logical row can be well above the viewport.
        let flowing = |at: usize, side: SelSide| self.cell_bounds(at, side).map(|(dy, h)| ((at, side == SelSide::Old, self.shown.layout.top(at) + dy - cur), h));
        let written = self.written_at().and_then(|(row, side)| Some(flowing(row, side)?.0));
        let selected = self.shown.text_sel.and_then(|sel| {
            let (at, h) = flowing(sel.head.row as usize, sel.side)?;
            (at.2 + h > self.head_h() && at.2 < self.viewport_height()).then_some(at)
        });
        let visible = written.or(selected).or_else(|| self.visible_block(cur + self.head_h()).map(|(r, base, top)| (r, base, top - cur)));
        let target = self.shown.glide.as_ref().map(|g| anchor(&self.shown.layout, g.to));
        let held = self.held_file();
        let glide = self.shown.glide.take();
        self.rows_changed();
        let held_at = self.scroll_held(cur);
        let anchored = held_at.or_else(|| {
            let (at, base, y) = visible?;
            Some(self.shown.layout.top(at) + self.block_offset(at, base) - y)
        });
        let y = anchored.unwrap_or_else(|| self.shown.layout.top(row) + off.min(self.shown.layout.height(row)) - head).clamp(0., self.max_scroll());
        self.diff_scroll.set_offset(point(px(0.), px(-y)));
        if held_at.is_some() {
            self.left_holding();
        }
        if let (Some(mut g), Some((row, off))) = (glide, target) {
            g.from += y - cur;
            g.last = y;
            g.to = (self.shown.layout.top(row) + off).clamp(0., self.max_scroll());
            self.shown.glide = Some(g);
        }
        self.still_at(held);
    }

    /// All files in one scroll, or one file at a time (starting with the current one).
    pub fn set_one_file(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.one_file {
            return;
        }
        self.settle_scroll();
        let file = self.current_file();
        let anchor = self.anchor();
        self.one_file = on;
        if let Some(f) = file {
            self.shown.view_file = f;
        }
        self.rows_changed();
        if let Some(f) = file {
            match anchor.filter(|a| a.file == f) {
                Some(anchor) => {
                    self.hold_at(anchor, Why::Relaid);
                    self.went_to(f);
                }
                None => {
                    self.file_to_top(f, cx);
                }
            }
        }
        cx.emit(ReviewEvent::LayoutChanged);
        cx.notify();
    }

    /// Side by side or unified, keeping the line at the top of the viewport in place.
    /// Shown again: what changed for every tab while it was out of sight.
    pub(crate) fn come_into_sight(&mut self, split: bool, one_file: bool, cx: &mut Context<Self>) {
        self.hidden = false;
        // Answers on screen have their moment again.
        self.seeing.clear();
        // Wrapped as it is now by the layout for these, if one is needed: not laid out again for it.
        self.wrap = crate::settings::settings(cx).word_wrap;
        self.set_split(split, cx);
        self.set_one_file(one_file, cx);
        self.settings_changed(cx);
    }

    pub fn set_split(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.split {
            return;
        }
        self.split = on;
        self.settle_scroll();
        self.relayout_at(self.anchor(), |doc| doc.set_layout(if on { DocLayout::Split } else { DocLayout::Unified }));
        cx.emit(ReviewEvent::LayoutChanged);
        cx.notify();
    }

    /// Rebuilds the diff's rows and their heights after `change`, keeping the line at the top
    /// of the viewport in place.
    pub fn relayout(&mut self, change: impl FnOnce(&mut DiffDocument)) {
        self.settle_scroll();
        self.relayout_at(self.top_anchor(), change);
    }

    /// [`Self::relayout`] with what is to stay where it was, seen before anything of it changed.
    pub(crate) fn relayout_at(&mut self, anchor: Option<Anchor>, change: impl FnOnce(&mut DiffDocument)) {
        let held = self.held_file();
        let scroll = self.scroll_y();
        let Some(doc) = self.shown.doc.as_mut() else { return };
        change(doc);
        self.lay_out_previews();
        self.rows_changed();
        self.set_scroll_y(scroll);
        if !self.stay_held(scroll) && let Some(anchor) = anchor {
            self.hold_at(anchor, Why::Relaid);
        }
        self.still_at(held);
    }

    /// The rows changed: `held`, the file gone to before, is still the current one if any of it
    /// is in view.
    pub(crate) fn still_at(&mut self, held: Option<usize>) {
        let Some((file, doc)) = held.zip(self.shown.doc.as_ref()) else { return };
        let rows = diff_pane::file_span(doc, file);
        let (top, end) = (self.shown.layout.top(rows.start), self.shown.layout.top(rows.end));
        let (from, to) = (self.nav_y(), self.nav_y() + self.viewport_height());
        // Folded at the top, it is no more than its header.
        if top < to && (top > from - 0.5 || end > from + self.head_h()) {
            self.went_to(file);
        }
    }

    /// Font sizes or wrapping changed: every list's row heights follow.
    fn settings_changed(&mut self, cx: &mut Context<Self>) {
        let s = crate::settings::settings(cx);
        (self.wrap, self.smooth) = (s.word_wrap, s.smooth_scroll);
        let hidden = s.hidden_files.clone();
        if !self.smooth {
            self.settle_scroll();
        }
        // Colours and scrolling only need drawing again; wrapping and sizes a new layout: of the
        // lists at once (one can be shown beside another tab), of the diff when it is in sight.
        let key = (s.word_wrap, crate::theme::metrics());
        if !self.hidden && self.shown.laid_out_for != Some(key) {
            self.settle_scroll();
            self.relayout_at(self.anchor(), |_| {});
        }
        if self.laid_out_for != Some(key) {
            self.laid_out_for = Some(key);
            self.shown.tree_layout = crate::side_panel::tree_layout(self.shown.tree_rows.len());
            self.results_layout = crate::side_panel::results_layout(&self.search);
            self.commit_rows_changed();
            if let Some(h) = self.all_hits.as_mut() {
                h.relayout();
            }
        }
        self.hide_kinds(&hidden, cx);
        if !self.hidden {
            self.preview_by_default(s.markdown_preview);
        }
        cx.notify();
    }

    /// In one-file mode, shows the file `row` belongs to; whether that changed the file.
    pub(crate) fn show_file_of_row(&mut self, row: usize) -> bool {
        if !self.one_file {
            return false;
        }
        let Some(file) = self.shown.doc.as_ref().and_then(|d| d.rows.get(row)).map(|r| r.file as usize) else { return false };
        if file == self.shown.view_file {
            return false;
        }
        self.shown.view_file = file;
        self.rows_changed();
        self.set_scroll_y(0.);
        true
    }

    pub fn refresh_tree(&mut self) {
        if let (Some(tree), Some(doc)) = (&self.shown.tree, &self.shown.doc) {
            self.shown.tree_rows = tree.rows(&doc.diff, &self.closed_dirs());
            self.shown.tree_layout = crate::side_panel::tree_layout(self.shown.tree_rows.len());
        }
    }

    // ---- scrolling -------------------------------------------------------------------

    pub fn scroll_y(&self) -> f32 {
        crate::vlist::scroll_top(
            f32::from(self.diff_scroll.offset().y),
            self.content_height(),
            f32::from(self.diff_scroll.bounds().size.height),
        )
    }

    pub fn viewport_height(&self) -> f32 {
        f32::from(self.diff_scroll.bounds().size.height).max(1.)
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height() - self.viewport_height()).max(0.)
    }

    /// Height of everything the diff scrolls through.
    pub fn content_height(&self) -> f32 {
        // A picture fills its tab.
        let below = if self.whole_picture().is_some() { 0. } else { diff_pane::BOTTOM_PAD };
        self.shown.layout.total() + self.end_height() + below
    }

    /// Scrolls to `y` now (ending any animated scroll).
    pub fn set_scroll_y(&mut self, y: f32) {
        self.shown.glide = None;
        self.diff_scroll.set_offset(point(px(0.), px(-y.clamp(0., self.max_scroll()))));
    }

    /// [`Review::set_scroll_y`], to somewhere else in the diff.
    pub(crate) fn jump_to(&mut self, y: f32) {
        self.set_scroll_y(y);
        self.shown.goes = true;
    }

    /// Scrolls to `y` smoothly; another call while it runs retargets it.
    pub fn glide_to(&mut self, y: f32) {
        let to = y.clamp(0., self.max_scroll());
        if !self.smooth {
            return self.jump_to(to);
        }
        let from = self.scroll_y();
        self.shown.goes = true;
        self.shown.glide = crate::vlist::Glide::new(from, to, std::time::Instant::now());
        if self.shown.glide.is_none() {
            self.set_scroll_y(to);
        }
    }

    /// Where the diff is scrolled to, or is gliding to: what navigation starts from.
    pub fn nav_y(&self) -> f32 {
        self.shown.glide.as_ref().map_or_else(|| self.scroll_y(), |g| g.to)
    }

    /// Ends an animated scroll at its destination (before changing the layout).
    pub fn settle_scroll(&mut self) {
        if let Some(g) = self.shown.glide.take() {
            self.set_scroll_y(g.to);
        }
    }

    /// Row at the top of the viewport (or where it is gliding to), below the sticky file
    /// header.
    pub fn top_row(&self) -> usize {
        self.shown.layout.row_at(self.nav_y() + self.head_h())
    }

    /// Scrolls so `row` sits at the top, under the sticky header unless it is a file header.
    pub fn scroll_to_row(&mut self, row: usize) {
        let other_file = self.show_file_of_row(row);
        let Some(doc) = &self.shown.doc else { return };
        let under_header = if doc.rows[row].kind == RowKind::FileHeader { 0. } else { self.head_h() };
        let y = self.shown.layout.top(row) - under_header;
        if other_file { self.jump_to(y) } else { self.glide_to(y) }
    }

    /// Scrolls `row` into view, centered if it was off screen.
    pub fn reveal_row(&mut self, row: usize) {
        self.reveal_in_row(row, None);
    }

    /// [`Review::reveal_row`], or only the part of it that starts `part.0` down and is `part.1`
    /// high.
    pub(crate) fn reveal_in_row(&mut self, row: usize, part: Option<(f32, f32)>) {
        self.shown.pending_line = None;
        let other_file = self.show_file_of_row(row);
        let notes = self.comments.slot(row).map_or(0., |s| s.h);
        let (down, high) = part.unwrap_or((0., self.shown.layout.height(row) - notes));
        let top = self.shown.layout.top(row) + down;
        let y = self.nav_y();
        let h = self.viewport_height();
        if top < y + self.head_h() || top + high > y + h {
            if other_file { self.jump_to(top - h / 2.) } else { self.glide_to(top - h / 2.) }
        }
    }

    /// The file being read: the one in the middle of the view, or the file last gone to,
    /// while the view is where that left it.
    pub fn current_file(&self) -> Option<usize> {
        let (max, half) = (self.max_scroll(), self.viewport_height() / 2.);
        // The middle doesn't get to the files at the diff's ends: near them it moves on to the
        // edge of the view.
        let near = (half / 2.).min(max / 2.);
        let y = self.nav_y();
        let off = |from_end: f32| if from_end < near { half * (1. - from_end / near) } else { 0. };
        let middle = if max <= 0. { 0. } else { half - off(y) + off(max - y) };
        self.file_at(middle)
    }

    /// The file `down` the view, or the one last gone to, while the view is where that left it.
    fn file_at(&self, down: f32) -> Option<usize> {
        let doc = self.shown.doc.as_ref()?;
        if doc.rows.is_empty() {
            return None;
        }
        if self.one_file {
            return Some(self.shown.view_file);
        }
        Some(self.held_file().unwrap_or_else(|| doc.file_at_row(self.shown.layout.row_at(self.nav_y() + down))))
    }

    /// The file last gone to, while the view is where that left it.
    pub(crate) fn held_file(&self) -> Option<usize> {
        let (doc, (file, y, header)) = (self.shown.doc.as_ref()?, self.shown.nav_file?);
        let there = doc.is_shown(file) && (self.nav_y() - y).abs() < 0.5 && (self.shown.layout.top(doc.file_rows[file] as usize) - header).abs() < 0.5;
        there.then_some(file)
    }

    /// Whether `row` is on screen, or what it has on `side` where the sides go on by themselves,
    /// below the sticky header.
    pub fn row_on_screen(&self, row: usize, side: SelSide) -> bool {
        let (top, bottom) = (self.nav_y() + self.head_h(), self.nav_y() + self.viewport_height());
        let (dy, h) = self.cell_bounds(row, side).unwrap_or((0., self.shown.layout.height(row)));
        let y = self.shown.layout.top(row) + dy;
        // Rows of files not shown one at a time take no room.
        self.shown.layout.height(row) > 0. && y < bottom && y + h > top
    }

    /// Goes to `file` and outlines it for a moment; a file the filter hides stays hidden.
    pub fn go_to_file(&mut self, file: usize, cx: &mut Context<Self>) {
        if self.file_to_top(file, cx) {
            self.shown.flash = Some(crate::flash::Flash::file(file));
        }
    }

    /// Scrolls `file`'s header to the top (as far as it goes), if the file is shown.
    fn file_to_top(&mut self, file: usize, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.shown.doc.as_ref().filter(|d| d.is_shown(file)) else { return false };
        let row = doc.file_rows[file] as usize;
        self.shown.pending_line = None;
        self.scroll_to_row(row);
        self.went_to(file);
        cx.notify();
        true
    }

    /// `file` is the current one until the view moves.
    pub(crate) fn went_to(&mut self, file: usize) {
        if let Some(doc) = &self.shown.doc {
            self.shown.nav_file = Some((file, self.nav_y(), self.shown.layout.top(doc.file_rows[file] as usize)));
        }
    }

    fn step_file(&mut self, forward: bool, cx: &mut Context<Self>) {
        // From the one at the top, not the current one: no file is passed over.
        let (Some(doc), Some(file)) = (&self.shown.doc, self.file_at(0.)) else { return };
        let pos = doc.position[file] as i64;
        // Going back from inside a file first returns to its own header.
        let own_header = doc.file_rows[file] as usize;
        let target = if !forward && self.shown.layout.top(own_header) < self.nav_y() - 0.5 {
            pos
        } else {
            pos + if forward { 1 } else { -1 }
        };
        if let Some(&f) = usize::try_from(target).ok().and_then(|t| doc.order.get(t)) {
            self.go_to_file(f as usize, cx);
        }
    }

    /// Whether a line of `row` was added or removed.
    pub(crate) fn is_change(&self, row: usize) -> bool {
        let Some(doc) = &self.shown.doc else { return false };
        if let Some(r) = doc.read_row(row) {
            return r.is_change();
        }
        let r = doc.rows[row];
        let changed = |l: u32| l != NO_ROW && matches!(doc.diff.lines[l as usize].kind, dv_core::model::LineKind::Added | dv_core::model::LineKind::Removed);
        r.kind == RowKind::Line && (changed(r.index) || changed(r.right))
    }

    /// The row after those of the hunk that row `row` is in.
    fn hunk_end(&self, row: usize) -> usize {
        let Some(doc) = &self.shown.doc else { return row };
        (row + 1..doc.rows.len()).find(|&r| doc.rows[r].kind == RowKind::FileHeader || doc.starts_change(r)).unwrap_or(doc.rows.len())
    }

    /// Where the hunk with its header at `row` is gone to: there, or, with so many lines shown over
    /// its first change that the view would end before it, at the last of those.
    fn hunk_start(&self, row: usize) -> usize {
        let Some(first) = (row..self.hunk_end(row)).find(|&r| self.is_change(r)) else { return row };
        let in_view = self.shown.layout.top(first) + self.shown.layout.height(first) <= self.shown.layout.top(row) - self.head_h() + self.viewport_height();
        if in_view { row } else { first.saturating_sub(3).max(row) }
    }

    fn step_hunk(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.shown.doc.as_ref().filter(|d| !d.rows.is_empty()) else { return };
        let cur = if self.one_file {
            if !doc.is_shown(self.shown.view_file) {
                return;
            }
            // Other files' rows have no height: the row at the top can be any of them.
            let span = diff_pane::file_span(doc, self.shown.view_file);
            self.top_row().clamp(span.start, span.end - 1)
        } else {
            self.top_row()
        };
        let is_hunk = |r: usize| doc.starts_change(r);
        let (y, view, line) = (self.nav_y(), self.viewport_height(), metrics().line_h);
        let bottom = |r: usize| self.shown.layout.top(r) + self.shown.layout.height(r);
        // What the view hasn't room for of the hunk at its top comes first: a page of it, or
        // further if there is no change in that, but not past where its last one is in view.
        if forward {
            let end = self.hunk_end(cur);
            let mut below = (cur..end).filter(|&r| self.is_change(r) && bottom(r) > y + view + 0.5);
            if let Some(next) = below.next() {
                let last = below.next_back().unwrap_or(next);
                let page = y + (view - self.head_h() - 2. * line).max(line);
                let next = self.shown.layout.top(next.saturating_sub(3).max(cur)) - self.head_h();
                self.glide_to(page.max(next).min(bottom((last + 3).min(end - 1)) - view));
                return cx.notify();
            }
        }
        let found = if forward {
            (cur + 1..doc.rows.len()).find(|&r| is_hunk(r))
        } else {
            (0..cur).rev().filter(|&r| is_hunk(r)).find(|&r| self.hunk_start(r) < cur)
        };
        let before = (self.nav_y(), self.shown.view_file);
        if let Some((hunk, file)) = found.map(|r| (r, doc.rows[r].file as usize)) {
            self.scroll_to_row(self.hunk_start(hunk));
            // Of a file that wasn't shown, the rows have their heights only now.
            if self.shown.view_file != before.1 {
                self.set_scroll_y(self.shown.layout.top(self.hunk_start(hunk)) - self.head_h());
            }
            self.went_to(file);
        }
        // Nowhere left to scroll (end of a file or of the diff): the next file instead.
        if (self.nav_y(), self.shown.view_file) == before && self.one_file {
            self.step_file(forward, cx);
        }
        cx.notify();
    }

    // ---- editor ----------------------------------------------------------------------

    /// The file on disk for `file`, when the reviewed side is this worktree's checkout.
    pub fn editor_path(&self, file: usize) -> Option<PathBuf> {
        let f = self.shown.doc.as_ref()?.diff.files.get(file)?;
        f.new_path.as_ref().and_then(|p| Some(self.checkout()?.join(p)))
    }

    /// The worktree, when what is shown is its checkout: the text shown, while another is read
    /// (of another comparison, or a file's other revision).
    pub(crate) fn checkout(&self) -> Option<&Path> {
        let info = self.info.as_ref()?;
        let subject = self.subject.as_ref()?;
        let target_is_checkout = match self.version(false)?.rev {
            None => true,
            Some(r) => subject.checked_out && (r == subject.revs.branch && !info.rebasing || r == "HEAD"),
        };
        // A single commit's lines needn't match the file on disk.
        let on_disk = !matches!(self.shown.sel, Selection::Commit(_));
        (on_disk && target_is_checkout).then_some(info.root.as_path())
    }

    /// New-side line at the top of the viewport within `file` (or its first hunk); of a deleted
    /// file, the old one.
    pub fn current_line(&self, file: usize) -> Option<u32> {
        let doc = self.shown.doc.as_ref()?;
        let deleted = doc.diff.files[file].new_path.is_none();
        // One not laid out (hidden) is at where its changes start.
        let top = || {
            let row = self.top_row();
            self.row_on_side(row, if deleted { SelSide::Old } else { SelSide::New }, self.nav_y() + self.head_h()).unwrap_or(row)
        };
        let from = if doc.is_shown(file) { top().max(doc.file_rows[file] as usize) } else { doc.rows.len() };
        let in_view = (from..doc.rows.len())
            .take_while(|&r| doc.rows[r].file as usize == file)
            // On the new side; there is none of a removed one.
            .map(|r| crate::comments::numbers(doc, r))
            .map(|(old, new)| if deleted { old } else { new })
            .find(|&n| n > 0);
        in_view.or_else(|| doc.diff.files[file].hunks.first().map(|h| if deleted { h.old_start } else { h.new_start }))
    }

    pub fn open_in_editor(&mut self, file: usize, line: Option<u32>, cx: &mut Context<Self>) {
        let Some(f) = self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let line = line.or_else(|| f.hunks.first().map(|h| h.new_start));
        if let Some(path) = f.new_path.clone() {
            self.edit(&path, line, cx);
        }
    }

    /// Opens the file at `rel` in the editor, if what is shown is what is on disk.
    fn edit(&mut self, rel: &str, line: Option<u32>, cx: &mut Context<Self>) {
        let Some(path) = self.checkout().map(|root| root.join(rel)) else { return };
        // Edits of the file by hand count.
        crate::settings::reread(cx);
        let s = crate::settings::settings(cx);
        let begun = self.begin("Opening in the editor…", cx);
        let opened = cx.background_executor().spawn(async move { crate::editor::open(&s, &path, line.unwrap_or(1)) });
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            crate::pause("open").await;
            this.update(cx, |this, cx| {
                this.end(begun, cx);
                if let Err(e) = opened {
                    this.say(format!("Editor: {e}").into(), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// What is going on and shows nowhere else, with its number.
    fn under_way(&self) -> Option<(u64, SharedString)> {
        let line = || self.shown.pending_line.map(|_| (u64::MAX, "Loading lines…".into()));
        self.under_way.last().cloned().or_else(line)
    }

    /// Says that `what` is going on, once it takes long, until [`Review::end`] is told of the number.
    pub(crate) fn begin(&mut self, what: impl Into<SharedString>, cx: &mut Context<Self>) -> u64 {
        self.begun += 1;
        self.under_way.push((self.begun, what.into()));
        cx.notify();
        self.begun
    }

    pub(crate) fn end(&mut self, begun: u64, cx: &mut Context<Self>) {
        self.under_way.retain(|(n, _)| *n != begun);
        cx.notify();
    }

    /// Shows `notice`, of something that went wrong or couldn't be done, for a few seconds.
    pub fn say(&mut self, notice: SharedString, cx: &mut Context<Self>) {
        self.notice_done = false;
        self.show_notice(notice, cx);
    }

    /// Shows `notice`, of something done, for a few seconds.
    pub fn say_done(&mut self, notice: SharedString, cx: &mut Context<Self>) {
        self.notice_done = true;
        self.show_notice(notice, cx);
    }

    fn show_notice(&mut self, notice: SharedString, cx: &mut Context<Self>) {
        self.notice = Some(notice);
        self.notice_leaving = None;
        self.notice_count += 1;
        let count = self.notice_count;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
            this.update(cx, |this, cx| {
                // Another one since, the same words too, has its own time.
                if this.notice_count == count {
                    this.dismiss_notice(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Lets the notice go: it sinks out of view, then is gone.
    fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        let Some(notice) = self.notice.take() else { return };
        let count = self.notice_count;
        self.notice_leaving = Some((notice, self.notice_done, count));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::ui::TOAST_LEAVES).await;
            this.update(cx, |this, cx| {
                if this.notice_leaving.as_ref().is_some_and(|l| l.2 == count) {
                    this.notice_leaving = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    // ---- search ----------------------------------------------------------------------

    fn on_search_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                if q != self.query {
                    self.query = q;
                    self.query_changed(cx);
                    cx.notify();
                }
            }
            InputEvent::PressEnter { shift, .. } => self.step_match(!*shift, window, cx),
            _ => {}
        }
    }

    /// Ends the search: an empty field, and no results or highlights.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Setting the field's value emits no change: the search follows here.
        self.search_input.update(cx, |s, cx| s.set_value("", window, cx));
        if !self.query.is_empty() {
            self.query.clear();
            self.query_changed(cx);
        }
        cx.notify();
    }

    /// Searches for the selected text, if there is some; its match is the current one.
    pub(crate) fn search_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = self.selected_in_line() else { return };
        self.set_query_text(&literal(&selected.text, self.search_opts), window, cx);
        // A search of all commits has matches of its own.
        if !self.searching_all_commits() {
            self.once_found(Place::Panel, cx, move |r, _| {
                if let Some(ix) = selected.among(&r.search) {
                    r.current_match = Some(ix);
                    r.reveal_result(ix);
                }
            });
        }
    }

    /// Sets the search field's text and searches.
    pub fn set_query_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |s, cx| s.set_value(text, window, cx));
        if self.query != text {
            self.query = text.to_owned();
            self.query_changed(cx);
        }
        cx.notify();
    }

    /// Searches again: every match is highlighted, none is current (Enter goes to the
    /// first) and the diff stays where it is.
    pub fn rerun_search(&mut self, cx: &mut Context<Self>) {
        self.current_match = None;
        // The files beside a file stay where they are, and so do the results of all commits.
        if (self.file.is_none() || self.showing_results()) && !self.searching_all_commits() {
            self.side_scroll.to_top();
        }
        let re = matcher(&self.query, self.search_opts);
        self.search_error = re.is_err();
        let files = What::Files(self.shown.doc.as_ref().map(|d| d.order.clone()).unwrap_or_default());
        self.search_for(Place::Panel, re.ok().flatten(), self.search_opts, files, cx);
    }

    /// Takes what a search found, to list it.
    pub(crate) fn put_results(&mut self, found: SearchResult) {
        self.search = found;
        self.result_headers = self.search.files.iter().enumerate().map(|(s, f)| f.start + s as u32).collect();
        self.results_layout = crate::side_panel::results_layout(&self.search);
    }

    /// Goes to match `m` of the shown document, also when the search stopped before it.
    pub(crate) fn go_to_match(&mut self, m: Match, cx: &mut Context<Self>) {
        match self.search.matches.iter().position(|x| *x == m) {
            Some(ix) => self.select_match(ix, cx),
            None => self.reveal_line_match(m),
        }
    }

    /// What was found, in short: "3 / 12", "12 in 2 files".
    pub fn results_summary(&self) -> SharedString {
        let r = &self.search;
        if self.search_error {
            return "Invalid regex".into();
        }
        if self.searching.is_some() {
            return "…".into();
        }
        if r.matches.is_empty() {
            return "0 matches".into();
        }
        let total = count(r.matches.len(), r.more);
        match self.current_match {
            Some(i) => format!("{} / {total}", dv_core::doc::fmt_thousands(i as u64 + 1)),
            None => {
                let n = r.files.len();
                format!("{total} in {} {}", dv_core::doc::fmt_thousands(n as u64), if n == 1 { "file" } else { "files" })
            }
        }
        .into()
    }

    pub fn current(&self) -> Option<Match> {
        self.current_match.and_then(|i| self.search.matches.get(i).copied())
    }

    pub fn step_match(&mut self, forward: bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.searching_all_commits() {
            return self.step_hit(forward, cx);
        }
        if self.lists_found() {
            return self.step_found(forward, cx);
        }
        self.once_found(Place::Panel, cx, move |r, cx| {
            let n = r.search.matches.len();
            if n == 0 {
                return;
            }
            // Beside a file, its diff comes to the front.
            cx.emit(ReviewEvent::Jump(r.look()));
            r.select_match(step(r.current_match, forward, n), cx);
        });
    }

    /// n/N, ⌘G: the find bar's matches while it has a query, else the side panel's.
    pub fn step_any_match(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding() {
            return self.step_find(forward, window, cx);
        }
        match self.list_beside(cx) {
            Some(diff) => diff.update(cx, |r, cx| r.step_match(forward, window, cx)),
            None => self.step_match(forward, window, cx),
        }
    }

    pub fn select_match(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.current_match = Some(ix);
        self.reveal_match(ix);
        self.reveal_result(ix);
        cx.notify();
    }

    /// Scrolls the results list so match `ix` is visible.
    fn reveal_result(&mut self, ix: usize) {
        if self.searching_all_commits() {
            return;
        }
        let slot = self.search.files.partition_point(|f| (f.start + f.count) as usize <= ix);
        let row = ix + slot + 1;
        if row >= self.results_layout.len() {
            return;
        }
        let (top, bottom) = (self.results_layout.top(row), self.results_layout.top(row + 1));
        self.side_scroll.show(Wanted { top, bottom, at: At::Down(0.5) });
    }

    fn reveal_match(&mut self, ix: usize) {
        if let Some(m) = self.search.matches.get(ix).copied() {
            self.reveal_line_match(m);
        }
    }

    /// Scrolls match `m` into view, revealing its line if it is folded away.
    pub fn reveal_line_match(&mut self, m: Match) {
        let Some(doc) = self.shown.doc.as_mut() else { return };
        let hidden = doc.line_row(m.line).is_none();
        if doc.reveal_line(m.line).is_none() {
            return;
        }
        if hidden {
            self.rows_changed();
        }
        self.open_to_line(m.line);
        if let Some(row) = self.shown.doc.as_ref().and_then(|d| d.line_row(m.line)) {
            self.reveal_match_in_row(row as usize, m);
        }
    }

    pub fn reveal_match_in_row(&mut self, row: usize, m: Match) {
        if self.shown.doc.as_ref().is_some_and(|d| d.rows[row].kind == RowKind::Read) {
            return self.reveal_in_row(row, self.read_match_at(row, m));
        }
        // Of a wrapped line, the row the match starts on.
        let part = self.shown.doc.as_ref().and_then(|doc| {
            let cols = self.file_wrap_cols(doc.rows[row].file as usize)?;
            let line = doc.display_text(m.line as usize);
            let (_, map) = diff_pane::expand_tabs(line);
            let at = diff_pane::expanded_offset(line, map.as_deref(), m.start as usize);
            let k = diff_pane::line_breaks(doc, m.line as usize, cols).iter().filter(|&&b| b <= at).count();
            Some((k as f32 * metrics().line_h, metrics().line_h))
        });
        self.reveal_in_row(row, part);
        self.reveal_x(m.line, m.start, m.end);
    }

    pub fn toggle_search_opt(&mut self, f: impl FnOnce(&mut SearchOptions), cx: &mut Context<Self>) {
        f(&mut self.search_opts);
        if !self.query.is_empty() {
            self.query_changed(cx);
        }
        cx.notify();
    }

    // ---- folding ---------------------------------------------------------------------

    pub fn toggle_fold(&mut self, file: usize, cx: &mut Context<Self>) {
        self.settle_scroll();
        let scroll_y = self.scroll_y();
        let Some(doc) = self.shown.doc.as_mut() else { return };
        // Keep the file's header where it was on screen.
        let header_screen_y = self.shown.layout.top(doc.file_rows[file] as usize) - scroll_y;
        let folded = doc.is_folded(file);
        doc.set_folded(file, !folded);
        self.shown.header_kept = None;
        let header_row = doc.file_rows[file] as usize;
        self.rows_changed();
        let new_top = self.shown.layout.top(header_row);
        self.set_scroll_y(new_top - header_screen_y.max(0.));
        cx.notify();
    }

    /// F: folds the current file, or unfolds it. It stays the current one.
    pub fn fold_current(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.current_file() {
            self.toggle_fold(file, cx);
            self.went_to(file);
        }
    }

    /// ⇧F: folds all files; unfolds them once all are.
    fn fold_all(&mut self, cx: &mut Context<Self>) {
        if let Some(doc) = &self.shown.doc {
            self.set_all_folded(doc.folded_count() < doc.diff.files.len(), cx);
        }
    }

    pub fn toggle_card(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(doc) = self.shown.doc.as_mut() else { return };
        let open = doc.is_card_open(file);
        doc.set_card_open(file, !open);
        self.rows_changed();
        cx.notify();
    }

    pub fn set_all_folded(&mut self, folded: bool, cx: &mut Context<Self>) {
        let file = self.current_file();
        let Some(doc) = self.shown.doc.as_mut() else { return };
        doc.set_all_folded(folded);
        self.rows_changed();
        if let Some(f) = file {
            self.file_to_top(f, cx);
        }
        cx.notify();
    }

    pub fn toggle_dir(&mut self, path: &str, cx: &mut Context<Self>) {
        let key = self.viewed_key().unwrap_or_default();
        if self.filter.looks_for_paths() {
            if !self.found_closed.remove(path) {
                self.found_closed.insert(path.to_owned());
            }
        } else if self.closed_dirs().contains(path) {
            self.collapsed_dirs.remove(path);
            if self.viewed_dirs.contains(path) {
                self.opened_dirs.entry(key).or_default().insert(path.to_owned());
            }
        } else if !self.opened_dirs.get_mut(&key).is_some_and(|o| o.remove(path)) {
            self.collapsed_dirs.insert(path.to_owned());
        }
        self.refresh_tree();
        cx.emit(ReviewEvent::FoldersChanged);
        cx.notify();
    }

    pub fn set_all_dirs_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        let closed: HashSet<String> = self.shown.tree.iter().filter(|_| collapsed).flat_map(FileTree::dirs).map(|d| d.0).collect();
        if self.filter.looks_for_paths() {
            self.found_closed = closed;
        } else {
            let opened = if collapsed { HashSet::new() } else { self.viewed_dirs.clone() };
            self.opened_dirs.insert(self.viewed_key().unwrap_or_default(), opened);
            self.collapsed_dirs = closed;
        }
        self.refresh_tree();
        cx.emit(ReviewEvent::FoldersChanged);
        cx.notify();
    }

    // ---- palette ---------------------------------------------------------------------

    /// Closes the palette and the pickers: something else takes the keys, and left open they
    /// could only be closed with the mouse.
    pub fn close_overlays(&mut self, cx: &mut Context<Self>) {
        let open = self.palette.take().is_some()
            | self.ref_picker.take().is_some()
            | self.revision_picker.take().is_some()
            | std::mem::take(&mut self.compare_open)
            | std::mem::take(&mut self.filter_open);
        if open {
            cx.notify();
        }
    }

    pub fn open_palette(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        // A file's tab can go to another one, also while it shows none.
        if self.shown.doc.is_none() && self.file.is_none() {
            return;
        }
        self.close_overlays(cx);
        let current = self.current_file().zip(self.shown.doc.as_ref()).map(|(f, doc)| (f, doc.diff.files[f].path().to_owned()));
        if mode == Mode::Line && current.is_none() {
            return;
        }
        let version = self.version(false);
        let source = crate::palette::Source {
            repo: self.repo.clone(),
            rev: version.as_ref().map(|v| self.read_rev(v)),
            // In a file's own tab no file is a changed one.
            changed: self.shown.doc.as_ref().filter(|_| self.file.is_none()).map(Palette::file_entries).unwrap_or_default(),
            comparison: self.file.is_none(),
            comment: self.held_comment().is_some(),
            root: self.info.as_ref().map(|i| i.root.clone()),
            current,
        };
        // Its files are this diff's: another one may have replaced it meanwhile, where they are
        // found again by their paths (`keep_for_palette`).
        let serial = self.shown.serial;
        self.palette_diff = None;
        let palette = cx.new(|cx| Palette::new(source, mode, window, cx));
        cx.subscribe_in(&palette, window, move |this, _, ev: &PaletteEvent, window, cx| {
            this.palette = None;
            // Focus first, so actions a command dispatches start from the diff (and a
            // command can focus something else).
            window.focus(&this.diff_focus, cx);
            let same_diff = this.shown.serial == serial;
            let was = this.palette_diff.take().filter(|(s, _)| *s == serial);
            // File `f` of the diff it was opened on, in the one shown.
            let now = |this: &mut Review, f: usize, cx: &mut Context<Review>| {
                if same_diff {
                    return this.shown.doc.as_ref()?.diff.files.get(f).map(|_| f);
                }
                let file = was.as_ref()?.1.files.get(f)?;
                let (old, new) = (file.old_path.as_deref(), file.new_path.as_deref());
                let at = this.file_by_paths(old, new);
                if at.is_none() {
                    let path = new.or(old).unwrap_or_default();
                    this.say(format!("Not in this diff any more: {path}").into(), cx);
                }
                at
            };
            match ev {
                PaletteEvent::File(f, line) => {
                    if let Some(f) = now(this, *f, cx) {
                        cx.emit(ReviewEvent::Jump(this.look()));
                        match line {
                            Some(line) => this.go_to_line(f, *line, cx),
                            None => this.go_to_file(f, cx),
                        }
                    }
                }
                PaletteEvent::Line(file, line) => {
                    if let Some(file) = now(this, *file, cx) {
                        cx.emit(ReviewEvent::Jump(this.look()));
                        this.go_to_line(file, *line, cx)
                    }
                }
                PaletteEvent::OpenInEditor(path, line) => this.edit(path, *line, cx),
                // As the header's button opens it: a deleted one as it was.
                PaletteEvent::NewTab(_, Some(f), line) => {
                    if let Some(f) = now(this, *f, cx) {
                        this.open_whole(f, *line, true, cx)
                    }
                }
                PaletteEvent::NewTab(path, None, line) => match (this.changed_at(path), version.clone()) {
                    // Changed since it was listed.
                    (Some(f), _) => this.open_whole(f, *line, true, cx),
                    (None, Some(version)) => cx.emit(ReviewEvent::OpenFile { file: FileRef { path: path.clone(), version }, line: *line, keep: true, preview: None }),
                    (None, None) => {}
                },
                // Changed, but hidden.
                PaletteEvent::Other(path, line) if this.file.is_none() && this.shown.doc.as_ref().is_some_and(|d| d.diff.files.iter().any(|f| f.path() == path)) => {
                    this.show_file(path.clone(), *line, cx)
                }
                PaletteEvent::Other(path, line) => {
                    if let Some(version) = version.clone() {
                        cx.emit(ReviewEvent::OpenFile { file: FileRef { path: path.clone(), version }, line: *line, keep: false, preview: None });
                    }
                }
                PaletteEvent::Command(c) => c.run(this, window, cx),
                _ => {}
            }
            cx.notify();
        })
        .detach();
        let input = palette.read(cx).input.clone();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.palette = Some(palette);
        cx.notify();
    }

    /// The file of the diff shown at `path`: one there now, else the one deleted from it.
    pub(crate) fn changed_at(&self, path: &str) -> Option<usize> {
        let files = &self.shown.doc.as_ref().filter(|_| self.file.is_none())?.diff.files;
        files.iter().position(|f| f.new_path.as_deref() == Some(path)).or_else(|| {
            let mut gone = files.iter().enumerate().filter_map(|(i, f)| (f.new_path.is_none() && f.old_path.as_deref() == Some(path)).then_some(i));
            gone.next().filter(|_| gone.next().is_none())
        })
    }

    // ---- actions ---------------------------------------------------------------------

    fn register_actions(&self, el: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let el = el
            .on_action(cx.listener(|this, _: &GoToFile, window, cx| this.open_palette(Mode::Files, window, cx)))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| this.open_palette(Mode::Commands, window, cx)))
            .on_action(cx.listener(|this, _: &GoToLine, window, cx| this.open_palette(Mode::Line, window, cx)))
            .on_action(cx.listener(|this, _: &FetchOrReferences, _, cx| if this.points_at_name() { this.references_of_meant(cx) } else { this.fetch(cx) }))
            .on_action(cx.listener(|this, _: &FocusDiff, window, cx| window.focus(&this.diff_focus, cx)))
            .on_action(cx.listener(|this, _: &OpenInEditor, _, cx| {
                if let Some(f) = this.current_file() {
                    let line = this.current_line(f);
                    this.open_in_editor(f, line, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Fetch, _, cx| this.fetch(cx)))
            .on_action(cx.listener(|this, _: &BrowseFiles, window, cx| this.browse_files(window, cx)))
            // Esc in the diff closes what is open, nearest first; the search last.
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                if this.dismiss_beside(cx) {
                } else if this.find.is_some() {
                    this.close_find(window, cx);
                } else if this.filter_open {
                    this.close_filter(window, cx);
                } else if this.compare_open {
                    this.toggle_compare(window, cx);
                } else if this.clear_selection() {
                    cx.notify();
                } else {
                    let landed = this.nav.landed.take().is_some();
                    if landed {
                        cx.notify();
                    }
                    match this.list_beside(cx) {
                        Some(diff) => diff.update(cx, |r, cx| r.clear_search(window, cx)),
                        _ if !this.query.is_empty() => this.clear_search(window, cx),
                        _ => {}
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectAllInFile, _, cx| this.select_file(cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| this.copy_path(true, cx)))
            .on_action(cx.listener(|this, _: &CopyRelativePath, _, cx| this.copy_path(false, cx)))
            .on_action(cx.listener(|this, _: &FindInFile, window, cx| this.open_find(window, cx)))
            .on_action(cx.listener(|this, _: &TogglePreview, _, cx| this.toggle_current_preview(cx)))
            .on_action(cx.listener(|this, _: &GoToDefinition, window, cx| this.definition_of_meant(window, cx)))
            .on_action(cx.listener(|this, _: &FindReferences, _, cx| this.references_of_meant(cx)))
            .on_action(cx.listener(|this, _: &SearchRepository, window, cx| {
                let text = this.text_meant();
                this.search_repository_for(text, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.step_any_match(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindPrev, window, cx| this.step_any_match(false, window, cx)))
            .on_action(cx.listener(|this, _: &NextMatch, window, cx| this.step_any_match(true, window, cx)))
            .on_action(cx.listener(|this, _: &PrevMatch, window, cx| this.step_any_match(false, window, cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll_by(metrics().line_h * 3., cx)))
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll_by(-metrics().line_h * 3., cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_by(this.viewport_height() - 80., cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_by(80. - this.viewport_height(), cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroll_by(f32::MIN / 4., cx)))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll_by(f32::MAX / 4., cx)));
        if self.file.is_some() {
            return el
                .on_action(cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search_of_file(window, cx)))
                .on_action(cx.listener(|this, _: &ShowFiles, window, cx| this.show_panel_of_file(Panel::Files, window, cx)))
                .on_action(cx.listener(|this, _: &ShowCommits, window, cx| this.show_panel_of_file(Panel::Commits, window, cx)))
                .on_action(cx.listener(|this, _: &ShowComments, window, cx| this.show_panel_of_file(Panel::Comments, window, cx)))
                .on_action(cx.listener(|this, _: &CollapseAllFolders, _, cx| this.fold_explorer(cx)))
                .on_action(cx.listener(|this, _: &PrevCommit, _, cx| this.step_revision(true, cx)))
                .on_action(cx.listener(|this, _: &NextCommit, _, cx| this.step_revision(false, cx)))
                .on_action(cx.listener(|this, _: &CompareOptions, window, cx| this.toggle_revisions(window, cx)));
        }
        el.on_action(cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)))
            .on_action(cx.listener(|this, _: &FilterFiles, window, cx| this.open_filter(window, cx)))
            .on_action(cx.listener(|this, _: &ShowFiles, window, cx| this.show_panel(Panel::Files, window, cx)))
            .on_action(cx.listener(|this, _: &ShowCommits, window, cx| this.show_panel(Panel::Commits, window, cx)))
            .on_action(cx.listener(|this, _: &ShowComments, window, cx| this.show_panel(Panel::Comments, window, cx)))
            .on_action(cx.listener(|this, _: &PrevCommit, _, cx| this.step_commit(false, cx)))
            .on_action(cx.listener(|this, _: &NextCommit, _, cx| this.step_commit(true, cx)))
            .on_action(cx.listener(|this, _: &CompareOptions, window, cx| {
                this.close_filter(window, cx);
                this.toggle_compare(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwapSides, _, cx| this.swap(cx)))
            .on_action(cx.listener(|this, _: &PresetUncommitted, _, cx| this.pick_preset(Preset::Uncommitted, cx)))
            .on_action(cx.listener(|this, _: &PresetLocalBase, _, cx| this.pick_preset(Preset::LocalBase, cx)))
            .on_action(cx.listener(|this, _: &PresetRemoteBase, _, cx| this.pick_preset(Preset::RemoteBase, cx)))
            .on_action(cx.listener(|this, _: &PresetUpstream, _, cx| this.pick_preset(Preset::Upstream, cx)))
            .on_action(cx.listener(|this, _: &PresetRemotePr, _, cx| this.pick_preset(Preset::RemotePr, cx)))
            .on_action(cx.listener(|this, _: &CommentOnLines, window, cx| this.comment_on_selection(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleResolved, window, cx| this.toggle_resolved(window, cx)))
            .on_action(cx.listener(|this, _: &NextHunk, _, cx| this.step_hunk(true, cx)))
            .on_action(cx.listener(|this, _: &PrevHunk, _, cx| this.step_hunk(false, cx)))
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.step_file(true, cx)))
            .on_action(cx.listener(|this, _: &PrevFile, _, cx| this.step_file(false, cx)))
            .on_action(cx.listener(|this, _: &CollapseAllFiles, _, cx| this.set_all_folded(true, cx)))
            .on_action(cx.listener(|this, _: &FoldFile, _, cx| this.fold_current(cx)))
            .on_action(cx.listener(|this, _: &MarkViewed, _, cx| this.mark_current_viewed(cx)))
            .on_action(cx.listener(|this, _: &SinceViewed, _, cx| this.toggle_current_since_viewed(cx)))
            .on_action(cx.listener(|this, _: &NextUnviewed, _, cx| this.next_unviewed(cx)))
            .on_action(cx.listener(|this, _: &FoldAllFiles, _, cx| this.fold_all(cx)))
            .on_action(cx.listener(|this, _: &NextComment, _, cx| this.next_comment(true, cx)))
            .on_action(cx.listener(|this, _: &PrevComment, _, cx| this.next_comment(false, cx)))
            .on_action(cx.listener(|this, _: &NextUnseen, _, cx| this.next_unseen(true, cx)))
            .on_action(cx.listener(|this, _: &PrevUnseen, _, cx| this.next_unseen(false, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFiles, _, cx| this.set_all_folded(false, cx)))
            .on_action(cx.listener(|this, _: &CollapseAllFolders, _, cx| this.set_all_dirs_collapsed(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFolders, _, cx| this.set_all_dirs_collapsed(false, cx)))
    }

    pub fn scroll_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        self.glide_to(self.nav_y() + dy);
        // Page after page, it doesn't wait for each to be highlighted.
        self.shown.goes = false;
        cx.notify();
    }

    /// Draws the diff again in the next frame, and nothing else that hasn't changed.
    pub fn draw_pane_next(&self, window: &Window) {
        let pane = self.pane.entity_id();
        window.on_next_frame(move |_, cx| cx.notify(pane));
    }

    fn draw_side(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.side_drawn = self.current_file();
        let side = self.render_side(self.doc_shows, window, cx);
        div().size_full().flex().child(side).into_any_element()
    }

    /// The diff, wrapped to the width it has in this frame, and where it is to be in one as high.
    fn draw_pane(&mut self, _: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let review = cx.entity();
        crate::vlist::in_room(move |room, window, cx| {
            let of = (room.size, crate::theme::metrics());
            let mut moved = false;
            if review.read(cx).fits != Some(of) {
                let empty = review.update(cx, |r, cx| r.render_diff_room(cx).into_any_element());
                crate::vlist::measure(div().size_full().flex().flex_col().child(empty).into_any_element(), room, window, cx);
                review.update(cx, |r, cx| {
                    r.fits = Some(of);
                    r.fit_diff(window, cx);
                });
                moved = true;
            }
            let pane = review.update(cx, |r, cx| {
                let waits = |r: &Review| (r.pending_target.is_some(), r.pending_look.is_some());
                let before = waits(r);
                r.apply_pending_target(cx);
                r.apply_pending_look(cx);
                if waits(r) != before {
                    // What is there now is laid out too.
                    r.fit_diff(window, cx);
                    moved = true;
                }
                if r.shown.goes {
                    r.highlight_shown(cx);
                }
                crate::drawn(r, r.doc_shows);
                r.pane_drawn = Some(r.scroll_y());
                r.lines_held = Default::default();
                r.render_diff_pane(r.doc_shows, window, cx).into_any_element()
            });
            if moved {
                // What is beside it tells of the file in view.
                window.defer(cx, move |_, cx| review.update(cx, |_, cx| cx.notify()));
            }
            div().size_full().flex().flex_col().child(pane).into_any_element()
        })
        .into_any_element()
    }

    // ---- chrome ----------------------------------------------------------------------

    /// What is beside the panels: `pane`, the diff's, and what is over it.
    fn render_beside_panels(&self, pane: gpui::AnyElement, doc_shows: f32, repo_shows: f32, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        // A comparison's versions are over its files; a file's are in the head of its card.
        let bar = self.file.is_none().then(|| self.render_compare_bar(window, cx).into_any_element());
        let side_open = crate::ui::panels(cx).side_open;
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .children(bar.map(|b| div().flex_none().opacity(repo_shows).child(b)))
            // Until the diff is seen, it is still loading.
            .children(self.doc_came.waits().then(|| div().relative().h_0().child(crate::diff_pane::loading().absolute().top_0().left_0().right_0().h(px(self.viewport_height())))))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    // A file's card is there before its lines: they fade in in it.
                    .when(self.file.is_none(), |d| d.opacity(doc_shows))
                    .children((self.file.is_none() && !side_open).then(|| self.render_commit_header(cx)).flatten())
                    .child(pane),
            )
    }

    /// The diff's room and what is around it, laid out but not seen: how its lines wrap and how far it
    /// scrolls go by its size, which is known only once a frame had it.
    fn render_room(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = crate::ui::panels(cx);
        let panels = if p.sidebar_open { p.sidebar_w } else { 0. } + if p.side_open { p.side_w } else { 0. };
        let pane = self.render_diff_room(cx).into_any_element();
        let beside = self.render_beside_panels(pane, 1., 1., window, cx);
        div()
            .absolute()
            .inset_0()
            .invisible()
            .flex()
            .flex_col()
            .child(div().flex().flex_1().min_h_0().child(div().w(px(panels)).flex_none()).child(beside))
            .child(self.render_status_bar())
    }

    fn render_status_bar(&self) -> impl IntoElement {
        let thousands = |n: usize| dv_core::doc::fmt_thousands(n as u64);
        let pos = match (&self.shown.doc, self.current_file()) {
            (Some(doc), _) if self.file.is_some() => match doc.diff.lines.len() {
                1 => "1 line".to_owned(),
                n => format!("{} lines", thousands(n)),
            },
            (Some(doc), Some(f)) => format!("File {} of {}", thousands(doc.position[f] as usize + 1), thousands(doc.order.len())),
            _ => String::new(),
        };
        /// What a comparison is read with, the most used first.
        const HINTS: &[(&str, &str)] = &[("J K", "Hunks"), ("⇧J ⇧K", "Files"), ("V", "Viewed"), ("C", "Comment")];
        crate::glass::strip(div()
            .h(px(STATUS_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(12.))
            .text_size(tx(SECONDARY))
            .text_color(c(FG_MUTED))
            .whitespace_nowrap()
            .children(self.merge_base.as_ref().map(|mb| div().child(format!("Merge base {mb}"))))
            .child(div().child(pos))
            // Those that don't fit are left out, the last of them first: they are on a line below.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_x(px(14.))
                    .children(HINTS.iter().filter(|_| self.file.is_none()).map(|(k, says)| hint(k, says))),
            )
            .child(hint("?", "Keys")))
    }
}

/// What a tab's diff has more or less room for: the window's size, the panels' and the interface's.
type Around = (gpui::Size<gpui::Pixels>, crate::ui::Panels, crate::theme::Metrics);

fn around(window: &Window, cx: &gpui::App) -> Around {
    (crate::ui::inside(window).size, crate::ui::panels(cx), crate::theme::metrics())
}

fn hint(keys: &'static str, says: &'static str) -> impl IntoElement {
    div()
        .debug_selector(move || format!("hint-{says}"))
        .h(px(STATUS_BAR_H))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(kbd(keys))
        .child(says)
}

/// The keys `k`, as this system writes them.
pub fn kbd(k: &'static str) -> impl IntoElement {
    div()
        .px(px(4.))
        .glass_key()
        .text_size(tx(SMALL))
        .text_color(c(FG_MUTED))
        .child(crate::system::keys().written(k))
}

/// An icon from the app's bundled set.
pub fn app_icon(name: &str) -> Icon {
    Icon::empty().path(icon(name))
}

impl EventEmitter<ReviewEvent> for Review {}

impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.open_taken_texts(window, cx);
        self.follow_writing(window, cx);
        self.want_marks(cx);
        // The marks of answers just seen fade out, frame by frame, till the last is gone.
        if !self.fading.is_empty() {
            let now = cx.background_executor().now();
            self.fading.retain(|_, &mut seen| now.duration_since(seen) < crate::ui::NEW_FADES);
            if !self.fading.is_empty() {
                window.request_animation_frame();
            }
        }
        if let Some(before) = self.in_place_of.clone() {
            if !self.is_ready(window, cx) {
                // Its keys, the other's look.
                let root = div().relative().size_full().key_context(REVIEW);
                let room = self.render_room(window, cx);
                return self.register_actions(root, cx).child(room).child(div().size_full().key_context(DIFF).track_focus(&self.diff_focus).child(before)).into_any_element();
            }
            // In one piece: nothing of it fades in.
            self.in_place_of = None;
            (self.doc_came, self.repo_came) = (Arrival::default(), Arrival::default());
            // The keys stay with it, also if the other was clicked meanwhile.
            if before.read(cx).diff_focus.is_focused(window) {
                cx.defer_in(window, |this, window, cx| window.focus(&this.diff_focus, cx));
            }
        }
        self.apply_pending_target(cx);
        self.apply_pending_look(cx);
        self.follow_early_lookup(window, cx);
        if std::mem::take(&mut self.filter_input_stale) {
            let text = self.filter.text.clone();
            self.filter_input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        if self.filter_open && !crate::ui::panels(cx).side_open {
            cx.defer_in(window, |this, window, cx| this.close_filter(window, cx));
        }
        if self.comments.stale {
            self.load_comments(cx);
        }
        if let Some(p) = &mut self.ref_picker {
            crate::smooth::apply(&mut p.wheel_input, &p.scroll, window);
        }
        self.update_revisions(cx);
        if let Some(p) = &mut self.revision_picker {
            crate::smooth::apply(&mut p.wheel_input, &p.scroll, window);
        }
        let d = self.wheel_input.step(std::time::Instant::now());
        if d != 0. {
            let y = self.scroll_y() + d;
            self.set_scroll_y(y);
        }
        if self.wheel_input.active() {
            self.draw_pane_next(window);
        }
        let (doc_shows, repo_shows) = (self.doc_came.opacity(self.has_all(), window, cx), self.repo_came.opacity(true, window, cx));
        self.doc_shows = doc_shows;
        self.prepare_diff(window, cx);
        let p = crate::ui::panels(cx);
        // The file at the top of the diff is marked in the tree.
        let side_same = self.side_drawn == self.current_file();
        let side = p.side_open.then(|| div().w(px(p.side_w)).h_full().flex_none().child(crate::part::embed(&self.side, side_same)));
        let pane_same = self.pane_drawn == Some(self.scroll_y());
        let pane = div().flex_1().min_h_0().w_full().child(crate::part::embed(&self.pane, pane_same)).into_any_element();
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(div().absolute().inset_0().opacity(if self.file.is_none() { doc_shows } else { 1. }).child(self.cards.shadows()))
            .child(crate::sidebar::embed(self.sidebar.clone(), cx))
            .children(side)
            .child(self.render_beside_panels(pane, doc_shows, repo_shows, window, cx));
        self.measured_in = Some(around(window, cx));
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_color(c(FG))
            .font_family(ui_font())
            .text_size(tx(TEXT))
            .key_context(REVIEW)
            .on_drag_move(cx.listener(|_, ev: &gpui::DragMoveEvent<crate::ui::Resize>, window, cx| {
                let edge = ev.drag(cx).0;
                let p = crate::ui::panels(cx);
                let left = match edge {
                    crate::ui::Edge::Sidebar => 0.,
                    crate::ui::Edge::SidePanel if p.sidebar_open => p.sidebar_w,
                    crate::ui::Edge::SidePanel => 0.,
                };
                let next = crate::ui::dragged(p, edge, ev.event.position.x, left, window);
                if next != p {
                    cx.set_global(next);
                    cx.notify();
                }
            }));
        self.register_actions(root, cx)
            .child(body)
            .child(self.render_status_bar())
            .when_some(self.under_way().filter(|_| self.notice.is_none()), |el, (key, what)| {
                el.child(div().absolute().bottom(px(STATUS_BAR_H + 14.)).left_0().right_0().flex().justify_center().child(crate::ui::under_way(what, key)))
            })
            .when_some(
                self.notice
                    .clone()
                    .map(|n| (n, self.notice_done, self.notice_count, false))
                    .or_else(|| self.notice_leaving.clone().map(|(n, done, count)| (n, done, count, true))),
                |el, (n, done, count, leaving)| {
                    el.child(
                        div().absolute().bottom(px(STATUS_BAR_H + 14.)).left_0().right_0().flex().justify_center().child(crate::ui::toast(
                            n,
                            done,
                            count,
                            leaving,
                            cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.dismiss_notice(cx)),
                        )),
                    )
                },
            )
            .children(self.render_compare_window(window, cx))
            .children(self.render_ref_picker(window, cx))
            .children(self.render_filter_menu(cx))
            .children(self.render_revisions(window, cx))
            .when_some(self.palette.clone(), |el, p| el.child(p))
            .into_any_element()
    }
}

/// What a fetch of `remote` changed, said once it is done.
fn fetch_result(remote: &str, f: repo::Fetched) -> String {
    let tags = if f.tags == 1 { "tag" } else { "tags" };
    let parts: Vec<String> = [(f.updated, "updated"), (f.new, "new"), (f.pruned, "pruned"), (f.tags, tags)]
        .into_iter()
        .filter(|&(n, _)| n > 0)
        .map(|(n, what)| format!("{n} {what}"))
        .collect();
    match parts.is_empty() {
        true => format!("Fetched {remote}: nothing new"),
        false => format!("Fetched {remote}: {}", parts.join(", ")),
    }
}

/// The local branch `rev` names, as git reads the name: before a remote's of that name.
fn local_branch<'a>(info: &'a RepoInfo, rev: &str) -> Option<&'a dv_core::repo::Branch> {
    let name = rev.strip_prefix("refs/heads/").or_else(|| rev.strip_prefix("heads/")).unwrap_or(rev);
    info.branches.iter().find(|b| b.name == name || b.rev == rev)
}

/// The remote whose branch `rev` names: `fork/x`, or `fork` alone (its default branch).
fn remote_of(info: &RepoInfo, rev: &str) -> Option<String> {
    if local_branch(info, rev).is_some() {
        return None;
    }
    let t = rev.strip_prefix("refs/remotes/").or_else(|| rev.strip_prefix("remotes/")).unwrap_or(rev);
    let of = info.remotes.iter().filter(|r| t == r.as_str() || t.strip_prefix(r.as_str()).is_some_and(|rest| rest.starts_with('/')));
    of.max_by_key(|r| r.len()).cloned()
}

/// The merge base `spec` compares from, if it does.
fn merge_base(repo: &Repo, spec: &DiffSpec) -> Option<String> {
    let target = match &spec.target {
        Target::Rev(t) => t,
        Target::WorkingTree => "HEAD",
    };
    spec.merge_base.then(|| repo::merge_base(repo, &spec.base, target).ok().flatten()).flatten()
}

/// `n` as shown; `more`: there are more than that.
pub fn count(n: usize, more: bool) -> String {
    dv_core::doc::fmt_thousands(n as u64) + if more { "+" } else { "" }
}

/// The match after (`forward`) or before `current` of `n`, round the end; with none
/// current, the first or the last.
pub fn step(current: Option<usize>, forward: bool, n: usize) -> usize {
    match current {
        None if forward => 0,
        None => n - 1,
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
    }
}

/// The one item of `it`, if it has no other.
pub(crate) fn only(mut it: impl Iterator<Item = usize>) -> Option<usize> {
    match (it.next(), it.next()) {
        (Some(f), None) => Some(f),
        _ => None,
    }
}

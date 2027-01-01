//! The diff on screen, with everything that is only of it: another one starts with none of it, a
//! part of the comparison takes its place and gives it back whole.

use crate::commits_view::Selection;
use crate::diff_pane;
use crate::entrance::Arrival;
use crate::file_tab::FileRef;
use crate::previews::{OfDiff, Previewed};
use crate::review::{LoadState, Review, Which};
use crate::searching::Place as Searched;
use crate::vlist::Layout;
use dv_core::compare::Comparison;
use dv_core::doc::Layout as DocLayout;
use dv_core::repo::Head;
use dv_core::tree::{FileTree, TreeRow};
use dv_core::{DiffDocument, DiffSpec, Match};
use gpui::{Context, point, px};
use std::collections::{HashMap, HashSet};

/// What a diff, or a whole file, was read from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    /// The comparison it is, or is a part of.
    pub spec: Option<DiffSpec>,
    /// The whole file it is instead.
    pub file: Option<FileRef>,
    /// The commit its old side is: the merge base, or the one its base named. None is there before a
    /// first commit.
    pub old: Option<String>,
    /// The commit that `old` is, or was before it was moved onto another base
    /// ([`dv_core::since::Since::from`]).
    pub from: Option<String>,
    /// The commit its target named, which a branch moves on from; `None`: the working tree.
    pub new: Option<String>,
    /// The last commit in it, or under the working tree.
    pub tip: Option<String>,
    /// What the working tree was on ([`crate::review::Read::checkout`]).
    pub checkout: Option<Head>,
}

impl Source {
    /// Whether what is read of it is the same as of `other`.
    fn is_as(&self, other: &Source) -> bool {
        (&self.old, &self.from, &self.new) == (&other.old, &other.from, &other.new)
    }
}

/// What takes its place starts with none of it.
#[derive(Default)]
pub struct ShownDiff {
    pub doc: Option<DiffDocument>,
    /// What of its comparison it is.
    pub sel: Selection,
    pub source: Option<Source>,
    /// The comparison ([`Review::generation`]), and what it was asked for as.
    pub of: u64,
    pub asked: Option<(Comparison, Option<DiffSpec>)>,
    /// The branch that was compared when it was read ([`Review::branch_compared`]).
    pub branch: Option<String>,
    /// Another one for each diff shown, and for one shown again: files, lines and rows are its own.
    pub serial: u64,
    /// Another one also when the same document is read from others than before: what is read of its
    /// files by then isn't of them any more.
    pub source_serial: u64,
    /// Positions of the diff rows.
    pub layout: Layout,
    /// What the diff's rows were laid out for: out of sight, it waits to be shown again.
    pub laid_out_for: Option<(bool, crate::theme::Metrics)>,
    pub wrapped_w: f32,
    /// Widest line of each file in columns (`u32::MAX`: not measured yet).
    pub file_cols: Vec<u32>,
    /// How wide the diff's lines are.
    pub widths: diff_pane::Widths,
    /// Rows with the "more lines below" strip (sorted).
    pub trailing: Vec<u32>,
    /// Files with nothing hidden after their last hunk.
    pub trailing_done: HashSet<usize>,
    /// Files whose strip turned out to hide nothing while on screen: drawn empty until it
    /// is off screen, then dropped (so what is on screen doesn't move).
    pub trailing_idle: HashSet<usize>,
    /// New-side text of files, for showing more context.
    pub file_texts: HashMap<usize, crate::context::FileText>,
    /// Files whose text is being read.
    pub texts_reading: HashSet<usize>,
    /// Context asked for before the file's text was read: (file, gap, count).
    pub pending_reveals: Vec<(usize, usize, Option<u32>)>,
    /// A line to go to once its file is read: it is hidden around the hunks. Where it is to be on
    /// screen, if that is known.
    pub pending_line: Option<(usize, u32, Option<f32>)>,
    /// Files whose lines around the hunks aren't the old side's, as read: edited since, or
    /// git's doing if a refresh finds the same diff.
    pub doubted: HashMap<String, u64>,
    /// What is shown is to be read again once the files being read for lines asked for are there.
    pub again_once_read: bool,
    pub tree: Option<FileTree>,
    pub tree_rows: Vec<TreeRow>,
    pub tree_layout: Layout,
    /// The file shown in one-file mode.
    pub view_file: usize,
    /// The file last gone to, the scroll position that left the view at, and where its
    /// header was then: the current file while the view stays there (a short file at the
    /// end can't scroll its header to the top).
    pub nav_file: Option<(usize, f32, f32)>,
    /// The file just gone to, while it is outlined.
    pub flash: Option<crate::flash::Flash>,
    /// What stays where it is in the view ([`crate::hold`]).
    pub hold: Option<crate::hold::Hold>,
    /// An animated scroll of the diff in progress.
    pub glide: Option<crate::vlist::Glide>,
    /// Where the reader was in a part of the changes that is none any more (its file, the place, and
    /// where they were taken instead), until all of them are read again.
    pub left_at: Option<(String, crate::place::Place, f32)>,
    /// How far each file's long lines are scrolled sideways (when they don't wrap).
    pub scroll_x: HashMap<usize, f32>,
    /// Selected text in the diff, and whether a drag is extending it.
    pub text_sel: Option<crate::selection::TextSelection>,
    pub selecting: bool,
    /// How each file of the diff is marked viewed ([`crate::viewed`]): none known, no file is.
    pub views: Vec<dv_core::marks::View>,
    /// The viewed files that only what is new is to be shown of ([`Review::toggle_since_viewed`]).
    pub since_viewed: HashSet<Which>,
    /// The one that was asked for: its header stays where it is in what is read next, if the reader
    /// is still where they were (how far down, in which file).
    pub header_kept: Option<(usize, (f32, Option<usize>))>,
    /// What the files viewed are was kept, and what is new in them was asked for.
    pub viewed_kept: bool,
    pub news_asked: bool,
    /// Highlight the rest of the document once its first frame is drawn ([`Review::highlight`]).
    pub hl_after_frame: bool,
    /// The last of its jobs goes on, or is to begin once that frame is drawn.
    pub hl_running: bool,
    /// The view goes somewhere else in one go: what is there is highlighted before it shows.
    pub goes: bool,
    /// The files shown as they read.
    pub previews: OfDiff,
}

/// All of the comparison's changes while a part of them is shown.
pub struct Aside {
    pub shown: ShownDiff,
    /// None for one that wasn't shown yet: a part was read before it.
    pub left: Option<Left>,
}

/// Where the reader was in a diff set aside, in what of the tab isn't its own.
pub struct Left {
    place: Option<crate::place::Place>,
    /// The file last gone to, if the view was where that left it.
    held: Option<usize>,
    pub cards: Option<crate::comments::Cards>,
    /// The side panel's tab, and its list's scroll offset.
    side: (crate::commits_view::Panel, f32),
    /// Where its files' tree was.
    tree: Option<crate::side_panel::TreePlace>,
    /// The match the search was at, and the find bar with its file.
    found: Option<Match>,
    found_in_file: Option<(usize, Option<Match>)>,
}

impl ShownDiff {
    /// `doc`, with nothing done in it yet.
    pub fn new(doc: DiffDocument, previewed: Previewed, sel: Selection, source: Source, branch: Option<String>) -> ShownDiff {
        let view_file = doc.order.first().map_or(0, |&f| f as usize);
        ShownDiff { doc: Some(doc), sel, source: Some(source), branch, view_file, previews: OfDiff::of(previewed), ..ShownDiff::default() }
    }

    /// Takes what it was read from by now; whether it is between others than before.
    pub fn read_from(&mut self, source: Source) -> bool {
        let same = self.source.as_ref().is_some_and(|s| s.is_as(&source));
        self.source = Some(source);
        !same
    }

    /// Nothing that is on its way for it, or going on in it, is any more.
    fn settle(&mut self) {
        self.texts_reading.clear();
        self.pending_reveals.clear();
        self.file_texts.retain(|_, t| matches!(t, crate::context::FileText::Read { .. }));
        self.previews.stop_reading();
        (self.pending_line, self.left_at, self.flash, self.glide, self.hold) = (None, None, None, None, None);
        (self.selecting, self.again_once_read, self.news_asked) = (false, false, false);
    }
}

impl Review {
    /// What of the comparison asked for is shown: all of it while another one is on screen still.
    pub fn part_shown(&self) -> &Selection {
        static ALL: Selection = Selection::All;
        if self.shown.of == self.generation { &self.shown.sel } else { &ALL }
    }

    /// All of the changes of the comparison that the diff on screen is of, also while a part is shown.
    pub(crate) fn whole(&self) -> Option<&ShownDiff> {
        if self.shown.sel == Selection::All { Some(&self.shown) } else { self.aside.as_ref().map(|a| &a.shown) }
    }

    /// A number that no diff had, nor what one was read from.
    pub(crate) fn next_serial(&mut self) -> u64 {
        self.serials += 1;
        self.serials
    }

    /// Shows `shown` from its top, laid out as the tab is now; with no document, that there is none.
    pub(crate) fn show(&mut self, mut shown: ShownDiff, cx: &mut Context<Self>) {
        self.keep_for_palette();
        self.measure_area();
        shown.serial = self.next_serial();
        shown.source_serial = shown.serial;
        shown.of = self.generation;
        shown.asked = Some((self.cmp, self.explicit.clone()));
        // The first screen came highlighted; the rest waits for it to be drawn.
        (shown.hl_running, shown.hl_after_frame) = (false, shown.doc.is_some());
        self.hl_job += 1;
        if shown.doc.is_some() && self.shown.doc.is_none() && !self.doc_came.waits() {
            // What is picked of a diff that is there is seen at once.
            let first = matches!(self.state, LoadState::Loading);
            self.doc_came = if first { Arrival::in_one_piece(cx) } else { Arrival::now(cx) };
        }
        let was = std::mem::replace(&mut self.shown, shown);
        self.comments.placed = false;
        self.tree_scroll.to_top();
        self.diff_scroll.set_offset(point(px(0.), px(0.)));
        self.follow_shown_previews(was.previews);
        let closed = self.closed_dirs();
        if let Some(doc) = &mut self.shown.doc {
            doc.set_layout(if self.split { DocLayout::Split } else { DocLayout::Unified });
            let keep = crate::file_filter::apply(&self.filter, doc);
            let tree = FileTree::build_with(&doc.diff, |f| keep[f]);
            self.shown.tree_rows = tree.rows(&doc.diff, &closed);
            self.shown.tree_layout = crate::side_panel::tree_layout(self.shown.tree_rows.len());
            self.shown.tree = Some(tree);
            if !doc.is_shown(self.shown.view_file) {
                self.shown.view_file = doc.order.first().map_or(0, |&f| f as usize);
            }
            self.comments.stale = true;
            self.state = LoadState::Ready;
            self.mark_preview();
            self.lay_out_previews();
            self.rows_changed();
            // It was that of the part of the changes that is to be shown. (The files beside a file are
            // read by themselves.)
            let of_this = self.file.is_none() && self.pending_look.as_ref().is_none_or(|l| l.shown == self.shown.sel);
            if of_this && let Some(at) = self.pending_tree.take() {
                self.put_tree_at(&at);
            }
        } else {
            self.comments.clear_cards();
            self.nav.landed = None;
            self.merge_base = None;
        }
        self.rerun_search(cx);
        // A new diff: find in its first file.
        if let Some(f) = self.find.as_mut() {
            f.file = self.shown.view_file;
        }
        self.run_find(cx);
    }

    /// Makes room for a part of the comparison: all of its changes are set aside, if that is what is
    /// shown.
    pub(crate) fn set_aside(&mut self) {
        // Of a comparison before, it isn't gone back to.
        if *self.part_shown() != Selection::All || self.shown.of != self.generation || self.shown.doc.is_none() {
            return;
        }
        self.keep_for_palette();
        self.refresh_all |= self.shown.again_once_read;
        let left = Left {
            place: self.place(),
            held: self.held_file(),
            cards: self.comments.cards(),
            side: (self.panel, if self.lists_shown() { f32::from(self.side_scroll.offset().y) } else { 0. }),
            tree: self.tree_place(),
            found: self.current(),
            found_in_file: self.find.as_ref().map(|f| (f.file, f.current_match())),
        };
        let mut shown = std::mem::take(&mut self.shown);
        shown.settle();
        self.aside = Some(Aside { shown, left: Some(left) });
    }

    /// All of the changes aren't gone back to.
    pub(crate) fn drop_aside(&mut self) {
        if let Some(aside) = self.aside.take() {
            self.drop_pictures(aside.shown.previews.read);
        }
    }

    /// Shows all of the changes again, where the reader was in them.
    pub(crate) fn show_again(&mut self, aside: Aside, cx: &mut Context<Self>) {
        let Aside { mut shown, left } = aside;
        // It can be called otherwise since.
        shown.branch = self.shown.branch.take();
        let part = self.shown.sel.clone();
        self.show(shown, cx);
        // Folded as they were left, but for those marked or unmarked since.
        self.follow_views(cx);
        let mut y = 0.;
        if let Some(left) = left {
            self.put_tree_back(left.tree);
            if let Some(cards) = left.cards {
                self.comments.put_back(cards);
                self.rows_changed();
            }
            if let (Some(f), Some((file, _))) = (self.find.as_mut(), left.found_in_file) {
                f.file = file;
                self.run_find(cx);
            }
            self.once_found(Searched::FindBar, cx, move |r, _| r.stay_at_found(left.found_in_file.and_then(|f| f.1)));
            self.once_found(Searched::Panel, cx, move |r, _| r.stay_at_match(left.found));
            if let Some(place) = left.place {
                self.go_back_to(&place, place.file);
                self.still_at(left.held);
            }
            if left.side.0 == self.panel {
                y = left.side.1;
            }
        }
        if self.lists_shown() {
            // The list is where it was, the commit that was shown in view.
            self.side_scroll.set_offset(point(px(0.), px(y)));
            self.reveal_commit_row(&part);
        }
    }

    /// Has match `m` be the current one of the search, if it is found.
    pub(crate) fn stay_at_match(&mut self, m: Option<Match>) {
        self.current_match = m.and_then(|m| self.search.matches.iter().position(|x| *x == m));
    }
}

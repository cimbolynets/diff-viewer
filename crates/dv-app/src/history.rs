//! Back and forward: the places that were gone from, in whichever tab.

use crate::commits_view::{CommitsState, Selection};
use crate::file_tab::FileRef;
use crate::navigation::{Locations, Name, Spot, spot_of};
use crate::review::{LoadState, Review, TabSpec};
use crate::selection::SelSide;
use crate::workspace::{KEPT_RING, Workspace};
use dv_core::compare::{Comparison, Preset};
use dv_core::{DiffSpec, RowKind, Target};
use gpui::{Context, Entity, Focusable, WeakEntity, Window};
use gpui_component::input::InputState;
use serde::{Deserialize, Serialize};

/// Places remembered.
const MOST: usize = 200;
/// Closed tabs remembered.
const MOST_CLOSED: usize = 20;

/// What was read in a tab: which comparison, what of it, and the line at the top of the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    compared: Comparison,
    explicit: Option<DiffSpec>,
    pub(crate) shown: Selection,
    /// The commit shown: the list may be another one by then.
    commit: Option<String>,
    /// What was at the top, if anything was.
    at: Option<LookAt>,
    landed: Option<Spot>,
}

/// A line read, or the header of a file, and where it was on screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct LookAt {
    path: String,
    base: bool,
    /// `None`: the header.
    line: Option<LineAt>,
    /// Where it starts, from the top of the view.
    y: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct LineAt {
    no: u32,
    /// Tells it from the one that has its number by then.
    text: String,
}

impl Look {
    /// Whether a tab asked to compare these is to show what was read in it: they say nothing else.
    pub(crate) fn is_of(&self, explicit: Option<&DiffSpec>, compared: Option<Comparison>) -> bool {
        match (explicit, compared) {
            (None, None) => true,
            (None, Some(c)) => self.explicit.is_none() && self.compared == c,
            (explicit, _) => self.explicit.as_ref() == explicit,
        }
    }

    /// The number of the line at the top.
    pub(crate) fn line(&self) -> Option<u32> {
        Some(self.at.as_ref()?.line.as_ref()?.no)
    }
}

/// Where a line gone back to is to be on screen: its comments, and those above it, make room only once
/// they are read, files viewed are folded only once that is known, and lines wrap and passages have
/// their height only once the view's width is.
pub(crate) struct BackAt {
    /// The diff it is in ([`Review::doc_serial`]).
    diff: u64,
    file: usize,
    at: Held,
    /// Where it starts, from the top of the view.
    y: f32,
    /// Where the view was left: scrolled since, it isn't held any more.
    pub(crate) left: f32,
}

/// What of a file is gone back to.
#[derive(Clone, Copy)]
pub(crate) enum Held {
    Header,
    Line(u32),
    /// The part of a file shown as it reads that begins in this line of the old side (`true`) or of
    /// the new one.
    Passage(bool, u32),
}

/// A tab, and what was read in it.
#[derive(Clone)]
pub struct Stop {
    review: WeakEntity<Review>,
    /// How to show a file again: files gone to take each other's place.
    file: Option<FileStop>,
    look: Option<Look>,
    /// The diff whose list is beside the file, and what was read in that.
    beside: Option<(WeakEntity<Review>, Look)>,
}

#[derive(Clone)]
struct FileStop {
    spec: TabSpec,
    opener: Option<WeakEntity<Review>>,
    has_panel: bool,
    /// The list beside it, which may be its own.
    lists: Option<Entity<Review>>,
    /// What it goes through.
    revisions: Option<Entity<crate::revisions::Revisions>>,
}

impl Stop {
    /// The file, in the revision that was shown.
    fn file(&self) -> Option<&FileRef> {
        self.file.as_ref()?.spec.file.as_ref()
    }

    /// Whether `other` is where this is.
    fn is(&self, other: &Stop) -> bool {
        self.review == other.review && self.look == other.look && self.file() == other.file()
    }
}

/// A tab that was closed.
pub struct Closed {
    at: usize,
    spec: TabSpec,
    opener: Option<WeakEntity<Review>>,
    has_panel: bool,
    lists: Option<Entity<Review>>,
}

#[derive(Default)]
pub struct History {
    back: Vec<Stop>,
    forward: Vec<Stop>,
}

impl History {
    pub fn can(&self, forward: bool) -> bool {
        !(if forward { &self.forward } else { &self.back }).is_empty()
    }
}

impl Review {
    fn commit_of(&self, shown: Selection) -> Option<String> {
        match (shown, &self.commits) {
            (Selection::Commit(i), CommitsState::Ready(c)) => Some(c.list.get(i)?.sha.clone()),
            _ => None,
        }
    }

    pub fn look(&self) -> Option<Look> {
        // On its way still: what is on screen is of before.
        let coming = self.doc.is_none() || matches!(self.state, LoadState::Loading) || matches!(self.commits, CommitsState::Loading) || self.selection != self.shown;
        let commit = self.commit_of(self.shown);
        // Read out of sight, it is scrolled there only once it is drawn.
        if let Some(look) = self.pending_look.as_ref().filter(|l| coming || l.shown == self.shown && (l.commit.is_none() || l.commit == commit)) {
            return Some(look.clone());
        }
        self.doc.as_ref()?;
        Some(Look { compared: self.cmp, explicit: self.explicit.clone(), shown: self.shown, commit, at: self.look_at(), landed: self.nav.landed.clone() })
    }

    /// The first row in view that can be found again: rather a line of the diff than one shown around
    /// its hunks, which isn't shown at first.
    fn look_at(&self) -> Option<LookAt> {
        let doc = self.doc.as_ref()?;
        let (top, end) = (self.top_row(), self.nav_y() + self.viewport_height());
        let found = |row: &usize| {
            let (old, new) = crate::comments::numbers(doc, *row);
            let (base, no) = if new == 0 { (true, old) } else { (false, new) };
            let there = match doc.rows[*row].kind {
                RowKind::FileHeader => true,
                // Not what stands for the lines left out, and of several that begin in a line the first.
                RowKind::Read => doc.passage_at(doc.rows[*row].file as usize, base, no) == Some(*row),
                _ => no != 0,
            };
            // Rows of files not shown one at a time take no room.
            there && self.layout.height(*row) > 0.
        };
        let shown_first = |row: &usize| doc.first_line(*row).is_none_or(|l| !doc.is_revealed(l));
        let in_view = (top..doc.rows.len()).take_while(|&r| self.layout.top(r) < end).filter(found);
        let row = in_view.clone().find(shown_first).or_else(|| in_view.clone().next());
        // A file folded and shown by itself is no more than the header.
        let row = row.or_else(|| (top..doc.rows.len()).find(found)).or_else(|| Some(self.layout.row_at(self.nav_y())).filter(|&r| r < doc.rows.len() && found(&r)))?;
        let index = doc.rows[row].file as usize;
        let file = &doc.diff.files[index];
        let header = doc.rows[row].kind == RowKind::FileHeader;
        let (old, new) = crate::comments::numbers(doc, row);
        let base = if header { file.new_path.is_none() } else { new == 0 };
        let no = if base { old } else { new };
        let text = || doc.line_numbered(index, base, no).map(|l| doc.diff.line_text(&doc.diff.lines[l as usize]).to_owned()).unwrap_or_default();
        Some(LookAt {
            path: if base { file.old_path.clone() } else { file.new_path.clone() }?,
            base,
            line: (!header).then(|| LineAt { no, text: text() }),
            y: self.layout.top(row) - self.nav_y(),
        })
    }

    /// The line of `file` that `at` was: lines can have come and gone above it since.
    fn line_then(&self, file: usize, base: bool, at: &LineAt) -> Option<u32> {
        let doc = self.doc.as_ref()?;
        let numbered = doc.line_numbered(file, base, at.no);
        let same = |&l: &u32| doc.diff.line_text(&doc.diff.lines[l as usize]) == at.text;
        if numbered.as_ref().is_some_and(same) || !crate::place::is_telling(&at.text) {
            return numbered;
        }
        let on_side = |l: &u32| {
            let l = &doc.diff.lines[*l as usize];
            (if base { l.old_no } else { l.new_no }) > 0
        };
        crate::review::only(doc.lines_of(file).filter(on_side).filter(same).map(|l| l as usize)).map(|l| l as u32).or(numbered)
    }

    /// Shows what was read then, once it is there: in the comparison it was read in, if there is
    /// that still.
    pub fn look_again(&mut self, look: Look, cx: &mut Context<Self>) {
        let same = self.compares(&look);
        // The branch's working tree is another one's once that is checked out.
        let there = self.subject.as_ref().is_some_and(|s| match &look.explicit {
            Some(spec) => s.checked_out || spec.target != Target::WorkingTree,
            None => s.is_available(look.compared.preset),
        });
        if self.file.is_some() || same || !there {
            return self.look_at_part(look, cx);
        }
        // Refs that were picked can be gone by now: then what is shown stays.
        let picked = match (&look.explicit, &self.subject) {
            (Some(spec), _) => Some(spec.clone()),
            (None, Some(s)) if look.compared.preset == Preset::Custom => Some(look.compared.spec(&s.ref_context())),
            _ => None,
        };
        let Some(spec) = picked else { return self.look_in_another(look, cx) };
        let (repo, generation) = (self.repo.clone(), self.generation);
        cx.spawn(async move |this, cx| {
            let known = move |rev: &str| matches!(dv_core::repo::resolve(&repo, rev), Ok(Some(_)));
            let there = cx.background_executor().spawn(async move { known(&spec.base) && if let Target::Rev(t) = &spec.target { known(t) } else { true } }).await;
            this.update(cx, |this, cx| match there {
                _ if this.generation != generation => {}
                true => this.look_in_another(look, cx),
                false => this.look_at_part(look, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Whether what `look` was read in is the comparison shown, as far as there is that still.
    fn compares(&self, look: &Look) -> bool {
        let compared = self.subject.as_ref().map_or(look.compared, |s| look.compared.fit(&s.ref_context()));
        look.explicit == self.explicit && (look.explicit.is_some() || compared == self.cmp)
    }

    /// [`Review::look_again`], in a comparison that isn't shown.
    fn look_in_another(&mut self, look: Look, cx: &mut Context<Self>) {
        match &look.explicit {
            Some(spec) => self.set_explicit(spec.clone(), cx),
            None => self.set_comparison(look.compared, cx),
        }
        // Its commits are to be read first, and its diff.
        self.pending_look = Some(look);
    }

    /// [`Review::look_again`], in the comparison shown.
    fn look_at_part(&mut self, mut look: Look, cx: &mut Context<Self>) {
        if look.commit.is_some() && look.commit != self.commit_of(look.shown) {
            let c = match &self.commits {
                CommitsState::Ready(c) => c,
                // Once they are read.
                CommitsState::Loading => return self.pending_look = Some(look),
                CommitsState::Failed(_) => return,
            };
            let Some(i) = c.list.iter().position(|c| Some(&c.sha) == look.commit.as_ref()) else { return };
            look.shown = Selection::Commit(i);
        }
        if look.shown != self.shown {
            self.select(look.shown, cx);
            // There is no such thing to show now, as the commits read say.
            if self.selection != look.shown && matches!(self.commits, CommitsState::Ready(_)) {
                return;
            }
        }
        self.pending_look = Some(look);
        self.apply_pending_look(cx);
    }

    /// The commits were read: one that is to be looked at again can be shown, and so can the
    /// uncommitted changes, or those since the comments, while there are any.
    pub fn look_into_commit(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.commits, CommitsState::Ready(_)) {
            return;
        }
        let shown = self.shown;
        let part = self.pending_look.as_ref().map(|l| l.shown).filter(|s| matches!(s, Selection::Since | Selection::Wip));
        let there = part.is_some_and(|part| self.is_listed(part));
        // Changes there are none of, once that is known: not those of later.
        let known = self.subject.is_some() && (part != Some(Selection::Since) || self.branch_listed());
        if part.is_some_and(|part| part != shown) && known && !there {
            self.pending_look = None;
        }
        if let Some(look) = self.pending_look.take_if(|l| l.shown != shown && (l.commit.is_some() || there)) {
            self.look_at_part(look, cx);
        }
    }

    pub fn apply_pending_look(&mut self, cx: &mut Context<Self>) {
        let drawn = f32::from(self.diff_scroll.bounds().size.height) > 0.;
        let ready = self.doc.is_some() && drawn && !self.reading_file && matches!(self.state, LoadState::Ready);
        // The same commit: the list can have another at its place by now.
        let commit = self.commit_of(self.shown);
        let Some(look) = self.pending_look.take_if(|l| ready && l.shown == self.shown && (l.commit.is_none() || l.commit == commit)) else { return };
        self.point_away(cx);
        self.nav.landed = look.landed.filter(|spot| self.row_of_spot(spot).is_some());
        cx.notify();
        let Some(at) = look.at else { return };
        let Some(file) = self.file_of(&at.path, at.base) else { return };
        self.show_hidden(&[file], cx);
        let held = match &at.line {
            None => Held::Header,
            Some(l) => {
                let line = self.line_then(file, at.base, l);
                let no = line.zip(self.doc.as_ref()).map_or(l.no, |(line, doc)| {
                    let l = &doc.diff.lines[line as usize];
                    if at.base { l.old_no } else { l.new_no }
                });
                if let Some(no) = self.passage_begun_at(file, at.base, no) {
                    Held::Passage(at.base, no)
                } else if let Some(line) = line {
                    self.doc.as_mut().and_then(|doc| doc.reveal_line(line));
                    self.rows_changed();
                    Held::Line(line)
                } else {
                    // It was around the hunks, and isn't shown any more.
                    self.go_to_line(file, l.no, cx);
                    if let Some(p) = &mut self.pending_line {
                        p.2 = Some(at.y);
                    }
                    return;
                }
            }
        };
        self.put_back(file, held, at.y);
    }

    /// The line of a side of `file` where the passage begins that was read there, if the file is shown
    /// as it reads: shown now, if it was left out.
    fn passage_begun_at(&mut self, file: usize, base: bool, no: u32) -> Option<u32> {
        if self.doc.as_ref()?.passage_at(file, base, no).is_some() {
            return Some(no);
        }
        let row = self.passage_row(file, base, no)?;
        let passage = self.doc.as_ref()?.read_row(row)?;
        Some(if base { passage.old.0 } else { passage.new.0 })
    }

    /// Scrolls to have `held` of `file` `y` from the top of the view, where it stays until the reader
    /// scrolls.
    pub(crate) fn put_back(&mut self, file: usize, held: Held, y: f32) {
        let Some(row) = self.row_back(file, held) else { return };
        self.show_file_of_row(row);
        self.set_scroll_y(self.layout.top(row) - y);
        self.back_at = Some(BackAt { diff: self.doc_serial, file, at: held, y, left: self.scroll_y() });
    }

    fn row_back(&self, file: usize, held: Held) -> Option<usize> {
        let doc = self.doc.as_ref().filter(|d| d.is_shown(file))?;
        match held {
            Held::Header => Some(doc.file_rows[file] as usize),
            Held::Line(line) => doc.line_row(line).map(|r| r as usize),
            Held::Passage(base, no) => doc.passage_at(file, base, no),
        }
    }

    /// The file with the line gone back to, while that is still there.
    pub(crate) fn file_gone_back_to(&self) -> Option<usize> {
        self.back_to(self.scroll_y())?;
        self.back_at.as_ref().filter(|b| !matches!(b.at, Held::Header)).map(|b| b.file)
    }

    /// Where the view goes as the heights change, scrolled to `now` before: to the line gone back to,
    /// while it is still there.
    pub(crate) fn back_to(&self, now: f32) -> Option<f32> {
        let is_seen = |file: usize| !self.one_file || self.view_file == file;
        let back = self.back_at.as_ref().filter(|b| b.diff == self.doc_serial && b.left == now && is_seen(b.file))?;
        Some(self.layout.top(self.row_back(back.file, back.at)?) - back.y)
    }

    /// Rows came or went, with the view scrolled to `now` before: what was gone back to is where it
    /// was, if the view is still there. Whether it is.
    pub(crate) fn stay_back(&mut self, now: f32) -> bool {
        let Some(y) = self.back_to(now) else { return false };
        self.set_scroll_y(y);
        let left = self.scroll_y();
        if let Some(b) = &mut self.back_at {
            b.left = left;
        }
        true
    }
}

impl Workspace {
    fn stop(&self, cx: &gpui::App) -> Option<Stop> {
        let review = self.active_review()?;
        let r = review.read(cx);
        let file = r.file.is_some().then(|| FileStop {
            // The tree beside it goes on from where it is.
            spec: TabSpec { temporary: true, look: None, tree: None, ..TabSpec::from_state(&r.tab_state(cx)) },
            opener: r.opener.clone(),
            has_panel: r.has_panel,
            lists: if r.owns_locations() { Some(review.clone()) } else { r.lists.clone() },
            revisions: r.revisions.as_ref().map(|f| f.list.clone()),
        });
        let beside = r.list_beside(cx).filter(|l| l.read(cx).file.is_none()).and_then(|l| Some((l.downgrade(), l.read(cx).look()?)));
        Some(Stop { review: review.downgrade(), file, look: r.look(), beside })
    }

    fn remember_stop(&mut self, stop: Option<Stop>) {
        let Some(stop) = stop else { return };
        self.history.forward.clear();
        if let Some(last) = self.history.back.last_mut().filter(|l| l.is(&stop)) {
            // What is beside it can be another comparison by now.
            last.beside = stop.beside;
            return;
        }
        self.history.back.push(stop);
        if self.history.back.len() > MOST {
            self.history.back.remove(0);
        }
    }

    /// Before something else is gone to: Back returns here.
    pub fn leave(&mut self, cx: &gpui::App) {
        self.remember_stop(self.stop(cx));
    }

    /// `review` went somewhere else in what it shows, from `look`; it comes to the front if
    /// another tab is shown.
    pub fn jumped(&mut self, review: &Entity<Review>, look: Option<Look>, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.active_review() == Some(review);
        let stop = self.stop(cx).map(|s| match s.beside {
            _ if here => Stop { look, ..s },
            // It has gone there by now.
            Some((list, _)) if list == review.downgrade() => Stop { beside: look.map(|l| (list, l)), ..s },
            _ => s,
        });
        self.remember_stop(stop);
        if !here {
            let field = self.panel_field(window, cx);
            self.bring(review, field, window, cx);
        }
        cx.notify();
    }

    /// The side panel's field, if the keys go there.
    fn panel_field(&self, window: &Window, cx: &gpui::App) -> Option<Entity<InputState>> {
        self.active_review().map(|r| field_of(r, cx)).filter(|i| i.focus_handle(cx).is_focused(window))
    }

    /// Shows the tab of `review`. The keys stay in the side panel's `field` if it shows there too.
    fn bring(&mut self, review: &Entity<Review>, field: Option<Entity<InputState>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tabs.iter().position(|t| t == review) else { return };
        if ix != self.active {
            self.activate(ix, window, cx);
        }
        if let Some(field) = field.filter(|f| *f == field_of(review, cx)) {
            window.focus(&field.focus_handle(cx), cx);
        }
    }

    /// The active tab or the owner of the list beside it. Ignore late replies from other tabs.
    fn showing(&self, from: &Entity<Review>, panel: bool, cx: &gpui::App) -> bool {
        self.active_review().is_some_and(|active| {
            active == from || panel && active.read(cx).list_beside(cx).as_ref() == Some(from)
        })
    }

    /// A file's tab (not shown yet) that shows `file` as it is in `rev`, opened from `from`; `list`: beside
    /// the panel of that one.
    fn file_tab(&mut self, from: &Entity<Review>, file: FileRef, rev: Option<String>, list: Option<&Entity<Review>>, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let r = from.read(cx);
        let spec = TabSpec::of_file(file, true, &r.tab_state(cx));
        // A language server needs the repository's identity before the tab has read it itself.
        let (info, left_out, its_opener) = (r.info.clone(), r.left_out.clone(), r.opener.clone());
        let opener = if self.tabs.contains(from) { Some(from.downgrade()) } else { its_opener };
        let lists = list.filter(|l| l.read(cx).file.is_some()).cloned();
        let tab = self.make_review(spec, false, window, cx);
        tab.update(cx, |r, cx| {
            (r.info, r.left_out, r.opener, r.has_panel, r.lists) = (info, left_out, opener, list.is_some(), lists);
            r.start_from(from, cx);
            r.start_at(rev, cx);
        });
        tab
    }

    /// Puts `tab` in the window's temporary tab, or in a new one after `from`.
    pub fn show_temporary(&mut self, from: &Entity<Review>, tab: &Entity<Review>, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.iter().position(|t| t.read(cx).temporary) {
            Some(ix) => self.replace_tab(ix, tab, window, cx),
            None => self.insert_after(from, tab),
        }
    }

    pub fn insert_after(&mut self, from: &Entity<Review>, tab: &Entity<Review>) {
        let at = self.tabs.iter().position(|t| t == from).map_or(self.tabs.len(), |i| i + 1);
        self.tabs.insert(at, tab.clone());
        if self.active >= at && self.tabs.len() > 1 {
            self.active += 1;
        }
    }

    /// Puts `tab` where another is.
    fn replace_tab(&mut self, ix: usize, tab: &Entity<Review>, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs[ix] == *tab {
            return;
        }
        let temporary = self.tabs[ix].read(cx).temporary;
        let old = std::mem::replace(&mut self.tabs[ix], tab.clone());
        tab.update(cx, |r, _| r.temporary = temporary);
        old.update(cx, |r, cx| r.dismiss_beside(cx));
        self.hand_over(&old, cx);
        if ix == self.active {
            self.activate(ix, window, cx);
        }
    }

    /// What was opened from `gone` belongs to the tab that was opened from itself.
    pub fn hand_over(&self, gone: &Entity<Review>, cx: &mut Context<Self>) {
        let from = gone.read(cx).opener.clone();
        for tab in &self.tabs {
            tab.update(cx, |r, _| {
                if r.opener.as_ref().is_some_and(|o| *o == gone.downgrade()) {
                    r.opener = from.clone();
                }
            });
        }
    }

    /// Keeps tab `ix`: what is gone to next opens beside it.
    pub fn keep_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix).filter(|t| t.read(cx).temporary).cloned() else { return };
        tab.update(cx, |r, _| r.temporary = false);
        let kept = Some(tab.entity_id());
        self.kept = kept;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(KEPT_RING).await;
            // Not the ring of one kept since.
            this.update(cx, |this, cx| {
                if this.kept == kept {
                    this.kept = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        self.save(cx);
        cx.notify();
    }

    pub fn open_locations(&mut self, from: &Entity<Review>, name: &Name, list: &Locations, window: &mut Window, cx: &mut Context<Self>) {
        if !self.showing(from, true, cx) {
            return;
        }
        let Some(opener) = self.active_review().cloned() else { return };
        let to = match list {
            Locations::Definitions(results) => {
                let Some(first) = results.definitions.first() else { return };
                spot_of(first, &name.spot.version)
            }
            Locations::References(_) => name.spot.clone(),
        };
        self.leave(cx);
        let file = FileRef { path: to.path.clone(), version: to.version.clone() };
        let tab = self.file_tab(&opener, file, name.rev.clone(), None, window, cx);
        crate::ui::set_panels(cx, |p| p.side_open = true);
        tab.update(cx, |r, cx| {
            r.land(&to, cx);
            r.list_locations(name, list, window, cx);
        });
        self.show_temporary(&opener, &tab, window, cx);
        self.bring(&tab, None, window, cx);
    }

    /// Goes to `to`, asked for in `from` (`listed`: in its side panel): in the tab shown if it has
    /// it, else in the file's own, else in the temporary one. A list goes through its files in the
    /// tab it is in.
    pub fn go_to(&mut self, from: &Entity<Review>, to: &Spot, rev: Option<String>, listed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(here) = self.active_review().cloned().filter(|_| self.showing(from, listed, cx)) else { return };
        self.leave(cx);
        let field = self.panel_field(window, cx);
        let shows = |r: &Entity<Review>, cx: &gpui::App| {
            let r = r.read(cx);
            r.shows_spot(to) && r.read_rev(&to.version) == rev
        };
        let in_file = here.read(cx).file.is_some() && shows(&here, cx);
        let file = FileRef { path: to.path.clone(), version: to.version.clone() };
        let list = listed.then(|| from.read(cx).list_beside(cx).unwrap_or_else(|| from.clone()));
        let there = match &list {
            Some(list) if shows(list, cx) => list.clone(),
            _ if in_file => here,
            Some(list) if list.read(cx).owns_locations() => self.file_tab(list, file, rev, Some(list), window, cx),
            _ => self.visit(list.as_ref().unwrap_or(from), file, rev, list.as_ref(), window, cx),
        };
        there.update(cx, |r, cx| r.land(to, cx));
        if !self.tabs.contains(&there) {
            self.replace_tab(self.active, &there, window, cx);
        }
        self.bring(&there, field, window, cx);
        self.save(cx);
        cx.notify();
    }

    /// The tab of `file`: its own if it has one, else the temporary one. `list`: what it is listed
    /// in, which shows beside it.
    fn visit(&mut self, from: &Entity<Review>, file: FileRef, rev: Option<String>, list: Option<&Entity<Review>>, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let root = from.read(cx).root();
        if let Some(tab) = self.tabs.iter().find(|t| t.read(cx).is_tab_of(&file, &root, cx)).cloned() {
            let link = list.filter(|l| **l != tab && !l.read(cx).comes_from(&tab, cx)).map(|l| (l.downgrade(), l.read(cx).file.is_some().then(|| l.clone())));
            tab.update(cx, |r, cx| {
                r.has_panel |= list.is_some();
                if let Some((opener, lists)) = link {
                    (r.opener, r.lists) = (Some(opener), lists);
                }
                if rev.is_some() {
                    r.stale = false;
                    if !r.started() {
                        r.start_at(rev, cx);
                    } else if r.new_side.as_ref() != Some(&rev) {
                        r.load_file(rev, cx);
                    }
                }
            });
            return tab;
        }
        let tab = self.file_tab(from, file, rev, list, window, cx);
        self.show_temporary(from, &tab, window, cx);
        tab
    }

    /// Remembers tab `ix`, which is being closed.
    pub fn remember_closed(&mut self, ix: usize, cx: &gpui::App) {
        let r = self.tabs[ix].read(cx);
        let spec = TabSpec::from_state(&r.tab_state(cx));
        // What is being written in it is back when its branch is shown again.
        r.put_away_texts(cx);
        self.closed.push(Closed { at: ix, spec, opener: r.opener.clone(), has_panel: r.has_panel, lists: r.lists.clone() });
        if self.closed.len() > MOST_CLOSED {
            self.closed.remove(0);
        }
    }

    /// ⇧⌘T: opens the tab closed last, where it was, with what was read in it.
    pub fn reopen_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Closed { at, mut spec, opener, has_panel, lists }) = self.closed.pop() else { return };
        self.leave(cx);
        let open = |t: &Entity<Review>| spec.file.as_ref().is_some_and(|f| t.read(cx).is_tab_of(f, &spec.path, cx));
        if let Some(ix) = self.tabs.iter().position(open) {
            return self.activate(ix, window, cx);
        }
        // There is one temporary tab at most.
        spec.temporary &= !self.tabs.iter().any(|t| t.read(cx).temporary);
        let tab = self.make_review(spec, false, window, cx);
        tab.update(cx, |r, cx| {
            (r.opener, r.has_panel, r.lists) = (opener, has_panel, lists);
            r.ensure_loaded(cx);
        });
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, tab);
        // Left for the one opened, not for the one now in its place.
        if self.active >= at && self.tabs.len() > 1 {
            self.active += 1;
        }
        self.activate(at, window, cx);
        self.save(cx);
    }

    /// ⌘[ and ⌘]: back to where the last jump was from, and forward again.
    pub fn step_history(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.stop(cx);
        loop {
            let from = if forward { &mut self.history.forward } else { &mut self.history.back };
            let Some(stop) = from.pop() else { return cx.notify() };
            // Nothing moved since.
            if here.as_ref().is_some_and(|h| h.is(&stop)) {
                continue;
            }
            let open = stop.review.upgrade().filter(|r| self.tabs.contains(r));
            let review = match (open, stop.file) {
                (Some(r), file) => {
                    // It may show another revision by now.
                    if let Some(file) = file.and_then(|f| f.spec.file) {
                        r.update(cx, |r, cx| r.turn_to(file, cx));
                    }
                    r
                }
                (None, Some(file)) => self.show_again(file, window, cx),
                // Its tab was closed.
                (None, None) => continue,
            };
            if here.as_ref().is_some_and(|h| h.review == review.downgrade() && h.look == stop.look && h.file() == review.read(cx).file.as_ref()) {
                continue;
            }
            if let Some(look) = stop.look {
                review.update(cx, |r, cx| r.look_again(look, cx));
            }
            // The list beside it is of the comparison it was of.
            if let Some((list, look)) = stop.beside
                && let Some(list) = list.upgrade().filter(|l| review.read(cx).list_beside(cx).as_ref() == Some(l) && !l.read(cx).compares(&look))
            {
                list.update(cx, |r, cx| r.look_again(look, cx));
            }
            self.bring(&review, None, window, cx);
            let to = if forward { &mut self.history.back } else { &mut self.history.forward };
            to.extend(here);
            self.save(cx);
            return cx.notify();
        }
    }
}

impl Workspace {
    /// A file that another one took the tab of, or that was closed: in the tab of its list if that is
    /// still there, else in its own, else in the temporary one.
    fn show_again(&mut self, stop: FileStop, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let FileStop { spec, opener, has_panel, lists, revisions } = stop;
        let Some(file) = spec.file.clone() else { return self.make_review(spec, true, window, cx) };
        let its_list = lists.as_ref().filter(|l| l.read(cx).owns_locations());
        if its_list.is_none() && let Some(tab) = self.tabs.iter().find(|t| t.read(cx).is_tab_of(&file, &spec.path, cx)).cloned() {
            return tab;
        }
        let opener = opener.and_then(|o| o.upgrade()).filter(|o| self.tabs.contains(o));
        let own = its_list.filter(|l| l.read(cx).file.as_ref() == Some(&file)).cloned();
        let of_list = its_list.and_then(|l| self.tabs.iter().position(|t| t == l || t.read(cx).lists.as_ref() == Some(l)));
        let tab = match own {
            Some(list) => {
                // Not read while it was in no tab.
                list.update(cx, |r, _| r.stale = r.started());
                list
            }
            None => {
                let tab = self.make_review(spec, false, window, cx);
                tab.update(cx, |r, cx| {
                    (r.has_panel, r.lists) = (has_panel, lists);
                    if let Some(list) = revisions {
                        r.go_through(list, cx);
                    }
                    r.start_at(None, cx);
                });
                tab
            }
        };
        tab.update(cx, |r, _| (r.opener, r.temporary) = (opener.as_ref().map(|o| o.downgrade()), true));
        match (of_list, opener.or_else(|| self.active_review().cloned())) {
            (Some(ix), _) => self.replace_tab(ix, &tab, window, cx),
            (None, Some(from)) => self.show_temporary(&from, &tab, window, cx),
            (None, None) => self.tabs.push(tab.clone()),
        }
        tab
    }
}

/// The field of the side panel beside `review`.
fn field_of(review: &Entity<Review>, cx: &gpui::App) -> Entity<InputState> {
    review.read(cx).list_beside(cx).unwrap_or_else(|| review.clone()).read(cx).search_input.clone()
}

impl Review {
    /// Whether this is the tab of `file` in the worktree `root`. One that a list goes through its
    /// files in isn't any file's.
    pub fn is_tab_of(&self, file: &FileRef, root: &std::path::Path, cx: &gpui::App) -> bool {
        let listing = self.owns_locations() && self.showing_results() || self.lists.as_ref().is_some_and(|l| l.read(cx).showing_results());
        !listing && self.file.as_ref().is_some_and(|f| f.path == file.path && f.version.rev == file.version.rev) && self.root() == root
    }

    /// The name that match `m` of the diff is, if it is all of one.
    pub fn name_of_match(&self, m: dv_core::Match) -> Option<crate::navigation::Name> {
        let doc = self.doc.as_ref()?;
        let row = doc.line_row(m.line)? as usize;
        let side = match doc.rows[row] {
            r if !doc.split_file(r.file as usize) => SelSide::Unified,
            r if r.right == m.line => SelSide::New,
            _ => SelSide::Old,
        };
        let name = self.name_in(row, side, m.start as usize)?;
        (name.spot.range == (m.start as usize..m.end as usize)).then_some(name)
    }
}

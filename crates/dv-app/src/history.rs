//! Back and forward: the places that were gone from, in whichever tab.

use crate::commits_view::{CommitsState, Selection};
use crate::file_tab::FileRef;
use crate::navigation::Spot;
use crate::review::{Review, TabSpec};
use crate::selection::SelSide;
use crate::workspace::Workspace;
use dv_core::RowKind;
use dv_core::doc::NO_ROW;
use gpui::{Context, Entity, Focusable, WeakEntity, Window};

/// Places remembered.
const MOST: usize = 200;

/// What was read in a tab: the line at the top of the view.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    shown: Selection,
    /// The commit shown: the list may be another one by then.
    commit: Option<String>,
    path: String,
    base: bool,
    line: u32,
    /// Where the line starts, from the top of the view.
    y: f32,
    landed: Option<Spot>,
}

/// A tab, and what was read in it.
#[derive(Clone)]
pub struct Stop {
    review: WeakEntity<Review>,
    /// How to open a file's tab again: files gone to take each other's place.
    file: Option<(TabSpec, Option<WeakEntity<Review>>, bool)>,
    look: Option<Look>,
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
        let doc = self.doc.as_ref().filter(|d| !d.rows.is_empty())?;
        let top = self.top_row();
        let (row, line) = doc.rows[top..].iter().enumerate().filter(|(_, r)| r.kind == RowKind::Line).find_map(|(i, r)| {
            let l = if r.right != NO_ROW { r.right } else { r.index };
            Some((top + i, doc.diff.lines.get(l as usize)?))
        })?;
        let base = line.new_no == 0;
        let file = &doc.diff.files[doc.rows[row].file as usize];
        Some(Look {
            shown: self.shown,
            commit: self.commit_of(self.shown),
            path: if base { file.old_path.clone() } else { file.new_path.clone() }?,
            base,
            line: if base { line.old_no } else { line.new_no },
            y: self.layout.top(row) - self.nav_y(),
            landed: self.nav.landed.clone(),
        })
    }

    /// Shows what was read then, once it is there.
    pub fn look_again(&mut self, mut look: Look, cx: &mut Context<Self>) {
        if look.commit.is_some() && look.commit != self.commit_of(look.shown) {
            let CommitsState::Ready(c) = &self.commits else { return };
            let Some(i) = c.list.iter().position(|c| Some(&c.sha) == look.commit.as_ref()) else { return };
            look.shown = Selection::Commit(i);
        }
        if look.shown != self.shown {
            self.select(look.shown, cx);
        }
        self.pending_look = Some(look);
        self.apply_pending_look(cx);
    }

    pub fn apply_pending_look(&mut self, cx: &mut Context<Self>) {
        let drawn = f32::from(self.diff_scroll.bounds().size.height) > 0.;
        let ready = self.doc.is_some() && drawn && matches!(self.state, crate::review::LoadState::Ready);
        let Some(look) = self.pending_look.take_if(|l| ready && l.shown == self.shown) else { return };
        self.point_away(cx);
        self.nav.landed = look.landed.filter(|spot| self.row_of_spot(spot).is_some());
        let Some(file) = self.file_of(&look.path, look.base) else { return };
        self.show_hidden(&[file], cx);
        match self.line_numbered(file, look.base, look.line) {
            Some(line) => {
                let Some(doc) = self.doc.as_mut() else { return };
                let row = doc.reveal_line(line) as usize;
                self.rows_changed();
                self.show_file_of_row(row);
                self.set_scroll_y(self.layout.top(row) - look.y);
            }
            // It was around the hunks, and isn't shown any more.
            None => self.go_to_line(file, look.line, cx),
        }
        cx.notify();
    }
}

impl Workspace {
    fn stop(&self, cx: &gpui::App) -> Option<Stop> {
        let review = self.active_review()?;
        let r = review.read(cx);
        let file = r.file.is_some().then(|| (TabSpec::from_state(&r.tab_state()), r.opener.clone(), r.has_panel));
        Some(Stop { review: review.downgrade(), file, look: r.look() })
    }

    fn remember_stop(&mut self, stop: Option<Stop>) {
        let Some(stop) = stop else { return };
        self.history.forward.clear();
        if self.history.back.last().is_some_and(|l| l.review == stop.review && l.look == stop.look) {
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
        let stop = self.stop(cx).map(|s| if here { Stop { look, ..s } } else { s });
        self.remember_stop(stop);
        if !here {
            self.bring(review, window, cx);
        }
        cx.notify();
    }

    /// Shows the tab of `review`. The keys stay in the side panel's field if they are there.
    fn bring(&mut self, review: &Entity<Review>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tabs.iter().position(|t| t == review) else { return };
        let of = |r: &Entity<Review>, cx: &gpui::App| r.read(cx).panel_owner(cx).unwrap_or_else(|| r.clone()).read(cx).search_input.clone();
        let field = self.active_review().map(|r| of(r, cx)).filter(|i| i.focus_handle(cx).is_focused(window));
        if ix != self.active {
            self.activate(ix, window, cx);
        }
        if let Some(field) = field.filter(|f| *f == of(review, cx)) {
            window.focus(&field.focus_handle(cx), cx);
        }
    }

    /// Goes to `to`, asked for in `from`: in the tab shown if it has it, in the diff, or in the
    /// tab that files gone to share. `from_panel`: picked in the side panel.
    pub fn go_to(&mut self, from: &Entity<Review>, to: &Spot, rev: Option<String>, from_panel: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.active_review() else { return };
        let panel = from_panel && active.read(cx).has_panel && active.read(cx).panel_owner(cx).as_ref() == Some(from);
        if active != from && !panel {
            return;
        }
        self.leave(cx);
        let owner = from.read(cx).panel_owner(cx).unwrap_or_else(|| from.clone());
        let shows = |r: &Review| r.shows_spot(to) && r.read_rev(&to.version) == rev;
        let here = self.active_review().cloned().filter(|h| h.read(cx).file.is_some() && shows(h.read(cx)));
        let in_diff = Some(owner.clone()).filter(|d| shows(d.read(cx)));
        let there = if from_panel { in_diff.or(here) } else { here.or(in_diff) };
        let there = there.unwrap_or_else(|| {
            // What is listed stays in view.
            let panel = from_panel || from.read(cx).has_panel || owner.read(cx).lists_found();
            let file = FileRef { path: to.path.clone(), version: to.version.clone() };
            self.visit(&owner, file, rev, panel, window, cx)
        });
        there.update(cx, |r, cx| r.land(to, cx));
        self.bring(&there, window, cx);
        self.save(cx);
        cx.notify();
    }

    /// The tab of `file`: its own if it has one, else the one that files gone to from `opener`
    /// share.
    fn visit(&mut self, opener: &Entity<Review>, file: FileRef, rev: Option<String>, panel: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let (root, branch, title) = {
            let r = opener.read(cx);
            (r.root(), r.branch_override().map(str::to_owned), r.tab_state().title)
        };
        if let Some(tab) = self.tabs.iter().find(|t| t.read(cx).is_tab_of(&file, &root)).cloned() {
            let link = panel && tab != *opener && !opener.read(cx).comes_from(&tab, cx);
            tab.update(cx, |r, cx| {
                r.has_panel |= panel;
                if link {
                    r.opener = Some(opener.downgrade());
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
        let spec = TabSpec { path: root, branch, title, file: Some(file), ..TabSpec::default() };
        self.open_visit(spec, rev, Some(opener.downgrade()), panel, window, cx)
    }

    fn open_visit(&mut self, spec: TabSpec, rev: Option<String>, opener: Option<WeakEntity<Review>>, panel: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let review = self.make_review(spec, false, window, cx);
        review.update(cx, |r, cx| {
            (r.opener, r.has_panel, r.visits) = (opener.clone(), panel, true);
            r.start_at(rev, cx);
        });
        let opener = opener.and_then(|o| o.upgrade());
        let shares = |t: &Entity<Review>| {
            let r = t.read(cx);
            r.visits && r.opener.as_ref().and_then(|o| o.upgrade()) == opener
        };
        if let Some(ix) = self.tabs.iter().position(shares) {
            self.tabs[ix] = review.clone();
            if ix == self.active {
                // The tab shown is another one now.
                self.active_key = None;
                window.focus(&review.read(cx).diff_focus.clone(), cx);
            }
        } else {
            let at = opener.and_then(|o| self.tabs.iter().position(|t| *t == o)).map_or(self.tabs.len(), |i| i + 1);
            self.tabs.insert(at, review.clone());
            if self.active >= at {
                self.active += 1;
            }
        }
        review
    }

    /// ⌘[ and ⌘]: back to where the last jump was from, and forward again.
    pub fn step_history(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.stop(cx);
        loop {
            let from = if forward { &mut self.history.forward } else { &mut self.history.back };
            let Some(stop) = from.pop() else { return cx.notify() };
            let open = stop.review.upgrade().filter(|r| self.tabs.contains(r));
            let review = match (open, stop.file) {
                (Some(r), _) => r,
                (None, Some((spec, opener, panel))) => {
                    let same = spec.file.as_ref().and_then(|f| self.tabs.iter().find(|t| t.read(cx).is_tab_of(f, &spec.path)).cloned());
                    let opener = opener.filter(|o| o.upgrade().is_some_and(|o| self.tabs.contains(&o)));
                    same.unwrap_or_else(|| self.open_visit(spec, None, opener, panel, window, cx))
                }
                // Its tab was closed.
                (None, None) => continue,
            };
            // Nothing moved since.
            if here.as_ref().is_some_and(|h| h.review == review.downgrade() && h.look == stop.look) {
                continue;
            }
            if let Some(look) = stop.look {
                review.update(cx, |r, cx| r.look_again(look, cx));
            }
            self.bring(&review, window, cx);
            let to = if forward { &mut self.history.back } else { &mut self.history.forward };
            to.extend(here);
            self.save(cx);
            return cx.notify();
        }
    }
}

impl Review {
    /// Whether this is the tab of `file` in the worktree `root`.
    pub fn is_tab_of(&self, file: &FileRef, root: &std::path::Path) -> bool {
        self.file.as_ref().is_some_and(|f| f.path == file.path && f.version.rev == file.version.rev) && self.root() == root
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

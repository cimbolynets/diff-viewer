//! Files marked viewed (V): a mark is of a file's change in the comparison shown
//! ([`dv_core::marks`]). A viewed file is folded, and unfolds once it is unmarked or changes; then
//! only what is new in it can be shown ([`dv_core::since_viewed`]).

use crate::commits_view::{CommitsState, Selection};
use crate::review::{LoadState, Review, Which};
use dv_core::Target;
use dv_core::git::DiffSpec;
use dv_core::marks::{Mark, View, which};
use dv_core::since_viewed::{Marked, New, News};
use dv_core::tree::TreeRow;
use gpui::{App, Context};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

/// Whether `name` is of what is checked out: it names another commit once that changes.
fn moves(name: &str) -> bool {
    name == "HEAD" || name.starts_with('@') || ["HEAD~", "HEAD^", "HEAD@"].iter().any(|p| name.starts_with(p))
}

fn owned((old, path): (bool, &str)) -> Which {
    (old, path.to_owned())
}

impl Review {
    /// The comparison viewed marks are kept by: the one shown, by its names (a new commit or a
    /// rebase keeps its marks) but for those that move with the checkout, which are the commits
    /// they were; one of its commits; or the uncommitted changes of a worktree, on a commit,
    /// however they are shown. That of the diff still shown while another loads; none in a
    /// file's own tab, and while what is shown isn't known.
    pub(crate) fn viewed_key(&self) -> Option<String> {
        if self.file.is_some() {
            return None;
        }
        if let Some(before) = self.before() {
            return before.viewed.clone();
        }
        let worktree = || self.info.as_ref().map(|i| i.root.display().to_string());
        let uncommitted = |on: &str| Some(format!("uncommitted on {on} in {}", worktree()?));
        match self.shown {
            Selection::All => {
                let spec = self.shown_spec.as_ref()?;
                let base = if moves(&spec.base) { self.old_side.clone()? } else { spec.base.clone() };
                Some(match &spec.target {
                    Target::Rev(t) => {
                        let target = if moves(t) { self.target_commit.clone()? } else { t.clone() };
                        DiffSpec { base, target: Target::Rev(target), ..spec.clone() }.range()
                    }
                    Target::WorkingTree if matches!(spec.base.as_str(), "HEAD" | "@") => uncommitted(&base)?,
                    Target::WorkingTree => format!("{} in {}", DiffSpec { base, ..spec.clone() }.range(), worktree()?),
                })
            }
            Selection::Commit(i) => {
                let CommitsState::Ready(c) = &self.commits else { return None };
                Some(format!("commit {}", c.list.get(i)?.sha))
            }
            Selection::Wip => uncommitted(&self.part(Selection::Wip)?.old),
            Selection::Since => {
                let part = self.part(Selection::Since)?;
                let on = format!("since {} on {}", part.from, self.branch_shown.as_ref()?);
                Some(if part.new.is_some() { on } else { format!("{on} in {}", worktree()?) })
            }
        }
    }

    fn common_dir(&self) -> Option<&Path> {
        self.info.as_ref().map(|i| i.common_dir.as_path())
    }

    /// Has the marks of the repository read, once it is known.
    pub(crate) fn want_marks(&self, cx: &mut App) {
        if let Some(common) = self.common_dir() {
            crate::marks::read(common, &self.repo, cx);
        }
    }

    /// How each file of the diff shown is marked: none while that isn't known.
    pub(crate) fn views_of(&self, cx: &App) -> Vec<View> {
        let (Some(doc), Some(key), Some(common)) = (self.doc.as_ref(), self.viewed_key(), self.common_dir()) else { return Vec::new() };
        let Some(kept) = crate::marks::of(common, cx) else { return Vec::new() };
        if doc.changes.len() != doc.diff.files.len() {
            return Vec::new();
        }
        let mut views = kept.viewed.of(&key, doc.diff.files.iter().zip(&doc.changes).map(|(f, c)| (f.old_path.as_deref(), f.new_path.as_deref(), c.as_str())));
        // What changed is only what they are compared with.
        for (f, _) in self.changed_marks(&views, cx).into_iter().filter(|(f, m)| self.news_of(*f, m) == Some(News::Nothing)) {
            views[f] = View::Yes;
        }
        views
    }

    /// The files that `views` says changed since they were marked, with their marks.
    fn changed_marks<'a>(&self, views: &[View], cx: &'a App) -> Vec<(usize, &'a Mark)> {
        let changed: Vec<usize> = (0..views.len()).filter(|&f| views[f] == View::Changed).collect();
        let (Some(doc), Some(key), Some(common)) = (self.doc.as_ref().filter(|_| !changed.is_empty()), self.viewed_key(), self.common_dir()) else { return Vec::new() };
        let marks = crate::marks::of(common, cx).map(|k| k.viewed.marks(&key)).unwrap_or_default();
        let mark = |f: usize| marks.get(&which(doc.diff.files[f].old_path.as_deref(), doc.diff.files[f].new_path.as_deref())).copied();
        changed.into_iter().filter_map(|f| Some((f, mark(f)?))).collect()
    }

    /// What there is new in file `f` since `mark`, as far as that was looked into.
    fn news_of(&self, f: usize, mark: &Mark) -> Option<News> {
        self.doc.as_ref()?.news.get(&f).filter(|n| n.viewed == mark.change).map(|n| n.news)
    }

    pub(crate) fn view(&self, file: usize) -> View {
        self.views.get(file).copied().unwrap_or_default()
    }

    /// Whether how the files are marked is known: until then none can be marked.
    pub(crate) fn views_known(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| !d.diff.files.is_empty() && self.views.len() == d.diff.files.len())
    }

    /// Follows the marks: a file viewed since is folded, one that isn't any more unfolded, and
    /// the code read stays where it is on screen.
    pub(crate) fn follow_views(&mut self, cx: &mut Context<Self>) {
        self.follow_views_of(None, cx);
    }

    /// [`Self::follow_views`], with file `own` just marked or unmarked by the reader: its header
    /// stays where it is instead, as F keeps it.
    fn follow_views_of(&mut self, own: Option<usize>, cx: &mut Context<Self>) {
        // Its marks are kept while it is shown: noted once a day.
        let now = dv_core::comments::now();
        if let (Some(common), Some(key)) = (self.common_dir().map(Path::to_owned), self.viewed_key())
            && crate::marks::of(&common, cx).and_then(|k| k.viewed.comparisons.get(&key)).is_some_and(|m| m.marked < now - dv_core::marks::SHOWN_EVERY)
        {
            crate::marks::change_viewed(&common, cx, |v| {
                v.shown(&key, now);
            });
        }
        let views = self.views_of(cx);
        self.look_for_news(&views, cx);
        self.keep_what_wasnt(&views, cx);
        self.end_since_viewed(&views, cx);
        if views == self.views {
            // Of other files, maybe.
            return self.close_viewed_dirs();
        }
        // The marks known only now fold no file that was open where it was read.
        let open = self.file_gone_back_to().filter(|_| self.views.is_empty());
        let was = std::mem::replace(&mut self.views, views);
        self.close_viewed_dirs();
        let Some(doc) = self.doc.as_ref() else { return };
        let viewed = |v: &[View], f: usize| v.get(f) == Some(&View::Yes);
        let turned: Vec<(usize, bool)> = (0..doc.diff.files.len())
            .filter(|&f| viewed(&was, f) != viewed(&self.views, f))
            .map(|f| (f, viewed(&self.views, f)))
            .filter(|&(f, fold)| doc.is_folded(f) != fold && open != Some(f))
            .collect();
        match turned[..] {
            [] => {}
            [(file, _)] if Some(file) == own => self.toggle_fold(file, cx),
            _ => {
                let mut states: Vec<Option<(bool, bool)>> = vec![None; doc.diff.files.len()];
                for &(f, fold) in &turned {
                    states[f] = Some((fold, doc.is_card_open(f)));
                }
                self.settle_scroll();
                let (now, place) = (self.scroll_y(), self.place());
                if let Some(doc) = self.doc.as_mut() {
                    doc.set_displays(|f| states[f]);
                }
                self.rows_changed();
                if !self.stay_held(now) && let Some(place) = place {
                    self.go_back_to(&place, place.file);
                }
            }
        }
        cx.notify();
    }

    /// Looks into what is new in the files that changed since they were marked viewed, where that
    /// isn't known: the diff was read before the marks, say.
    fn look_for_news(&mut self, views: &[View], cx: &mut Context<Self>) {
        let asked = self.news_asked == self.doc_serial;
        let open = |n: Option<News>| n.is_none() || n == Some(News::Asked) && !asked;
        let files: Vec<(usize, Mark)> = self.changed_marks(views, cx).into_iter().filter(|(f, m)| m.sides.is_some() && open(self.news_of(*f, m))).map(|(f, m)| (f, m.clone())).collect();
        let store = self.common_dir().and_then(|common| crate::marks::of(common, cx)?.store.clone());
        let (Some(store), Some(doc), false) = (store, self.doc.as_mut(), files.is_empty()) else { return };
        doc.news.extend(files.iter().map(|(f, m)| (*f, New::asked(m.change.clone()))));
        let (diff, serial) = (doc.diff.clone(), self.doc_serial);
        self.news_asked = serial;
        let (repo, base) = (self.repo.clone(), self.old_rev_shown());
        let marked = Marked { store, files: files.into_iter().map(|(_, m)| (m, false)).collect(), known: Vec::new() };
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { marked.news(&repo, &|| base.clone(), &diff) }).await;
            crate::pause("news").await;
            this.update(cx, |this, cx| {
                let Some(doc) = this.doc.as_mut().filter(|_| this.doc_serial == serial) else { return };
                for (f, found) in found {
                    doc.news.entry(f).and_modify(|n| if n.viewed == found.viewed { *n = found });
                }
                this.follow_views(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// How many lines what is new in file `file` since it was viewed adds and removes, if that can be
    /// shown alone.
    pub(crate) fn since_viewed_counts(&self, file: usize) -> Option<(u32, u32)> {
        match self.doc.as_ref().filter(|_| self.view(file) == View::Changed)?.news.get(&file)?.news {
            News::Something { additions, deletions } => Some((additions, deletions)),
            _ => None,
        }
    }

    /// Whether what is new in file `file` since it was viewed can be shown alone.
    pub(crate) fn has_since_viewed(&self, file: usize) -> bool {
        self.since_viewed_counts(file).is_some()
    }

    fn which_file(&self, file: usize) -> Option<Which> {
        self.doc.as_ref()?.diff.files.get(file).map(|f| owned(which(f.old_path.as_deref(), f.new_path.as_deref())))
    }

    /// Whether that is asked for of file `file`.
    pub(crate) fn wants_since_viewed(&self, file: usize) -> bool {
        !self.since_viewed.is_empty() && self.which_file(file).is_some_and(|w| self.since_viewed.contains(&w))
    }

    /// Shows only what is new in file `file` since it was viewed, or all of its change again.
    pub fn toggle_since_viewed(&mut self, file: usize, cx: &mut Context<Self>) {
        // Another comparison is on its way: this one's files are read no more.
        let ready = matches!(self.state, LoadState::Ready) && self.has_since_viewed(file);
        let Some(which) = self.which_file(file).filter(|_| ready) else { return };
        if !self.since_viewed.remove(&which) {
            self.since_viewed.insert(which);
        }
        self.settle_scroll();
        self.header_kept = Some((file, (self.scroll_y(), self.current_file())));
        self.quietly = false;
        self.read_shown_again(cx);
        cx.notify();
    }

    /// ⌥V: the same of the current file.
    pub fn toggle_current_since_viewed(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.current_file().filter(|_| self.views_known()) else { return };
        if self.has_since_viewed(file) {
            return self.toggle_since_viewed(file, cx);
        }
        let name = self.doc.as_ref().map_or("", |d| d.diff.files[file].path().rsplit('/').next().unwrap_or_default());
        let says = match self.view(file) {
            View::Yes => format!("Nothing new in {name}"),
            View::No => format!("{name} is not viewed"),
            View::Changed => format!("Can't tell what is new in {name}"),
        };
        self.say_done(says.into(), cx);
    }

    /// Reads what is shown again, though nothing changed: how much of its files is shown did.
    fn read_shown_again(&mut self, cx: &mut Context<Self>) {
        let (spec, from) = match self.shown {
            Selection::All => (self.loaded_spec.clone(), None),
            Selection::Wip => (Some(DiffSpec::working_tree("HEAD", false)), None),
            Selection::Since => self.since_spec().map_or((None, None), |(spec, from)| (Some(spec), Some(from))),
            Selection::Commit(_) => (None, None),
        };
        if let Some(spec) = spec.filter(|_| matches!(self.state, LoadState::Ready)) {
            // A read of the whole comparison on its way isn't waited for any more.
            self.refresh_all |= self.diff_reading && self.shown != Selection::All;
            self.read_again(spec, from, cx);
        }
    }

    /// All of a file's change is shown again once it is marked viewed, or not any more. One marked
    /// otherwise (in another tab) shows what is new since that.
    fn end_since_viewed(&mut self, views: &[View], cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        let shown: Vec<usize> = (0..doc.diff.files.len()).filter(|&f| doc.diff.files[f].since_viewed.is_some()).collect();
        // Not known yet how they are marked.
        if shown.is_empty() || views.is_empty() {
            return;
        }
        let marks: HashMap<usize, &Mark> = self.changed_marks(views, cx).into_iter().collect();
        let holds = |f: usize| marks.get(&f).is_some_and(|m| doc.diff.files[f].since_viewed.as_ref().is_some_and(|s| s.viewed == m.change));
        let over: Vec<usize> = shown.into_iter().filter(|&f| !holds(f)).collect();
        let ended: Vec<Which> = over.iter().filter(|f| !marks.contains_key(f)).filter_map(|&f| self.which_file(f)).collect();
        let others = over.len() > ended.len();
        let asked = self.since_viewed.len();
        self.since_viewed.retain(|w| !ended.contains(w));
        // Once: this is heard of again before it is read.
        if others || self.since_viewed.len() < asked {
            self.read_shown_again(cx);
        }
    }

    /// The diff was read with what [`Review::since_viewed`] asks for: what couldn't be is asked for no
    /// more.
    pub(crate) fn since_viewed_read(&mut self) {
        self.header_kept = None;
        let shown = self.shown_since_viewed();
        self.since_viewed.retain(|w| shown.contains(w));
    }

    /// It couldn't be read: what is shown is asked for.
    pub(crate) fn since_viewed_unread(&mut self) {
        self.header_kept = None;
        self.since_viewed = self.shown_since_viewed();
    }

    fn shown_since_viewed(&self) -> HashSet<Which> {
        let shown = self.doc.iter().flat_map(|d| &d.diff.files).filter(|f| f.since_viewed.is_some());
        shown.map(|f| owned(which(f.old_path.as_deref(), f.new_path.as_deref()))).collect()
    }

    /// The files marked viewed in what is shown, that it is known of what they were.
    pub(crate) fn marked(&self, cx: &App) -> Option<Marked> {
        let kept = crate::marks::of(self.common_dir()?, cx)?;
        let marks = kept.viewed.comparisons.get(&self.viewed_key()?)?.files.iter().filter(|m| m.sides.is_some());
        let asked = |m: &Mark| !self.since_viewed.is_empty() && self.since_viewed.contains(&owned(which(m.old.as_deref(), m.new.as_deref())));
        let files = marks.map(|m| (m.clone(), asked(m))).collect();
        Some(Marked { store: kept.store.clone()?, files, known: self.doc.iter().flat_map(|d| d.news.values().cloned()).collect() })
    }

    /// The revision the old side of what is shown is of.
    fn old_rev_shown(&self) -> Option<String> {
        match self.before().map_or(self.shown, |b| b.sel()) {
            sel @ (Selection::Since | Selection::Wip) => self.part(sel).map(|p| p.old.clone()),
            _ => self.old_side.clone(),
        }
    }

    /// Keeps what `files` are, just marked viewed: as the diff shows them, whatever they are by now.
    fn keep_viewed(&self, common: &Path, key: &str, files: &[usize], cx: &mut Context<Self>) {
        // A commit's never change.
        if matches!(self.before().map_or(self.shown, |b| b.sel()), Selection::Commit(_)) {
            return;
        }
        let (Some(doc), Some(store)) = (&self.doc, crate::marks::of(common, cx).and_then(|k| k.store.clone())) else { return };
        let files: Vec<(usize, String)> = files.iter().filter_map(|&f| Some((f, doc.changes.get(f)?.clone()))).collect();
        let (diff, repo, base) = (doc.diff.clone(), self.repo.clone(), self.old_rev_shown());
        let (common, key) = (common.to_owned(), key.to_owned());
        cx.spawn(async move |_, cx| {
            let marks = cx.background_executor().spawn(async move { dv_core::since_viewed::keep(&store, &repo, &|| base.clone(), &diff, &files) }).await;
            crate::pause("keep").await;
            cx.update(|cx| crate::marks::change_viewed(&common, cx, |v| v.keep_sides(&key, marks)));
        })
        .detach();
    }

    /// Keeps what the files are that were marked viewed as they are, if that wasn't kept then: the app
    /// was quit, say. Once for a diff.
    fn keep_what_wasnt(&mut self, views: &[View], cx: &mut Context<Self>) {
        if views.is_empty() || std::mem::replace(&mut self.kept_for, self.doc_serial) == self.doc_serial {
            return;
        }
        let (Some(common), Some(key), Some(doc)) = (self.common_dir().map(Path::to_owned), self.viewed_key(), self.doc.as_ref()) else { return };
        let marks = crate::marks::of(&common, cx).map(|k| k.viewed.marks(&key)).unwrap_or_default();
        let lacks = |f: &usize| {
            let file = &doc.diff.files[*f];
            let mark = marks.get(&which(file.old_path.as_deref(), file.new_path.as_deref()));
            !file.binary && file.new_path.is_some() && mark.is_some_and(|m| m.sides.is_none() && Some(&m.change) == doc.changes.get(*f))
        };
        let files: Vec<usize> = (0..views.len()).filter(|&f| views[f] == View::Yes).filter(lacks).collect();
        if !files.is_empty() {
            self.keep_viewed(&common, &key, &files, cx);
        }
    }

    /// Marks file `file` viewed, or not any more.
    pub fn toggle_viewed(&mut self, file: usize, cx: &mut Context<Self>) {
        self.set_viewed(&[file], self.view(file) != View::Yes, cx);
        // Folded now, not once the other tabs hear of it.
        self.follow_views_of(Some(file), cx);
    }

    /// Marks `files` viewed, or not, from their list: the code read stays where it is.
    pub fn mark_viewed(&mut self, files: &[usize], viewed: bool, cx: &mut Context<Self>) {
        self.set_viewed(files, viewed, cx);
        self.follow_views(cx);
    }

    fn set_viewed(&self, files: &[usize], viewed: bool, cx: &mut Context<Self>) {
        let (Some(common), Some(key), Some(doc)) = (self.common_dir().map(Path::to_owned), self.viewed_key(), self.doc.as_ref()) else { return };
        let marks: Vec<_> = files
            .iter()
            .filter_map(|&f| {
                let (file, change) = (doc.diff.files.get(f)?, doc.changes.get(f)?);
                Some((file.old_path.as_deref(), file.new_path.as_deref(), viewed.then_some(change.as_str())))
            })
            .collect();
        if !marks.is_empty() {
            crate::marks::change_viewed(&common, cx, |v| v.set(&key, &marks, dv_core::comments::now()));
            if viewed {
                self.keep_viewed(&common, &key, files, cx);
            }
        }
    }

    /// The files that the tree has in folder `dir`: not those the filter hides.
    pub(crate) fn files_in(&self, dir: &str) -> Vec<usize> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let inside = |f: usize| doc.diff.files[f].path().strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'));
        doc.order.iter().map(|&f| f as usize).filter(|&f| inside(f)).collect()
    }

    /// Whether all files of a row of the tree are viewed.
    pub(crate) fn row_viewed(&self, row: &TreeRow) -> bool {
        self.all_viewed(row.files())
    }

    /// Whether the files at these places in the tree are all viewed.
    fn all_viewed(&self, files: Range<usize>) -> bool {
        let files = self.doc.as_ref().and_then(|d| d.order.get(files));
        files.is_some_and(|files| !files.is_empty() && files.iter().all(|&f| self.view(f as usize) == View::Yes))
    }

    /// The folders closed in the tree. While paths are looked for, what is found is shown.
    pub(crate) fn closed_dirs(&self) -> HashSet<String> {
        if self.filter.looks_for_paths() {
            return self.found_closed.clone();
        }
        let opened = self.viewed_key().and_then(|key| self.opened_dirs.get(&key));
        let viewed = self.viewed_dirs.iter().filter(|&d| !opened.is_some_and(|o| o.contains(d)));
        self.collapsed_dirs.iter().chain(viewed).cloned().collect()
    }

    /// Closes the folders of the tree whose files are all viewed by now, and opens those with one
    /// that isn't any more.
    pub(crate) fn close_viewed_dirs(&mut self) {
        let (Some(tree), Some(doc)) = (&self.tree, &self.doc) else { return };
        let viewed = tree.dirs().into_iter().filter(|(_, files)| self.all_viewed(files.clone())).map(|d| d.0).collect();
        // Opened by hand, one is so until something in it isn't viewed.
        if let Some(key) = self.viewed_key().filter(|_| self.views_known())
            && let Some(mut opened) = self.opened_dirs.remove(&key)
            && !opened.is_empty()
        {
            for path in doc.order.iter().filter(|&&f| self.view(f as usize) != View::Yes).map(|&f| doc.diff.files[f as usize].path()) {
                for (end, _) in path.match_indices('/') {
                    opened.remove(&path[..end]);
                }
            }
            self.opened_dirs.insert(key, opened);
        }
        self.viewed_dirs = viewed;
        self.refresh_tree_in_place();
    }

    /// Unmarks every file of the comparison shown.
    pub fn clear_viewed(&mut self, cx: &mut Context<Self>) {
        let (Some(common), Some(key)) = (self.common_dir().map(Path::to_owned), self.viewed_key()) else { return };
        crate::marks::change_viewed(&common, cx, |v| {
            v.comparisons.remove(&key);
        });
        self.follow_views(cx);
    }

    /// V: marks the current file viewed. One that is already stays so: which file is the current one
    /// is easily missed.
    pub fn mark_current_viewed(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.current_file() else { return };
        if self.view(file) == View::Yes {
            let name = self.doc.as_ref().map_or("", |d| d.diff.files[file].path().rsplit('/').next().unwrap_or_default());
            return self.say_done(format!("{name} is already viewed").into(), cx);
        }
        self.toggle_viewed(file, cx);
        self.went_to(file);
    }

    /// ⇧V: goes to the next file not viewed, after the current one.
    pub fn next_unviewed(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else { return };
        let order = &doc.order;
        let from = self.current_file().and_then(|f| order.iter().position(|&o| o as usize == f)).map_or(0, |i| i + 1);
        let next = (0..order.len()).map(|i| order[(from + i) % order.len()] as usize).find(|&f| self.view(f) != View::Yes);
        match next {
            Some(file) => self.go_to_file(file, cx),
            None => {
                let hidden = doc.diff.files.len() - order.len();
                self.say_done(if hidden == 0 { "All files viewed".into() } else { format!("All files viewed · {hidden} hidden").into() }, cx)
            }
        }
    }

    /// How many of the files shown are viewed, once that is known.
    pub(crate) fn viewed_shown(&self) -> Option<usize> {
        let doc = self.doc.as_ref().filter(|_| self.views_known())?;
        Some(doc.order.iter().filter(|&&f| self.view(f as usize) == View::Yes).count())
    }
}

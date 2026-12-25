//! Commits panel: the comparison's commits, each one's diff on its own, and the uncommitted
//! changes. While one of them is shown, the panel lists its files as it does the whole
//! comparison's, under a header that tells which it is and goes back.

use crate::diff_pane::eid;
use crate::review::{Review, Stash, app_icon, kbd};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::{
    CONTROL_H, PANEL_GAP, PANEL_HEAD_H, PANEL_INSET, PANEL_TEXT, TipExt, UNDER_PANEL_HEAD, button, equal, icon_button, icon_button_if, list_line, note, segment, segments, tag,
    text_button,
};
use crate::vlist::Layout;
use dv_core::behind::{self, Behind};
use dv_core::comments::Store;
use dv_core::commits::{self, Commit};
use dv_core::since::{self, Since};
use dv_core::{DiffDocument, DiffSpec, Repo, Target, repo};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const H_COMMIT: f32 = 48.;
/// In the header of the commit shown: a row of its subject (there are two), and what is under it.
const H_SUBJECT: f32 = 18.;
const H_ABOUT: f32 = 17.;
/// A commit's dot in the graph: its size, and the space above it.
const DOT: f32 = 10.;
const DOT_TOP: f32 = 11.;
/// What the changes made after the user's comments are called.
const SINCE: &str = "Since your comments";
/// Context lines around each change in a single commit's diff.
const CONTEXT: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Files,
    Commits,
    Comments,
}

/// What the diff shows: the whole comparison, what changed in it since the user's comments, one
/// commit, or the uncommitted changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Selection {
    #[default]
    All,
    /// [`Commits::since`].
    Since,
    /// Index into [`Commits::list`] (oldest first).
    Commit(usize),
    Wip,
}

/// What a part of the comparison was read as: its uncommitted changes, or those since the user's
/// comments.
pub(crate) struct Part {
    of: Selection,
    pub old: String,
    /// The commit that `old` is, or was before it was moved onto another base ([`Since::from`]).
    pub from: String,
    /// `None`: the working tree.
    pub new: Option<String>,
    /// The last commit in it, or under the working tree.
    pub tip: String,
    /// [`crate::review::Read::checkout`].
    pub checkout: Option<repo::Head>,
}

/// What the changes since the comments shown are between: read again, they are others if this is.
type Round = (String, String, String);

pub struct Commits {
    /// The range's ends, resolved.
    pub base_sha: String,
    pub target_sha: String,
    /// `base..target` as named in the comparison (for the summary line).
    pub range_label: String,
    /// Oldest first.
    pub list: Arc<Vec<Commit>>,
    /// The files of each are read: they come after the list.
    pub files_read: bool,
    /// Commits on no remote; `None` without remotes.
    pub unpushed: Option<HashSet<String>>,
    /// What changed since the user's comments, if anything did.
    pub since: Option<Box<Since>>,
    /// The branch those are on.
    of: Option<String>,
    /// What the base can be behind, and what of it shows, if it is.
    upstream: Option<String>,
    behind: Option<Box<Behind>>,
    /// The entries, as they are listed: what the ⌥↑ / ⌥↓ keys step through.
    pub rows: Vec<Selection>,
    pub layout: Layout,
}

impl Commits {
    pub fn is_unpushed(&self, i: usize) -> bool {
        self.unpushed.as_ref().zip(self.list.get(i)).is_some_and(|(u, c)| u.contains(&c.sha))
    }

    /// The lines commit `i` adds and removes, once they are counted.
    pub(crate) fn stats(&self, i: usize) -> Option<(u64, u64)> {
        let files = &self.list.get(i).filter(|_| self.files_read)?.files;
        Some(files.iter().fold((0, 0), |(a, d), f| (a + f.additions as u64, d + f.deletions as u64)))
    }
}

/// What was read for [`Commits`]: the list and whether it has the files, those unpushed, what changed
/// since the comments, what the base is behind, and the range's ends.
type Listed = ((Arc<Vec<Commit>>, bool), Option<HashSet<String>>, Option<Box<Since>>, Option<Box<Behind>>, String, String);

pub enum CommitsState {
    Loading,
    Ready(Commits),
    Failed(SharedString),
}

use dv_core::commits::short;
use dv_core::when::short as age;

pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", dv_core::doc::fmt_thousands(n as u64), if n == 1 { one } else { many })
}

fn unpushed_badge() -> gpui::Div {
    tag("unpushed", OUTDATED_FG, OUTDATED_BG)
}

/// `list` with the files of its commits, and whether they could be read: only of those that aren't
/// among the `known` ones.
fn with_files(repo: &Repo, list: Arc<Vec<Commit>>, known: Option<&[Commit]>) -> (Arc<Vec<Commit>>, bool) {
    let known: HashMap<&str, &Commit> = known.unwrap_or_default().iter().map(|c| (c.sha.as_str(), c)).collect();
    let mut whole = (*list).clone();
    let mut missing = Vec::new();
    for c in &mut whole {
        match known.get(c.sha.as_str()) {
            Some(k) => c.files.clone_from(&k.files),
            None => missing.push(c),
        }
    }
    match commits::read_files(repo, missing) {
        Ok(()) => (Arc::new(whole), true),
        // Listed all the same, without counts.
        Err(_) => (list, false),
    }
}

impl Review {
    // ---- loading ---------------------------------------------------------------------

    /// Lists the comparison's commits on a background thread: between the commits `ends`, if
    /// its refs were read already; and finds what changed since the user's comments. The ones
    /// listed stay until then; the first ones are there before that is found and their files are read.
    pub fn load_commits(&mut self, spec: &DiffSpec, ends: Option<(String, String)>, cx: &mut Context<Self>) {
        self.commit_reads += 1;
        self.commits_reading = true;
        let (generation, read) = (self.generation, self.commit_reads);
        let repo = self.repo.clone();
        let base = spec.base.clone();
        let (target, target_label) = match &spec.target {
            Target::Rev(t) => (t.clone(), t.clone()),
            Target::WorkingTree => ("HEAD".to_owned(), "working tree".to_owned()),
        };
        let range_label = format!("{base}{}{target_label}", if spec.merge_base { "..." } else { ".." });
        let (of, rounds, upstream) = (self.branch_compared(), self.rounds_of(spec), self.base_upstream());
        let (asked, compared) = (upstream.clone(), spec.clone());
        let (store, state_dir) = (self.comments.store.clone(), crate::persist::dir());
        // Between the same two commits there are the same ones, and each has the same files.
        let known = match &self.commits {
            CommitsState::Ready(c) if c.files_read => Some((c.base_sha.clone(), c.target_sha.clone(), c.list.clone())),
            _ => None,
        };
        let (tell, listed) = futures::channel::oneshot::channel();
        let tell = matches!(self.commits, CommitsState::Loading).then_some(tell);
        let last = if tell.is_some() { "commits-found" } else { "commits" };
        cx.spawn(async move |this, cx| {
            let commits = |((list, files_read), unpushed, since, behind, base_sha, target_sha): Listed| {
                let (range_label, of, upstream) = (range_label.clone(), of.clone(), upstream.clone());
                Commits { base_sha, target_sha, range_label, list, files_read, unpushed, since, of, upstream, behind, rows: Vec::new(), layout: Layout::default() }
            };
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let resolve = |rev: &str| -> Result<String, String> {
                        match repo::resolve(&repo, rev) {
                            Ok(Some(sha)) => Ok(sha),
                            Ok(None) => Err(format!("unknown revision {rev}")),
                            Err(e) => Err(e.to_string()),
                        }
                    };
                    let (b, t) = match ends {
                        Some(ends) => ends,
                        None => (resolve(&base)?, resolve(&target)?),
                    };
                    let since = || {
                        let mut q = rounds?;
                        if let Target::Rev(rev) = &mut q.target {
                            *rev = t.clone();
                        }
                        let threads = match store {
                            Some(s) => s.threads(),
                            None => Store::open(&state_dir, &repo).and_then(|s| s.threads()),
                        };
                        // Without it there is only no such entry.
                        since::find(&repo, &threads.ok()?, &q).ok().flatten().map(Box::new)
                    };
                    let behind = || behind::find(&repo, &DiffSpec { base: b.clone(), ..compared }, &t, &asked?).ok().flatten().map(Box::new);
                    let (list, unpushed, since, behind) = std::thread::scope(|s| {
                        let (since, behind) = (s.spawn(since), s.spawn(behind));
                        let same = known.as_ref().filter(|(base, target, _)| (base, target) == (&b, &t));
                        let list = same.map_or_else(
                            || {
                                let mut list = commits::heads(&repo, &b, &t).map_err(|e| e.to_string())?;
                                list.reverse();
                                Ok((Arc::new(list), false))
                            },
                            |k| Ok::<_, String>((k.2.clone(), true)),
                        );
                        let unpushed = commits::unpushed(&repo, &b, &t).ok().flatten();
                        if let (Some(tell), Ok(list)) = (tell, &list) {
                            tell.send((list.clone(), unpushed.clone(), None, None, b.clone(), t.clone())).ok();
                        }
                        let list = list.map(|(list, whole)| if whole { (list, true) } else { with_files(&repo, list, known.as_ref().map(|k| &**k.2)) });
                        let join = "git thread panicked";
                        (list, unpushed, since.join().expect(join), behind.join().expect(join))
                    });
                    Ok::<Listed, String>((list?, unpushed, since, behind, b, t))
                });
            if let Ok(first) = listed.await {
                crate::pause("commits").await;
                this.update(cx, |this, cx| {
                    if this.commit_reads == read && this.generation == generation {
                        this.commits_read(CommitsState::Ready(commits(first)), cx);
                        cx.notify();
                    }
                })
                .ok();
            }
            let loaded = loaded.await;
            crate::pause(last).await;
            this.update(cx, |this, cx| {
                if this.commit_reads != read {
                    return;
                }
                this.commits_reading = false;
                if this.generation != generation {
                    return;
                }
                let now = loaded.map_or_else(|e| CommitsState::Failed(e.into()), |l| CommitsState::Ready(commits(l)));
                this.commits_read(now, cx);
                this.branch_known(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes the list as it is now. Commits are known by their place in it: what is shown and
    /// on its way is found again in another list, and what was found in the old one goes.
    fn commits_read(&mut self, mut new: CommitsState, cx: &mut Context<Self>) {
        let round = self.round();
        if let (CommitsState::Ready(a), CommitsState::Ready(b)) = (&mut self.commits, &mut new)
            && (&a.unpushed, &a.base_sha, &a.target_sha) == (&b.unpushed, &b.base_sha, &b.target_sha)
        {
            if b.files_read {
                (a.list, a.files_read) = (b.list.clone(), true);
            }
            (a.since, a.of) = (b.since.take(), b.of.take());
            (a.upstream, a.behind) = (b.upstream.take(), b.behind.take());
            if matches!(self.shown, Selection::Commit(_)) {
                // Its branch can still be another one now.
                self.branch_shown = self.branch_compared();
            }
            self.commit_rows_changed();
            self.look_into_commit(cx);
            return self.follow_round(round, cx);
        }
        let sha = |s: Selection| match (s, &self.commits) {
            (Selection::Commit(i), CommitsState::Ready(c)) => c.list.get(i).map(|c| c.sha.clone()),
            _ => None,
        };
        let (shown, picked) = (sha(self.shown), sha(self.selection));
        let on_its_way = self.selection != self.shown;
        // A hit in the commit on its way goes with it.
        let generation = self.select_generation;
        let hit = self.pending_match.take().filter(|&(t, _)| t == generation && on_its_way).map(|(_, m)| m);
        self.commits = new;
        self.all_hits = None;
        let found = |sha: &Option<String>| match &self.commits {
            CommitsState::Ready(c) => c.list.iter().position(|c| Some(&c.sha) == sha.as_ref()).map(Selection::Commit),
            _ => None,
        };
        let (shown, picked) = (shown.map(|s| found(&Some(s))), picked.map(|s| found(&Some(s))));
        match shown {
            Some(Some(at)) => {
                self.shown = at;
                self.branch_shown = self.branch_compared();
                if !on_its_way {
                    self.selection = at;
                }
            }
            // The commit shown isn't one of them any more.
            Some(None) => {
                let next = self.selection;
                self.back_to_all(cx);
                // Uncommitted changes picked meanwhile are still that.
                if on_its_way && picked.is_none() {
                    self.select(next, cx);
                }
            }
            None => {}
        }
        if on_its_way && let Some(at) = picked {
            // Read again under its new place, or given up.
            self.select_generation += 1;
            self.selection = self.shown;
            self.select(at.unwrap_or(self.shown), cx);
            if let (Some(m), Some(at)) = (hit, at)
                && self.selection == at
            {
                self.pending_match = Some((self.select_generation, m));
            }
        }
        self.look_into_commit(cx);
        self.commit_rows_changed();
        self.comments.stale |= self.comments_go_with_commits();
        self.rerun_commit_search(cx);
        self.follow_round(round, cx);
    }

    fn round(&self) -> Option<Round> {
        let CommitsState::Ready(c) = &self.commits else { return None };
        c.since.as_ref().map(|s| (s.from.clone(), s.old.clone(), c.target_sha.clone()))
    }

    /// The commits were read, with what changed since the comments, which was `was`: those
    /// changes shown (or on their way) are read again if they are others now, where the reader is.
    fn follow_round(&mut self, was: Option<Round>, cx: &mut Context<Self>) {
        let same = self.round() == was;
        if self.selection == Selection::Since && self.shown != Selection::Since {
            // The files can be others under the same commit.
            if !same || self.since_spec().is_some_and(|(spec, _)| spec.target == Target::WorkingTree) {
                self.select_generation += 1;
                self.selection = self.shown;
                self.select(Selection::Since, cx);
            }
            return;
        }
        if self.shown != Selection::Since {
            return;
        }
        match self.since_spec() {
            Some((spec, from)) if !same || spec.target == Target::WorkingTree => self.read_again(spec, Some(from), cx),
            // Its branch can be called otherwise by now.
            Some(_) => {
                let now = self.branch_compared();
                if now != self.branch_shown {
                    self.branch_shown = now;
                    self.load_comments(cx);
                }
            }
            // What was picked meanwhile is still that.
            None if self.selection != self.shown => {}
            None => self.back_to_all(cx),
        }
    }

    /// The diff of what changed since the user's comments, and the commit they were written on.
    pub(crate) fn since_spec(&self) -> Option<(DiffSpec, String)> {
        let CommitsState::Ready(c) = &self.commits else { return None };
        let since = c.since.as_ref()?;
        let target = match &self.loaded_spec.as_ref()?.target {
            Target::Rev(_) => Target::Rev(c.target_sha.clone()),
            Target::WorkingTree => Target::WorkingTree,
        };
        Some((since.spec(&target, CONTEXT), since.from.clone()))
    }

    /// Commits listed before it was known which branch is compared, and what its base can be behind,
    /// are listed again, for what changed since its comments and what shows of the latter.
    pub(crate) fn branch_known(&mut self, cx: &mut Context<Self>) {
        if let (CommitsState::Ready(_), Some(spec)) = (&self.commits, self.loaded_spec.clone())
            && !(self.branch_listed() && matches!(&self.commits, CommitsState::Ready(c) if c.upstream == self.base_upstream()))
        {
            // They are between the same two commits still.
            let ends = if let CommitsState::Ready(c) = &self.commits { Some((c.base_sha.clone(), c.target_sha.clone())) } else { None };
            self.load_commits(&spec, ends, cx);
        }
    }

    /// What the base compared with is a local copy of ([`dv_core::compare::Subject::upstream_of`]).
    pub(crate) fn base_upstream(&self) -> Option<String> {
        self.subject.as_ref()?.upstream_of(self.info.as_ref()?, &self.loaded_spec.as_ref()?.base)
    }

    /// What the comparison shows of that, if the base is behind it.
    pub(crate) fn base_behind(&self) -> Option<&Behind> {
        if let CommitsState::Ready(c) = &self.commits { c.behind.as_deref() } else { None }
    }

    /// Whether the commits were listed as those of the branch compared.
    pub(crate) fn branch_listed(&self) -> bool {
        matches!(&self.commits, CommitsState::Ready(c) if c.of == self.branch_compared())
    }

    /// What `sel`, a part of the comparison, was read as, if it was the last one.
    pub(crate) fn part(&self, sel: Selection) -> Option<&Part> {
        self.part.as_ref().filter(|p| p.of == sel)
    }

    /// Takes what `sel` was read as; whether it is between others than before.
    pub(crate) fn part_read(&mut self, sel: Selection, read: &crate::review::Read, from: Option<String>) -> bool {
        let old = read.old_side.clone();
        let part = Part { of: sel, from: from.unwrap_or_else(|| old.clone()), old, new: read.new_side.clone(), tip: read.ends.1.clone(), checkout: read.checkout.clone() };
        let same = self.part(sel).is_some_and(|p| (&p.from, &p.old, &p.new) == (&part.from, &part.old, &part.new));
        self.part = Some(part);
        !same
    }

    /// Whether `sel` is listed. (A commit is, being one of the list.)
    pub(crate) fn is_listed(&self, sel: Selection) -> bool {
        match sel {
            Selection::All | Selection::Commit(_) => true,
            Selection::Since => self.since_spec().is_some(),
            Selection::Wip => self.loaded_spec.as_ref().is_some_and(|s| s.target == Target::WorkingTree) && self.dirty > 0,
        }
    }

    /// Rebuilds the commits list's rows.
    pub fn commit_rows_changed(&mut self) {
        let parts = [Selection::All, Selection::Since, Selection::Wip].map(|s| self.is_listed(s).then_some(s));
        let CommitsState::Ready(c) = &mut self.commits else { return };
        let mut rows = Vec::new();
        // Newest first: what all changes show is closest to them. The uncommitted changes are all
        // there is without them.
        if !c.list.is_empty() || c.since.is_some() {
            rows.extend(parts.into_iter().flatten().filter(|&p| p != Selection::Wip || !c.list.is_empty()));
            rows.extend((0..c.list.len()).rev().map(Selection::Commit));
        }
        c.layout = Layout::new(rows.iter().map(|_| ux(H_COMMIT)));
        c.rows = rows;
    }

    /// Lines added and removed by the whole comparison: its diff's (a line one commit adds
    /// and the next removes is no change), once loaded.
    pub fn all_changes_counts(&self) -> Option<(u64, u64)> {
        let doc = if self.shown == Selection::All { self.doc.as_ref() } else { self.stash.as_ref().map(|s| &s.doc) }?;
        Some((doc.diff.additions(), doc.diff.deletions()))
    }

    // ---- selection -------------------------------------------------------------------

    /// Whether one commit is shown, or the uncommitted changes: not the whole comparison.
    pub fn in_commit(&self) -> bool {
        self.shown != Selection::All
    }

    /// Whether the side panel is about the commit shown: not the hits in all of them.
    pub fn on_commit(&self) -> bool {
        self.in_commit() && !self.searching_all_commits()
    }

    /// Back to the list of commits, for the tab it is in pressed again.
    fn leave_commit(&mut self, cx: &mut Context<Self>) {
        if self.on_commit() {
            self.select(Selection::All, cx);
        }
    }

    /// Whether the side panel lists what the diff shows, or the commits; not what was searched
    /// for, or the comments.
    fn lists_shown(&self) -> bool {
        self.panel != Panel::Comments && !self.showing_results()
    }

    /// Shows what was clicked; Back returns to what was shown.
    fn pick_commits(&mut self, sel: Selection, cx: &mut Context<Self>) {
        cx.emit(crate::review::ReviewEvent::Jump(self.look()));
        self.select(sel, cx);
    }

    pub fn select(&mut self, sel: Selection, cx: &mut Context<Self>) {
        // Asked for after what was to be looked at again (gone back to, or in a tab opened
        // again): that goes.
        if self.pending_look.as_ref().is_some_and(|l| l.shown != sel) {
            self.give_up_look();
        }
        if sel == self.selection {
            return;
        }
        // Uncommitted changes the comparison doesn't have (of another checkout, say) aren't its.
        if !self.is_listed(sel) {
            return;
        }
        self.selection = sel;
        self.reveal_commit_row(sel);
        // The scope follows the selection while it is "Selected commit".
        if self.searching_all_commits() != self.all_hits.is_some() {
            self.rerun_commit_search(cx);
        }
        self.select_generation += 1;
        // Shown still: what was on its way is given up. (All of the changes may have to be read again.)
        if sel == self.shown && sel != Selection::All {
            return cx.notify();
        }
        let token = self.select_generation;
        enum Loaded {
            Commit(Box<DiffDocument>, crate::previews::Previewed),
            Part(Box<crate::review::Read>, crate::previews::Previewed),
        }
        type Load = Box<dyn FnOnce() -> Result<Loaded, String> + Send>;
        let mut from = None;
        let previews = self.preview_reader(cx);
        let part = |spec: DiffSpec| -> Load {
            let (repo, previews) = (self.repo.clone(), previews.clone());
            Box::new(move || {
                let read = crate::review::read_diff(&repo, &spec, None, None).map_err(|e| e.to_string())?;
                let previewed = previews.map(|p| p.read(&repo, &read.doc.diff, &read.sides())).unwrap_or_default();
                Ok(Loaded::Part(read.into(), previewed))
            })
        };
        let load: Load = match sel {
            Selection::All => {
                if let Some(stash) = self.stash.take() {
                    let left = std::mem::replace(&mut self.shown, Selection::All);
                    self.previews.coming = stash.previews;
                    self.set_doc(stash.doc, cx);
                    // Folded as they were left, but for those marked or unmarked since.
                    (self.views, self.since_viewed) = (stash.views, stash.since_viewed);
                    self.put_tree_back(stash.tree);
                    self.follow_views(cx);
                    if let Some(f) = stash.view_file.filter(|&f| self.doc.as_ref().is_some_and(|d| d.is_shown(f))) {
                        self.view_file = f;
                    }
                    if let Some(cards) = stash.cards {
                        self.comments.put_back(cards);
                    }
                    self.rows_changed();
                    self.put_texts_back(stash.texts);
                    if let Some(place) = stash.place {
                        self.go_back_to(&place, place.file);
                        self.still_at(stash.held);
                    }
                    self.commit_rows_changed();
                    if self.lists_shown() {
                        // The list is where it was, the commit that was shown in view.
                        let y = if stash.side.0 == self.panel { stash.side.1 } else { 0. };
                        self.side_scroll.set_offset(gpui::point(px(0.), px(y)));
                        self.reveal_commit_row(left);
                    }
                }
                // A refresh that came while something else was shown, or asked for (a commit
                // given up before it was): read again now that all of the changes are.
                if self.shown == Selection::All && std::mem::take(&mut self.refresh_all) {
                    self.refresh_diff(cx);
                }
                cx.notify();
                return;
            }
            Selection::Commit(i) => {
                let CommitsState::Ready(c) = &self.commits else { return };
                let Some(sha) = c.list.get(i).map(|c| c.sha.clone()) else { return };
                let repo = self.repo.clone();
                Box::new(move || {
                    let loaded = crate::review::load_with_head(&repo, Some(&sha), || DiffDocument::load_commit(&repo, &sha, CONTEXT));
                    let (doc, _) = loaded.map_err(|e| e.to_string())?;
                    let sides = crate::previews::Sides { old: Some(format!("{sha}^")), new: Some(sha), whole: false };
                    let previewed = previews.map(|p| p.read(&repo, &doc.diff, &sides)).unwrap_or_default();
                    Ok(Loaded::Commit(doc.into(), previewed))
                })
            }
            Selection::Since => {
                let Some((spec, on)) = self.since_spec() else { return };
                from = Some(on);
                part(spec)
            }
            Selection::Wip => part(DiffSpec::working_tree("HEAD", false)),
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                // Its first screen is highlighted as it is read.
                .spawn(async move { load() })
                .await;
            crate::pause("select").await;
            this.update(cx, |this, cx| {
                if this.select_generation != token {
                    return;
                }
                match loaded {
                    Ok(loaded) => {
                        if this.shown == Selection::All {
                            this.refresh_all |= this.again_once_read;
                            let (place, held, cards, view_file) = (this.place(), this.held_file(), this.comments.cards(), Some(this.view_file));
                            let texts = std::mem::take(&mut this.file_texts);
                            let side = (this.panel, if this.lists_shown() { f32::from(this.side_scroll.offset().y) } else { 0. });
                            let tree = this.tree_place();
                            this.keep_for_palette();
                            let (views, since_viewed) = (std::mem::take(&mut this.views), std::mem::take(&mut this.since_viewed));
                            let previews = this.previews.put_aside();
                            this.stash = this.doc.take().map(|doc| Stash { doc, place, held, cards, view_file, texts, side, tree, views, since_viewed, previews });
                        }
                        this.shown = sel;
                        this.since_viewed.clear();
                        let doc = match loaded {
                            Loaded::Commit(doc, previewed) => {
                                this.previews.coming = previewed;
                                *doc
                            }
                            Loaded::Part(read, previewed) => {
                                this.previews.coming = previewed;
                                this.part_read(sel, &read, from);
                                this.catch_up_checkout(read.checkout, cx);
                                read.doc
                            }
                        };
                        this.set_doc(doc, cx);
                        this.follow_views(cx);
                        this.commit_rows_changed();
                        if let Some((_, m)) = this.pending_match.take().filter(|&(t, _)| t == token) {
                            this.go_to_match(m, cx);
                        }
                    }
                    Err(e) => {
                        this.selection = this.shown;
                        this.say(e.into(), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Shows all changes where the reader is in what is shown, which is no part of them any more.
    pub(crate) fn back_to_all(&mut self, cx: &mut Context<Self>) {
        let left = self.place().and_then(|p| Some((self.doc.as_ref()?.diff.files.get(p.file)?.path().to_owned(), p)));
        // It isn't another place that is gone to: an answer being written stays where it is.
        self.comments.placed_in = self.comments.placed_in.map(|_| Selection::All);
        self.select(Selection::All, cx);
        if let Some((path, place)) = left {
            self.go_to_left(&path, &place);
            self.left_at = self.diff_reading.then(|| (path, place, self.scroll_y()));
        }
    }

    /// Goes to a place in another diff, if this one has its file.
    pub(crate) fn go_to_left(&mut self, path: &str, place: &crate::place::Place) -> bool {
        let file = self.doc.as_ref().and_then(|d| d.diff.files.iter().position(|f| f.path() == path));
        if let Some(file) = file {
            if self.one_file && self.doc.as_ref().is_some_and(|d| d.is_shown(file)) {
                self.view_file = file;
                self.rows_changed();
            }
            self.go_back_to(place, file);
        }
        file.is_some()
    }

    /// Scrolls the commits list so `sel`'s row is in view (while the list is shown).
    fn reveal_commit_row(&mut self, sel: Selection) {
        if self.panel != Panel::Commits || self.showing_results() || self.in_commit() {
            return;
        }
        let CommitsState::Ready(c) = &self.commits else { return };
        let Some(row) = c.rows.iter().position(|&r| r == sel) else { return };
        let top = c.layout.top(row);
        let y = f32::from(-self.side_scroll.offset().y);
        let h = f32::from(self.side_scroll.bounds().size.height).max(1.);
        if top < y || top + ux(H_COMMIT) > y + h {
            self.side_scroll.set_offset(gpui::point(px(0.), px(-(top - h / 3.).max(0.))));
        }
    }

    /// The entry under (`forward`) or over the one shown.
    pub fn step_commit(&mut self, forward: bool, cx: &mut Context<Self>) {
        let CommitsState::Ready(c) = &self.commits else { return };
        let Some(at) = c.rows.iter().position(|&s| s == self.selection) else { return };
        let next = if forward { c.rows.get(at + 1) } else { at.checked_sub(1).and_then(|k| c.rows.get(k)) };
        if let Some(&s) = next {
            self.select(s, cx);
        }
    }

    pub fn set_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if panel != self.panel {
            self.panel = panel;
            self.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
            self.rerun_commit_search(cx);
            cx.notify();
        }
    }

    /// ⌃1–⌃3: shows `panel`, also when the side panel is hidden. What is typed in keeps the keys,
    /// unless it goes. ⌃3 with the comments there already searches them, and ⌃2 in a commit goes
    /// back to the list.
    pub fn show_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        if panel == Panel::Commits && self.panel == panel && crate::ui::panels(cx).side_open {
            self.leave_commit(cx);
        }
        if panel == Panel::Comments && self.panel == panel && crate::ui::panels(cx).side_open {
            return self.focus_comment_search(window, cx);
        }
        self.close_filter(window, cx);
        self.set_panel(panel, cx);
        let gone = if panel == Panel::Comments { &self.search_input } else { &self.comments_input };
        let writes = panel != Panel::Comments && self.written_listed(window, cx).is_some();
        if writes || gpui::Focusable::focus_handle(gone.read(cx), cx).is_focused(window) {
            self.keys_to_diff(window, cx);
        }
        crate::ui::set_panels(cx, |p| p.side_open = true);
        cx.notify();
    }

    /// The same beside a file: its version's files, or the diff it was gone to from.
    pub fn show_panel_of_file(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        if panel == Panel::Files {
            // Not left with a field of the list that goes.
            if self.list_beside(cx).is_some() && self.types_in_panel(window, cx) {
                self.keys_to_diff(window, cx);
            }
            self.has_panel = false;
            self.clear_search(window, cx);
            crate::ui::set_panels(cx, |p| p.side_open = true);
            return cx.notify();
        }
        let Some(diff) = self.diff_of(cx) else { return };
        diff.update(cx, |r, cx| {
            cx.emit(crate::review::ReviewEvent::Jump(r.look()));
            if r.panel != panel {
                r.show_panel(panel, window, cx);
            }
            crate::ui::set_panels(cx, |p| p.side_open = true);
        });
    }

    // ---- rendering -------------------------------------------------------------------

    /// Files | Commits | Comments tabs at the top of the side panel.
    pub fn render_panel_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = match &self.commits {
            CommitsState::Ready(c) => crate::file_filter::in_thousands(c.list.len() as u64),
            _ => String::new(),
        };
        let open = self.comments.open_count();
        // All as wide, whatever the counts are; a narrow panel has room for the words only.
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let commits_count = (!count.is_empty() && !narrow).then(|| div().text_size(tx(SMALL)).text_color(c(FG_DIM)).child(count).into_any_element());
        // The count of open comments, if any is, in a box as wide as the counter it becomes while some
        // have answers not seen yet: the words don't move. A narrow panel shows the counter only.
        let new = self.unseen.len();
        let room = crate::file_filter::in_thousands_room(open.max(new) as u64);
        let comments_count = if new > 0 {
            let counter = crate::ui::count_box("panel-comments".into(), false, crate::file_filter::in_thousands(new as u64), true, room).id("panel-comments-new");
            Some(counter.tip_keys(crate::unseen::says_new(self.new_answers_here()), Some("U")).into_any_element())
        } else {
            let says = crate::file_filter::in_thousands(open as u64);
            (open > 0 && !narrow).then(|| crate::ui::count_box("panel-comments".into(), false, says, false, room).text_color(c(FG_DIM)).into_any_element())
        };
        let tab = |id: &'static str, label: &'static str, keys: &'static str, count: Option<AnyElement>, on: bool| {
            // Too narrow for both, the words give way, not the count.
            let words = div().min_w_0().overflow_hidden().text_ellipsis().debug_selector(move || format!("{id}-label")).child(label);
            let says = div().min_w_0().flex().items_center().gap(px(4.)).child(words).children(count);
            equal(segment(id, says, on, true))
                .debug_selector(move || id.to_owned())
                .when(narrow, |d| d.text_size(tx(SMALL)))
                // The list's own tab goes back to it.
                .cursor_pointer()
                .tip_keys(label, Some(keys))
        };
        div().h(px(PANEL_HEAD_H)).px(px(PANEL_INSET)).flex().flex_col().justify_center().child(
            segments()
                .debug_selector(|| "panel-tabs".into())
                .child(
                    tab("panel-files", "Files", "⌃1", None, self.panel == Panel::Files)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_panel(Panel::Files, cx))),
                )
                .child(
                    tab("panel-commits", "Commits", "⌃2", commits_count, self.panel == Panel::Commits)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| match this.panel {
                            // As a list's tab does: from what was opened in it back to the list.
                            Panel::Commits => this.leave_commit(cx),
                            _ => this.set_panel(Panel::Commits, cx),
                        })),
                )
                .child(
                    tab("panel-comments", "Comments", "⌃3", comments_count, self.panel == Panel::Comments)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_panel(Panel::Comments, cx))),
                ),
        )
    }

    /// Summary line, the list, and the key hint.
    pub fn render_commits(&self, cx: &mut Context<Self>) -> AnyElement {
        let message = |text: SharedString| note(text);
        let cs = match &self.commits {
            CommitsState::Loading => return message("Loading…".into()).into_any_element(),
            CommitsState::Failed(e) => return crate::ui::error_panel("Can't list commits", e.trim().to_owned(), Vec::new()).into_any_element(),
            CommitsState::Ready(cs) => cs,
        };
        let summary = list_line()
            .debug_selector(|| "commits-summary".into())
            .child(
                div()
                    .flex_none()
                    .text_color(c(FG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if cs.list.is_empty() { "No commits".to_owned() } else { plural(cs.list.len(), "commit", "commits") }),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .font_family(MONO_FONT)
                    .text_size(tx(SMALL))
                    .text_color(c(FG_DIM))
                    .child(cs.range_label.clone()),
            );
        let rows = |ix: usize| {
            let el = self.render_commit_row(cs, cs.rows[ix], ix, cx);
            let target = match cs.rows[ix] {
                Selection::Commit(i) => Some(crate::review::MenuTarget::Commit(i)),
                _ => None,
            };
            match target {
                Some(t) => crate::menus::menu_row(el, t, cx),
                None => el,
            }
        };
        let footer = div()
            .flex()
            .gap(px(12.))
            .px(px(16.))
            .py(px(9.))
            .border_t_1()
            .border_color(ca(HAIRLINE))
            .text_size(tx(SECONDARY))
            .text_color(c(FG_DIM))
            .child(div().flex().items_center().gap(px(5.)).child(kbd("⌥↑ ⌥↓")).child("Step"));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(summary)
            .child(self.with_list_menu(self.side_list(&cs.layout, rows, cx), cx))
            .when(!cs.rows.is_empty(), |d| d.child(footer))
            .into_any_element()
    }

    fn render_commit_row(&self, cs: &Commits, row: Selection, ix: usize, cx: &Context<Self>) -> AnyElement {
        // The commit graph's rail: a vertical line through a dot.
        let rail = |line: bool, dot: Option<(Tone, f32)>| {
            div()
                .relative()
                .w(px(16.))
                .flex_none()
                .h_full()
                .flex()
                .justify_center()
                // Broken at the dot, which is hollow.
                .when(line, |d| {
                    let part = || div().absolute().left(px(7.)).w(px(2.)).bg(ca(RAIL));
                    if dot.is_some() {
                        d.child(part().top_0().h(px(DOT_TOP))).child(part().top(px(DOT_TOP + DOT)).bottom_0())
                    } else {
                        d.child(part().top_0().bottom_0())
                    }
                })
                .when_some(dot, |d, (color, radius)| {
                    d.child(
                        div()
                            .relative()
                            .mt(px(DOT_TOP))
                            .size(px(DOT))
                            .rounded(px(radius))
                            .border_2()
                            .border_color(c(color)),
                    )
                })
        };
        let entry = |id: usize,
                     sel: Selection,
                     dot: (Tone, f32),
                     line: bool,
                     subject: String,
                     bold: bool,
                     badge: bool,
                     hash: String,
                     meta: String,
                     add_del: Option<(u64, u64)>| {
            let on = self.selection == sel;
            div()
                .id(eid("commit-row", id))
                .debug_selector(move || format!("commit-row-{id}"))
                .size_full()
                .flex()
                .gap(px(10.))
                .pl(px(8.))
                .pr(px(10.))
                .glass_row(on)
                .when(!on, |d| d.hover(|s| s.bg(ca(HOVER))))
                .cursor_pointer()
                .child(rail(line, Some(dot)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(tx(TEXT))
                                        .font_weight(if bold { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                        .text_color(c(FG))
                                        .child(subject),
                                )
                                .when(badge, |d| {
                                    d.child(unpushed_badge())
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(7.))
                                .text_size(tx(SMALL))
                                .text_color(c(FG_DIM))
                                .whitespace_nowrap()
                                .when(!hash.is_empty(), |d| d.child(div().font_family(MONO_FONT).child(hash)))
                                .child(meta)
                                .when_some(add_del, |d, (a, del)| d.child(crate::diff_pane::counts(a, del))),
                        ),
                )
                // Its files, as GitHub has on each commit: there on the one shown, on the others when
                // pointed at. Each row keeps room for it, so that nothing moves.
                .group("commit-row")
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .when(!on, |d| d.opacity(0.).group_hover("commit-row", |s| s.opacity(1.)))
                        .child(browse_button(eid("browse-row", id), on).debug_selector(move || format!("browse-row-{id}")).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                if let Some(version) = this.version_of(sel, false) {
                                    this.browse(version, cx);
                                }
                            },
                        ))),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_commits(sel, cx)))
                .into_any_element()
        };
        match row {
            Selection::All => {
                let sum = || (0..cs.list.len()).map(|i| cs.stats(i)).try_fold((0, 0), |(a, d), s| s.map(|(x, y)| (a + x, d + y)));
                entry(
                    ix,
                    Selection::All,
                    (FG_MUTED, 2.),
                    false,
                    "All changes".into(),
                    true,
                    false,
                    String::new(),
                    plural(cs.list.len(), "commit", "commits"),
                    self.all_changes_counts().or_else(sum),
                )
            }
            Selection::Since => {
                let since = cs.since.as_ref();
                entry(
                    ix,
                    Selection::Since,
                    (FG_MUTED, 2.),
                    false,
                    SINCE.into(),
                    false,
                    false,
                    since.map(|s| short(&s.from).to_owned()).unwrap_or_default(),
                    since.map(|s| age(s.time)).unwrap_or_default(),
                    since.map(|s| (s.additions, s.deletions)),
                )
            }
            Selection::Commit(i) => {
                let cm = &cs.list[i];
                let unpushed = cs.is_unpushed(i);
                entry(
                    ix,
                    Selection::Commit(i),
                    (if unpushed { WIP } else { PUSHED }, 5.),
                    true,
                    cm.subject.clone(),
                    false,
                    unpushed,
                    short(&cm.sha).to_owned(),
                    age(cm.time),
                    cs.stats(i),
                )
            }
            Selection::Wip => entry(
                ix,
                Selection::Wip,
                (WIP, 2.),
                true,
                "Uncommitted".into(),
                false,
                false,
                String::new(),
                plural(self.dirty, "file", "files"),
                None,
            ),
        }
    }

    /// A commit's full hash and subject (for copying).
    pub fn commit_text(&self, i: usize) -> Option<(String, String)> {
        let CommitsState::Ready(cs) = &self.commits else { return None };
        let cm = cs.list.get(i)?;
        Some((cm.sha.clone(), cm.subject.clone()))
    }

    /// Under the side panel's tabs while one commit (or the uncommitted changes) is shown: which
    /// it is, the way back, and to the ones beside it. As high for every commit, so that what is
    /// under it stays in place from one to the next.
    pub fn render_commit_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.on_commit() {
            return None;
        }
        // The uncommitted changes have a way back also when no commits are listed.
        let cs = if let CommitsState::Ready(cs) = &self.commits { Some(cs) } else { None };
        let sel = if self.selection == Selection::All { self.shown } else { self.selection };
        let (subject, hash, meta, unpushed, place) = match sel {
            Selection::All => return None,
            Selection::Commit(i) => {
                let cs = cs?;
                let cm = cs.list.get(i)?;
                // Counted from the top, as listed.
                let place = format!("{} of {}", cs.list.len() - i, cs.list.len());
                (cm.subject.clone(), short(&cm.sha).to_owned(), format!("{} · {}", cm.author, age(cm.time)), cs.is_unpushed(i), place)
            }
            Selection::Since => {
                let since = cs?.since.as_ref()?;
                (SINCE.to_owned(), short(&since.from).to_owned(), age(since.time), false, String::new())
            }
            Selection::Wip => ("Uncommitted".to_owned(), String::new(), "working tree".to_owned(), false, String::new()),
        };
        let seq = cs.map(|c| c.rows.as_slice()).unwrap_or_default();
        let at = seq.iter().position(|&s| s == sel);
        // "All changes", before the first, is what the way back is for.
        let (before, after) = (at.is_some_and(|at| at > 1), at.is_some_and(|at| at + 1 < seq.len()));
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let step = |id: &'static str, icon: IconName, tip: &'static str, keys: &'static str, there: bool| {
            icon_button_if(id, Icon::new(icon), there).debug_selector(move || id.into()).tip_keys(tip, Some(keys))
        };
        let in_commits = self.panel == Panel::Commits;
        let back = button("commit-back")
            .debug_selector(|| "commit-back".into())
            .pl(px(8.))
            .child(Icon::new(IconName::ChevronLeft).size(px(14.)))
            .child(if in_commits { "Commits" } else { "All changes" })
            .tip_keys("Back", in_commits.then_some("⌃2"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_commits(Selection::All, cx)));
        let buttons = div()
            .h(px(CONTROL_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .whitespace_nowrap()
            .child(back)
            .child(div().flex_1())
            .when(!narrow, |d| d.child(div().mr(px(4.)).text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(place)))
            .child(step("commit-prev", IconName::ChevronUp, "Newer commit", "⌥↑", before).when(before, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(false, cx)))))
            .child(step("commit-next", IconName::ChevronDown, "Older commit", "⌥↓", after).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(true, cx))));
        let about = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(ux(H_ABOUT)))
            .mt(px(2.))
            .whitespace_nowrap()
            .text_size(tx(SECONDARY))
            .text_color(c(FG_DIM))
            .when(!hash.is_empty(), |d| d.child(div().flex_none().font_family(MONO_FONT).text_size(tx(SMALL)).child(hash)).child("·"))
            .child(div().min_w_0().overflow_hidden().text_ellipsis().child(meta))
            .child(div().flex_1())
            .when(unpushed, |d| d.child(unpushed_badge()))
            .child(browse_button("browse-commit", true).debug_selector(|| "browse-commit".into()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(version) = this.version_of(sel, false) {
                    this.browse(version, cx);
                }
            })));
        let h = UNDER_PANEL_HEAD + CONTROL_H + PANEL_GAP + 2. * ux(H_SUBJECT) + 2. + ux(H_ABOUT) + PANEL_GAP;
        let bar = div()
            .debug_selector(|| "commit-bar".into())
            .flex_none()
            .h(px(h))
            .px(px(PANEL_INSET))
            .pt(px(UNDER_PANEL_HEAD))
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .child(buttons)
            .child(
                div().mt(px(PANEL_GAP)).px(px(PANEL_TEXT - PANEL_INSET)).child(
                    div()
                        .debug_selector(|| "commit-subject".into())
                        .line_height(px(ux(H_SUBJECT)))
                        .text_size(tx(TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_ellipsis()
                        .line_clamp(2)
                        .child(subject),
                )
                .child(about),
            )
            .into_any_element();
        Some(match sel {
            Selection::Commit(i) => self.with_list_menu(div().flex_none().h(px(h)).child(crate::menus::menu_row(bar, crate::review::MenuTarget::Commit(i), cx)), cx).into_any_element(),
            _ => bar,
        })
    }

    /// Above the diff while one commit (or the uncommitted changes) is shown and the side panel,
    /// which tells it otherwise, is hidden.
    pub fn render_commit_header(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let CommitsState::Ready(cs) = &self.commits else { return None };
        let (subject, hash, meta, pos) = match self.selection {
            Selection::All => return None,
            Selection::Commit(i) => {
                let cm = cs.list.get(i)?;
                let mut meta = format!("{} · {}", cm.author, age(cm.time));
                if let Some((a, d)) = cs.stats(i) {
                    let (a, d) = (dv_core::doc::fmt_thousands(a), dv_core::doc::fmt_thousands(d));
                    meta.push_str(&format!(" · {} · +{a} −{d}", plural(cm.files.len(), "file", "files")));
                }
                if cs.is_unpushed(i) {
                    meta.push_str(" · unpushed");
                }
                // Counted from the top, as listed.
                (cm.subject.clone(), short(&cm.sha).to_owned(), meta, format!("Commit {} of {}", cs.list.len() - i, cs.list.len()))
            }
            Selection::Since => {
                let since = cs.since.as_ref()?;
                let (a, d) = (dv_core::doc::fmt_thousands(since.additions), dv_core::doc::fmt_thousands(since.deletions));
                (SINCE.to_owned(), short(&since.from).to_owned(), format!("{} · {} · +{a} −{d}", age(since.time), plural(since.files, "file", "files")), String::new())
            }
            Selection::Wip => ("Uncommitted".to_owned(), "working tree".to_owned(), plural(self.dirty, "file", "files"), String::new()),
        };
        let button = |id: &'static str, icon: IconName| {
            icon_button(id, Icon::new(icon)).debug_selector(move || id.into())
        };
        Some(
            glass::panel(div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(9.))
                .mx(px(glass::GAP))
                .mt(px(glass::GAP))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(button("header-commit-prev", IconName::ChevronUp).tip_keys("Newer commit", Some("⌥↑")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(false, cx))))
                        .child(button("header-commit-next", IconName::ChevronDown).tip_keys("Older commit", Some("⌥↓")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(true, cx)))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .child(div().overflow_hidden().text_ellipsis().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).child(subject))
                        .child(
                            div()
                                .mt(px(2.))
                                .flex()
                                .gap(px(4.))
                                .overflow_hidden()
                                .text_size(tx(SECONDARY))
                                .text_color(c(FG_DIM))
                                .child(div().flex_none().font_family(MONO_FONT).child(hash))
                                .child(div().min_w_0().overflow_hidden().text_ellipsis().child(format!("· {meta}"))),
                        ),
                )
                .when(!pos.is_empty(), |d| d.child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(pos)))
                .child(
                    text_button("commit-all", "All changes")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_commits(Selection::All, cx))),
                )).into_any_element(),
        )
    }
}

/// Opens the files of a version in a tab of their own; `shown`: of the one shown, which ⇧⌘E opens.
fn browse_button(id: impl Into<gpui::ElementId>, shown: bool) -> gpui::Stateful<gpui::Div> {
    icon_button(id, app_icon("folder-tree"))
        .tip_keys("Browse files", shown.then_some("⇧⌘E"))
        // Not the row's click as well.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

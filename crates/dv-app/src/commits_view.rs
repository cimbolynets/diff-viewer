//! Commits panel: the comparison's commits, each one's diff on its own, and the uncommitted
//! changes. While one of them is shown, the panel lists its files as it does the whole
//! comparison's, under a header that tells which it is and goes back.

use crate::diff_pane::eid;
use crate::review::{Review, Stash, kbd};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::TipExt;
use crate::vlist::Layout;
use dv_core::commits::{self, Commit};
use dv_core::{DiffDocument, DiffSpec, Target, repo};
use gpui::{
    AnyElement, ClickEvent, Context, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};
use std::collections::HashSet;

const H_COMMIT: f32 = 48.;
/// In the header of the commit shown: a row of its subject (there are two), and what is under it.
const H_SUBJECT: f32 = 18.;
const H_ABOUT: f32 = 17.;
/// A commit's dot in the graph: its size, and the space above it.
const DOT: f32 = 10.;
const DOT_TOP: f32 = 11.;
/// Context lines around each change in a single commit's diff.
const CONTEXT: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Files,
    Commits,
    Comments,
}

/// What the diff shows: the whole comparison, one commit, or the uncommitted changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    All,
    /// Index into [`Commits::list`] (oldest first).
    Commit(usize),
    Wip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitRow {
    All,
    Commit(usize),
    Wip,
}

pub struct Commits {
    /// The range's ends, resolved.
    pub base_sha: String,
    pub target_sha: String,
    /// `base..target` as named in the comparison (for the summary line).
    pub range_label: String,
    /// Oldest first.
    pub list: Vec<Commit>,
    /// Commits on no remote; `None` without remotes.
    pub unpushed: Option<HashSet<String>>,
    /// The comparison ends at the working tree and it has changes.
    pub wip: bool,
    pub rows: Vec<CommitRow>,
    pub layout: Layout,
}

impl Commits {
    pub fn is_unpushed(&self, i: usize) -> bool {
        self.unpushed.as_ref().zip(self.list.get(i)).is_some_and(|(u, c)| u.contains(&c.sha))
    }

    /// The entries the ⌥↑ / ⌥↓ keys step through, in order.
    fn sequence(&self) -> Vec<Selection> {
        let mut s = Vec::with_capacity(self.list.len() + 2);
        if !self.list.is_empty() {
            s.push(Selection::All);
            s.extend((0..self.list.len()).map(Selection::Commit));
            if self.wip {
                s.push(Selection::Wip);
            }
        }
        s
    }
}

pub enum CommitsState {
    Loading,
    Ready(Commits),
    Failed(SharedString),
}

pub fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

fn stats(c: &Commit) -> (u64, u64) {
    c.files.iter().fold((0, 0), |(a, d), f| (a + f.additions as u64, d + f.deletions as u64))
}

pub use dv_core::when::when;

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", dv_core::doc::fmt_thousands(n as u64), if n == 1 { one } else { many })
}

fn unpushed_badge() -> gpui::Div {
    div()
        .flex_none()
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(ca(UNPUSHED_BORDER))
        .text_size(tx(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(tx(15.))
        .text_color(c(FG_HIT_COUNT))
        .child("unpushed")
}

impl Review {
    // ---- loading ---------------------------------------------------------------------

    /// Lists the comparison's commits on a background thread: between the commits `ends`, if
    /// its refs were read already. The ones listed stay until then.
    pub fn load_commits(&mut self, spec: &DiffSpec, ends: Option<(String, String)>, cx: &mut Context<Self>) {
        self.commit_reads += 1;
        let (generation, read) = (self.generation, self.commit_reads);
        let repo = self.repo.clone();
        let base = spec.base.clone();
        let (target, target_label) = match &spec.target {
            Target::Rev(t) => (t.clone(), t.clone()),
            Target::WorkingTree => ("HEAD".to_owned(), "working tree".to_owned()),
        };
        let range_label = format!("{base}{}{target_label}", if spec.merge_base { "..." } else { ".." });
        cx.spawn(async move |this, cx| {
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
                    let mut list = commits::list(&repo, &b, &t).map_err(|e| e.to_string())?;
                    list.reverse();
                    let unpushed = commits::unpushed(&repo, &b, &t).ok().flatten();
                    Ok::<_, String>((list, unpushed, b, t))
                })
                .await;
            crate::pause("commits").await;
            this.update(cx, |this, cx| {
                if this.generation != generation || this.commit_reads != read {
                    return;
                }
                let commits = match loaded {
                    Ok((list, unpushed, base_sha, target_sha)) => CommitsState::Ready(Commits {
                        base_sha,
                        target_sha,
                        range_label,
                        list,
                        unpushed,
                        wip: false,
                        rows: Vec::new(),
                        layout: Layout::default(),
                    }),
                    Err(e) => CommitsState::Failed(e.into()),
                };
                this.commits_read(commits, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes the list as it is now. Commits are known by their place in it: what is shown and
    /// on its way is found again in another list, and what was found in the old one goes.
    fn commits_read(&mut self, new: CommitsState, cx: &mut Context<Self>) {
        if let (CommitsState::Ready(a), CommitsState::Ready(b)) = (&self.commits, &new)
            && (&a.list, &a.unpushed, &a.base_sha, &a.target_sha) == (&b.list, &b.unpushed, &b.base_sha, &b.target_sha)
        {
            if matches!(self.shown, Selection::Commit(_)) {
                // Its branch can still be another one now.
                self.branch_shown = self.branch_compared();
            }
            return self.commit_rows_changed();
        }
        let sha = |s: Selection| match (s, &self.commits) {
            (Selection::Commit(i), CommitsState::Ready(c)) => c.list.get(i).map(|c| c.sha.clone()),
            _ => None,
        };
        let (shown, picked) = (sha(self.shown), sha(self.selection));
        let on_its_way = self.selection != self.shown;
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
                self.select(Selection::All, cx);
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
        }
        self.commit_rows_changed();
        self.comments.stale = true;
        self.rerun_commit_search(cx);
    }

    /// Rebuilds the commits list's rows.
    pub fn commit_rows_changed(&mut self) {
        let wip = self.loaded_spec.as_ref().is_some_and(|s| s.target == Target::WorkingTree) && self.dirty > 0;
        let CommitsState::Ready(c) = &mut self.commits else { return };
        c.wip = wip;
        let mut rows = Vec::new();
        if !c.list.is_empty() {
            rows.push(CommitRow::All);
            rows.extend((0..c.list.len()).map(CommitRow::Commit));
            if c.wip {
                rows.push(CommitRow::Wip);
            }
        }
        c.layout = Layout::new(rows.iter().map(|_| ux(H_COMMIT)));
        c.rows = rows;
    }

    /// Lines added and removed by the whole comparison: its diff's (a line one commit adds
    /// and the next removes is no change), once loaded.
    pub fn all_changes_counts(&self) -> Option<(u64, u64)> {
        let doc = if self.shown == Selection::All { self.doc.as_ref() } else { self.stash.as_ref().map(|s| &s.doc) }?;
        Some(doc.diff.files.iter().fold((0, 0), |(a, d), f| (a + f.additions as u64, d + f.deletions as u64)))
    }

    // ---- selection -------------------------------------------------------------------

    /// Whether one commit is shown, or the uncommitted changes: not the whole comparison.
    pub fn in_commit(&self) -> bool {
        self.shown != Selection::All
    }

    /// Whether the side panel is about the commit shown: not the hits in all of them.
    fn on_commit(&self) -> bool {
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

    /// Shows the whole comparison, one commit, or the uncommitted changes.
    /// Shows what was clicked; Back returns to what was shown.
    fn pick_commits(&mut self, sel: Selection, cx: &mut Context<Self>) {
        cx.emit(crate::review::ReviewEvent::Jump(self.look()));
        self.select(sel, cx);
    }

    pub fn select(&mut self, sel: Selection, cx: &mut Context<Self>) {
        if sel == self.selection {
            return;
        }
        self.selection = sel;
        self.reveal_commit_row(sel);
        // The scope follows the selection while it is "Selected commit".
        if self.searching_all_commits() != self.all_hits.is_some() {
            self.rerun_commit_search(cx);
        }
        self.select_generation += 1;
        let token = self.select_generation;
        let repo = self.repo.clone();
        // With it, the commit it is to.
        type Loaded = Result<(DiffDocument, Option<String>), String>;
        let load: Box<dyn FnOnce() -> Loaded + Send> = match sel {
            Selection::All => {
                if let Some(stash) = self.stash.take() {
                    let left = std::mem::replace(&mut self.shown, Selection::All);
                    self.set_doc(stash.doc);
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
                    }
                    self.commit_rows_changed();
                    if self.lists_shown() {
                        // The list is where it was, the commit that was shown in view.
                        let y = if stash.side.0 == self.panel { stash.side.1 } else { 0. };
                        self.side_scroll.set_offset(gpui::point(px(0.), px(y)));
                        self.reveal_commit_row(left);
                    }
                    if std::mem::take(&mut self.refresh_all) {
                        self.refresh_diff(cx);
                    }
                }
                cx.notify();
                return;
            }
            Selection::Commit(i) => {
                let CommitsState::Ready(c) = &self.commits else { return };
                let Some(sha) = c.list.get(i).map(|c| c.sha.clone()) else { return };
                Box::new(move || DiffDocument::load_commit(&repo, &sha, CONTEXT).map(|(d, _)| (d, None)).map_err(|e| e.to_string()))
            }
            Selection::Wip => Box::new(move || {
                let read = crate::review::read_diff(&repo, &DiffSpec::working_tree("HEAD", false)).map_err(|e| e.to_string())?;
                Ok((read.doc, Some(read.old_side)))
            }),
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    load().map(|(mut doc, side)| {
                        doc.highlight_head(crate::review::FIRST_SCREEN_LINES);
                        (doc, side)
                    })
                })
                .await;
            crate::pause("select").await;
            this.update(cx, |this, cx| {
                if this.select_generation != token {
                    return;
                }
                match loaded {
                    Ok((doc, side)) => {
                        if this.shown == Selection::All {
                            let (place, cards, view_file) = (this.place(), this.comments.cards(), Some(this.view_file));
                            let texts = std::mem::take(&mut this.file_texts);
                            let side = (this.panel, if this.lists_shown() { f32::from(this.side_scroll.offset().y) } else { 0. });
                            this.stash = this.doc.take().map(|doc| Stash { doc, place, cards, view_file, texts, side });
                        }
                        if this.lists_shown() {
                            this.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
                        }
                        this.shown = sel;
                        if side.is_some() {
                            this.wip_side = side;
                        }
                        this.set_doc(doc);
                        this.commit_rows_changed();
                        if let Some(m) = this.pending_match.take() {
                            this.go_to_match(m, cx);
                        }
                    }
                    Err(e) => {
                        this.selection = this.shown;
                        this.notice = Some(e.into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Scrolls the commits list so `sel`'s row is in view (while the list is shown).
    fn reveal_commit_row(&mut self, sel: Selection) {
        if self.panel != Panel::Commits || self.showing_results() || self.in_commit() {
            return;
        }
        let CommitsState::Ready(c) = &self.commits else { return };
        let want = match sel {
            Selection::All => CommitRow::All,
            Selection::Commit(i) => CommitRow::Commit(i),
            Selection::Wip => CommitRow::Wip,
        };
        let Some(row) = c.rows.iter().position(|r| *r == want) else { return };
        let top = c.layout.top(row);
        let y = f32::from(-self.side_scroll.offset().y);
        let h = f32::from(self.side_scroll.bounds().size.height).max(1.);
        if top < y || top + ux(H_COMMIT) > y + h {
            self.side_scroll.set_offset(gpui::point(px(0.), px(-(top - h / 3.).max(0.))));
        }
    }

    /// The previous or next entry: all changes, the commits oldest first, uncommitted.
    pub fn step_commit(&mut self, forward: bool, cx: &mut Context<Self>) {
        let CommitsState::Ready(c) = &self.commits else { return };
        let seq = c.sequence();
        let Some(at) = seq.iter().position(|&s| s == self.selection) else { return };
        let next = if forward { seq.get(at + 1) } else { at.checked_sub(1).and_then(|k| seq.get(k)) };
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
        let comments = panel == Panel::Comments;
        if comments && self.search_input.focus_handle(cx).is_focused(window) || !comments && self.comment_search_focused(window, cx) {
            window.focus(&self.diff_focus, cx);
        }
        crate::ui::set_panels(cx, |p| p.side_open = true);
        cx.notify();
    }

    // ---- rendering -------------------------------------------------------------------

    /// Files | Commits | Comments tabs at the top of the side panel.
    pub fn render_panel_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = match &self.commits {
            CommitsState::Ready(c) => dv_core::doc::fmt_thousands(c.list.len() as u64),
            _ => String::new(),
        };
        let open = match self.comments.open_count() {
            0 => String::new(),
            n => dv_core::doc::fmt_thousands(n as u64),
        };
        // As wide as their words need, whatever the counts are; a narrow panel has room for the
        // words only.
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let tab = |id: &'static str, label: &'static str, keys: &'static str, share: f32, count: String, on: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .map(|mut d| {
                    d.style().flex_grow = Some(share);
                    d
                })
                .flex_shrink(1.)
                .flex_basis(px(0.))
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .glass_segment(on)
                .text_size(tx(if narrow { 11. } else { 12.5 }))
                .text_color(c(if on { FG_ON } else { FG_MUTED }))
                .cursor_pointer()
                .tip_keys(label, Some(keys))
                .child(label)
                .when(!count.is_empty() && !narrow, |d| d.child(div().text_size(tx(11.)).text_color(c(FG_FAINT)).child(count)))
        };
        div().px(px(10.)).pt(px(10.)).pb(px(2.)).child(
            div()
                .flex()
                .gap(px(2.))
                .p(px(2.))
                .glass_track()
                .child(
                    tab("panel-files", "Files", "⌃1", 0.8, String::new(), self.panel == Panel::Files)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_panel(Panel::Files, cx))),
                )
                .child(
                    tab("panel-commits", "Commits", "⌃2", 1.1, count, self.panel == Panel::Commits)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| match this.panel {
                            // As a list's tab does: from what was opened in it back to the list.
                            Panel::Commits => this.leave_commit(cx),
                            _ => this.set_panel(Panel::Commits, cx),
                        })),
                )
                .child(
                    tab("panel-comments", "Comments", "⌃3", 1.2, open, self.panel == Panel::Comments)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_panel(Panel::Comments, cx))),
                ),
        )
    }

    /// Summary line, the list, and the key hint.
    pub fn render_commits(&self, cx: &mut Context<Self>) -> AnyElement {
        let message = |text: SharedString| div().px(px(16.)).py(px(10.)).text_size(tx(12.5)).text_color(c(FG_FAINT)).child(text);
        let cs = match &self.commits {
            CommitsState::Loading => return message("Loading…".into()).into_any_element(),
            CommitsState::Failed(e) => return crate::ui::error_panel("Can't list commits", e.trim().to_owned(), Vec::new()).into_any_element(),
            CommitsState::Ready(cs) => cs,
        };
        let summary = div()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(8.))
            .pb(px(8.))
            .text_size(tx(12.))
            .text_color(c(FG_FAINT))
            .whitespace_nowrap()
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
                    .text_size(tx(11.))
                    .text_color(c(FG_DIM))
                    .child(cs.range_label.clone()),
            );
        let rows = |ix: usize| {
            let el = self.render_commit_row(cs, cs.rows[ix], ix, cx);
            let target = match cs.rows[ix] {
                CommitRow::Commit(i) => Some(crate::review::MenuTarget::Commit(i)),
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
            .text_size(tx(11.5))
            .text_color(c(FG_FAINT))
            .child(div().flex().items_center().gap(px(5.)).child(kbd("⌥↑ ⌥↓")).child("Step"));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(summary)
            .child(self.with_list_menu(self.side_list(&cs.layout, rows, cx), cx))
            .when(!cs.list.is_empty(), |d| d.child(footer))
            .into_any_element()
    }

    fn render_commit_row(&self, cs: &Commits, row: CommitRow, ix: usize, cx: &Context<Self>) -> AnyElement {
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
                .when(!on, |d| d.hover(|s| s.bg(ca(HOVER_FAINT))))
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
                                        .text_size(tx(12.5))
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
                                .text_size(tx(11.))
                                .text_color(c(FG_DIM))
                                .whitespace_nowrap()
                                .when(!hash.is_empty(), |d| d.child(div().font_family(MONO_FONT).child(hash)))
                                .child(meta)
                                .when_some(add_del, |d, (a, del)| d.child(crate::diff_pane::counts(a, del, 11.))),
                        ),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_commits(sel, cx)))
                .into_any_element()
        };
        match row {
            CommitRow::All => {
                let (a, d) = self.all_changes_counts().unwrap_or_else(|| cs.list.iter().map(stats).fold((0, 0), |(a, d), (x, y)| (a + x, d + y)));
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
                    Some((a, d)),
                )
            }
            CommitRow::Commit(i) => {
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
                    when(cm.time),
                    Some(stats(cm)),
                )
            }
            CommitRow::Wip => entry(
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
                let place = format!("{} of {}", i + 1, cs.list.len());
                (cm.subject.clone(), short(&cm.sha).to_owned(), format!("{} · {}", cm.author, when(cm.time)), cs.is_unpushed(i), place)
            }
            Selection::Wip => ("Uncommitted".to_owned(), String::new(), "working tree".to_owned(), false, String::new()),
        };
        let seq = cs.map(Commits::sequence).unwrap_or_default();
        let at = seq.iter().position(|&s| s == sel);
        // "All changes", before the first, is what the way back is for.
        let (before, after) = (at.is_some_and(|at| at > 1), at.is_some_and(|at| at + 1 < seq.len()));
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let step = |id: &'static str, icon: IconName, tip: &'static str, keys: &'static str, there: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .w(px(26.))
                .h(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .glass_button()
                .text_color(c(if there { FG } else { FG_DISABLED }))
                .child(Icon::new(icon).size(px(14.)))
                .tip_keys(tip, Some(keys))
                .when(there, |d| d.cursor_pointer().hover(|s| s.bg(ca(GLASS_BUTTON_HOVER))))
        };
        let in_commits = self.panel == Panel::Commits;
        let back = div()
            .id("commit-back")
            .debug_selector(|| "commit-back".into())
            .h(px(24.))
            .flex_none()
            .pl(px(6.))
            .pr(px(11.))
            .flex()
            .items_center()
            .gap(px(4.))
            .glass_button()
            .text_size(tx(12.))
            .text_color(c(FG))
            .cursor_pointer()
            .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
            .child(Icon::new(IconName::ChevronLeft).size(px(14.)))
            .child(if in_commits { "Commits" } else { "All changes" })
            .tip_keys("Back", in_commits.then_some("⌃2"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_commits(Selection::All, cx)));
        let buttons = div()
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .whitespace_nowrap()
            .child(back)
            .child(div().flex_1())
            .when(!narrow, |d| d.child(div().mr(px(4.)).text_size(tx(11.5)).text_color(c(FG_FAINT)).child(place)))
            .child(step("commit-prev", IconName::ChevronUp, "Previous commit", "⌥↑", before).when(before, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(false, cx)))))
            .child(step("commit-next", IconName::ChevronDown, "Next commit", "⌥↓", after).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(true, cx))));
        let about = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(ux(H_ABOUT)))
            .mt(px(2.))
            .whitespace_nowrap()
            .text_size(tx(11.5))
            .text_color(c(FG_DIM))
            .when(!hash.is_empty(), |d| d.child(div().flex_none().font_family(MONO_FONT).text_size(tx(11.)).child(hash)).child("·"))
            .child(div().min_w_0().overflow_hidden().text_ellipsis().child(meta))
            .child(div().flex_1())
            .when(unpushed, |d| d.child(unpushed_badge()));
        let h = 10. + 24. + 8. + 2. * ux(H_SUBJECT) + 2. + ux(H_ABOUT) + 8.;
        let bar = div()
            .debug_selector(|| "commit-bar".into())
            .flex_none()
            .h(px(h))
            .px(px(10.))
            .pt(px(10.))
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .child(buttons)
            .child(
                div().mt(px(8.)).px(px(6.)).child(
                    div()
                        .debug_selector(|| "commit-subject".into())
                        .line_height(px(ux(H_SUBJECT)))
                        .text_size(tx(13.))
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
                let (a, d) = stats(cm);
                let mut meta = format!(
                    "{} · {} · {} · +{} −{}",
                    cm.author,
                    when(cm.time),
                    plural(cm.files.len(), "file", "files"),
                    dv_core::doc::fmt_thousands(a),
                    dv_core::doc::fmt_thousands(d)
                );
                if cs.is_unpushed(i) {
                    meta.push_str(" · unpushed");
                }
                (cm.subject.clone(), short(&cm.sha).to_owned(), meta, format!("Commit {} of {}", i + 1, cs.list.len()))
            }
            Selection::Wip => ("Uncommitted".to_owned(), "working tree".to_owned(), plural(self.dirty, "file", "files"), String::new()),
        };
        let button = |id: &'static str, icon: IconName| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .glass_button()
                .text_color(c(FG))
                .cursor_pointer()
                .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
                .child(Icon::new(icon).size(px(15.)))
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
                        .child(button("header-commit-prev", IconName::ChevronUp).tip_keys("Previous commit", Some("⌥↑")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(false, cx))))
                        .child(button("header-commit-next", IconName::ChevronDown).tip_keys("Next commit", Some("⌥↓")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_commit(true, cx)))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .child(div().overflow_hidden().text_ellipsis().text_size(tx(13.5)).font_weight(FontWeight::SEMIBOLD).child(subject))
                        .child(
                            div()
                                .mt(px(2.))
                                .flex()
                                .gap(px(4.))
                                .overflow_hidden()
                                .text_size(tx(11.5))
                                .text_color(c(FG_FAINT))
                                .child(div().flex_none().font_family(MONO_FONT).child(hash))
                                .child(div().min_w_0().overflow_hidden().text_ellipsis().child(format!("· {meta}"))),
                        ),
                )
                .when(!pos.is_empty(), |d| d.child(div().flex_none().text_size(tx(12.)).text_color(c(FG_FAINT)).child(pos)))
                .child(
                    div()
                        .id("commit-all")
                        .flex_none()
                        .h(px(28.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .glass_button()
                        .text_size(tx(12.))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
                        .child("All changes")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_commits(Selection::All, cx))),
                )).into_any_element(),
        )
    }
}

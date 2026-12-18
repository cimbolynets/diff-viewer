//! Search across every commit of the comparison (Commits tab, "All commits"): each
//! commit's own patch, results grouped by commit, then file.

use crate::commits_view::{CommitsState, Panel, Selection, short, when};
use crate::diff_pane::eid;
use crate::review::Review;
use crate::side_panel::excerpt;
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::model::{Diff, LineKind};
use dv_core::search::{SearchResult, matcher, search_diff};
use dv_core::tree::FileTree;
use dv_core::{Match, commits};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, StyledText, Styled, div, font, prelude::FluentBuilder, px,
};
use std::sync::Arc;

const H_COMMIT: f32 = 48.;
const H_FILE: f32 = 26.;
const H_HIT: f32 = 22.;

/// Which commits a search in the Commits tab covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommitScope {
    /// The selected commit (all commits while none is selected).
    #[default]
    Selected,
    All,
}

pub struct CommitHits {
    /// Index into the commit list.
    pub commit: usize,
    pub diff: Arc<Diff>,
    pub result: SearchResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitRow {
    Commit(usize),
    /// Hits entry, file slot in its result.
    File(usize, usize),
    /// Hits entry, match index in its result.
    Hit(usize, usize),
}

pub struct AllHits {
    /// Commits with matches, in list order.
    pub hits: Vec<CommitHits>,
    pub total: usize,
    pub rows: Vec<HitRow>,
    pub layout: Layout,
    /// (hits entry, match index).
    pub current: Option<(usize, usize)>,
}

impl AllHits {
    fn new(hits: Vec<CommitHits>) -> AllHits {
        let mut rows = Vec::new();
        for (k, ch) in hits.iter().enumerate() {
            rows.push(HitRow::Commit(k));
            for (s, fm) in ch.result.files.iter().enumerate() {
                rows.push(HitRow::File(k, s));
                rows.extend((fm.start..fm.start + fm.count).map(|m| HitRow::Hit(k, m as usize)));
            }
        }
        let layout = Layout::new(rows.iter().map(|r| match r {
            HitRow::Commit(_) => H_COMMIT,
            HitRow::File(..) => H_FILE,
            HitRow::Hit(..) => H_HIT,
        }));
        let total = hits.iter().map(|h| h.result.matches.len()).sum();
        AllHits { hits, total, rows, layout, current: None }
    }

    fn row_of(&self, k: usize, m: usize) -> Option<usize> {
        self.rows.iter().position(|r| *r == HitRow::Hit(k, m))
    }
}

impl Review {
    /// The Commits tab's search covers all commits (rather than the shown document).
    pub fn searching_all_commits(&self) -> bool {
        self.panel == Panel::Commits
            && !self.query.is_empty()
            && matches!(&self.commits, CommitsState::Ready(c) if !c.list.is_empty())
            && (self.commit_scope == CommitScope::All || !matches!(self.selection, Selection::Commit(_)))
    }

    /// Searches every commit's patch on a background thread (reading the patches once per
    /// comparison).
    pub fn rerun_commit_search(&mut self, cx: &mut Context<Self>) {
        self.hits_generation += 1;
        let token = self.hits_generation;
        let re = match matcher(&self.query, self.search_opts) {
            Ok(Some(re)) if self.searching_all_commits() => re,
            _ => {
                self.all_hits = None;
                return;
            }
        };
        let CommitsState::Ready(cs) = &self.commits else { return };
        let (base, target) = (cs.base_sha.clone(), cs.target_sha.clone());
        let cached = self.patches.clone().filter(|(g, _)| *g == self.generation).map(|(_, p)| p);
        let generation = self.generation;
        let opts = self.search_opts;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let patches = match cached {
                        Some(p) => p,
                        None => {
                            let mut p = commits::patches(&repo, &base, &target, 3).map_err(|e| e.to_string())?;
                            p.reverse();
                            Arc::new(p.into_iter().map(Arc::new).collect::<Vec<_>>())
                        }
                    };
                    let hits: Vec<CommitHits> = patches
                        .iter()
                        .enumerate()
                        .filter_map(|(commit, diff)| {
                            let order: Vec<u32> = FileTree::build(diff).file_order(diff).into_iter().map(|i| i as u32).collect();
                            let result = search_diff(diff, &order, &re, opts);
                            (!result.matches.is_empty()).then(|| CommitHits { commit, diff: diff.clone(), result })
                        })
                        .collect();
                    Ok::<_, String>((patches, hits))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.hits_generation != token {
                    return;
                }
                match found {
                    Ok((patches, hits)) => {
                        this.patches = Some((generation, patches));
                        this.all_hits = Some(AllHits::new(hits));
                    }
                    Err(e) => {
                        this.all_hits = None;
                        this.notice = Some(e.into());
                    }
                }
                this.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn set_commit_scope(&mut self, scope: CommitScope, cx: &mut Context<Self>) {
        if scope != self.commit_scope {
            self.commit_scope = scope;
            self.rerun_commit_search(cx);
            cx.notify();
        }
    }

    /// Shows hit `m` of entry `k`: its commit, then the line.
    pub fn open_hit(&mut self, k: usize, m: usize, cx: &mut Context<Self>) {
        let Some(all) = self.all_hits.as_mut() else { return };
        let Some(ch) = all.hits.get(k) else { return };
        let (commit, target) = (ch.commit, ch.result.matches[m]);
        all.current = Some((k, m));
        // Browsing these results: keep them when the hit's commit gets selected.
        self.commit_scope = CommitScope::All;
        if self.shown == Selection::Commit(commit) {
            if let Some(ix) = self.search.matches.iter().position(|x| *x == target) {
                self.select_match(ix, cx);
            }
        } else {
            // The commit's document has the same lines as its patch.
            self.pending_match = Some(target);
            self.select(Selection::Commit(commit), cx);
        }
        self.reveal_hit_row(k, m);
        cx.notify();
    }

    /// The next or previous hit across all commits.
    pub fn step_hit(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(all) = &self.all_hits else { return };
        if all.total == 0 {
            return;
        }
        let len = |k: usize| all.hits[k].result.matches.len();
        let n = all.hits.len();
        let (k, m) = match all.current {
            None => (0, 0),
            Some((k, m)) if forward => {
                if m + 1 < len(k) {
                    (k, m + 1)
                } else {
                    ((k + 1) % n, 0)
                }
            }
            Some((k, m)) => {
                if m > 0 {
                    (k, m - 1)
                } else {
                    let k = (k + n - 1) % n;
                    (k, len(k) - 1)
                }
            }
        };
        self.open_hit(k, m, cx);
    }

    fn reveal_hit_row(&mut self, k: usize, m: usize) {
        let Some(all) = &self.all_hits else { return };
        let Some(row) = all.row_of(k, m) else { return };
        let top = all.layout.top(row);
        let y = f32::from(-self.side_scroll.offset().y);
        let h = f32::from(self.side_scroll.bounds().size.height).max(1.);
        if top < y || top + H_HIT > y + h {
            self.side_scroll.set_offset(gpui::point(px(0.), px(-(top - h / 2.).max(0.))));
        }
    }

    /// "3 / 12 · 2 commits".
    pub fn all_hits_summary(&self) -> Option<SharedString> {
        let all = self.all_hits.as_ref()?;
        if all.total == 0 {
            return Some("0 matches".into());
        }
        let pos = all.current.map_or(0, |(k, m)| all.hits[..k].iter().map(|h| h.result.matches.len()).sum::<usize>() + m + 1);
        let n = all.hits.len();
        Some(
            format!(
                "{} / {} · {} {}",
                dv_core::doc::fmt_thousands(pos as u64),
                dv_core::doc::fmt_thousands(all.total as u64),
                dv_core::doc::fmt_thousands(n as u64),
                if n == 1 { "commit" } else { "commits" }
            )
            .into(),
        )
    }

    /// Selected commit | All commits, under the search field in the Commits tab.
    pub fn render_commit_scope(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let CommitsState::Ready(cs) = &self.commits else { return None };
        if self.panel != Panel::Commits || self.query.is_empty() || cs.list.is_empty() {
            return None;
        }
        let selected = match self.selection {
            Selection::Commit(i) => Some(short(&cs.list[i].sha).to_owned()),
            _ => None,
        };
        let all = self.searching_all_commits();
        let seg = |id: &'static str, label: String, on: bool, disabled: bool| {
            div()
                .id(id)
                .flex_1()
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .text_size(px(11.5))
                .bg(if on { c(SEGMENT_ON) } else { ca(0) })
                .text_color(c(if on { 0xffffff } else { FG_FAINT }))
                .when(disabled, |d| d.opacity(0.45))
                .when(!disabled, |d| d.cursor_pointer())
                .child(label)
        };
        Some(
            div()
                .flex()
                .gap(px(2.))
                .p(px(2.))
                .rounded(px(7.))
                .bg(c(FIELD_BG))
                .border_1()
                .border_color(c(BORDER))
                .child(
                    seg("scope-commit", selected.clone().unwrap_or_else(|| "Selected commit".into()), !all, selected.is_none())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_commit_scope(CommitScope::Selected, cx))),
                )
                .child(
                    seg("scope-all", "All commits".into(), all, false)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_commit_scope(CommitScope::All, cx))),
                )
                .into_any_element(),
        )
    }

    /// Results of the all-commits search.
    pub fn render_all_hits(&self, cx: &mut Context<Self>) -> AnyElement {
        let message = |text: &'static str| div().p(px(10.)).text_size(px(12.5)).text_color(c(FG_FAINT)).child(text).into_any_element();
        let (Some(all), CommitsState::Ready(cs)) = (&self.all_hits, &self.commits) else { return message("Searching…") };
        if all.total == 0 {
            return message("No matches.");
        }
        let mono = font(MONO_FONT);
        let rail = || div().relative().w(px(16.)).flex_none().h_full().child(div().absolute().top_0().bottom_0().left(px(7.)).w(px(2.)).bg(c(BORDER)));
        let rows = |ix: usize| -> AnyElement {
            match all.rows[ix] {
                HitRow::Commit(k) => {
                    let ch = &all.hits[k];
                    let cm = &cs.list[ch.commit];
                    let on = self.shown == Selection::Commit(ch.commit);
                    div()
                        .id(eid("hit-commit", ix))
                        .size_full()
                        .flex()
                        .gap(px(10.))
                        .pl(px(8.))
                        .pr(px(10.))
                        .rounded(px(6.))
                        .bg(if on { ca(SELECTION) } else { ca(0) })
                        .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff0a))))
                        .cursor_pointer()
                        .child(
                            div().relative().w(px(16.)).flex_none().h_full().flex().justify_center().child(
                                div().mt(px(11.)).size(px(10.)).rounded(px(5.)).border_2().border_color(c(if cs.is_unpushed(ch.commit) { WIP } else { 0x6cb4ff })).bg(c(PANEL_BG)),
                            ),
                        )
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
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(cm.subject.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .px(px(6.))
                                                .rounded(px(8.))
                                                .bg(c(RESULT_MATCH_BG))
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::BOLD)
                                                .line_height(px(16.))
                                                .text_color(c(MATCH_CURRENT_FG))
                                                .child(dv_core::doc::fmt_thousands(ch.result.matches.len() as u64)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(7.))
                                        .text_size(px(11.))
                                        .text_color(c(FG_DIM))
                                        .child(div().font_family(MONO_FONT).child(short(&cm.sha).to_owned()))
                                        .child(when(cm.time)),
                                ),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_hit(k, 0, cx)))
                        .into_any_element()
                }
                HitRow::File(k, s) => {
                    let ch = &all.hits[k];
                    let fm = ch.result.files[s];
                    let f = &ch.diff.files[fm.file as usize];
                    let path = f.path();
                    let (dir, name) = match path.rfind('/') {
                        Some(i) => (&path[..i], &path[i + 1..]),
                        None => ("", path),
                    };
                    let first = fm.start as usize;
                    div()
                        .id(eid("hit-file", ix))
                        .size_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(8.))
                        .pr(px(8.))
                        .rounded(px(5.))
                        .text_size(px(12.))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(0xffffff0a)))
                        .child(rail())
                        .child(
                            div()
                                .w(px(12.))
                                .flex_none()
                                .text_center()
                                .font_family(MONO_FONT)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(status_color(f.status)))
                                .child(f.status.letter().to_string()),
                        )
                        .child(div().flex_none().max_w(px(150.)).overflow_hidden().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(px(11.)).text_color(c(FG_DIM)).child(dir.to_owned()))
                        .child(div().text_size(px(11.)).text_color(c(FG_HIT_COUNT)).child(fm.count.to_string()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_hit(k, first, cx)))
                        .into_any_element()
                }
                HitRow::Hit(k, m) => {
                    let ch = &all.hits[k];
                    let hit: Match = ch.result.matches[m];
                    let line = &ch.diff.lines[hit.line as usize];
                    let colors = line_colors(line.kind);
                    let no = if line.kind == LineKind::Removed { line.old_no } else { line.new_no };
                    let (shown, runs) = excerpt(ch.diff.line_text(line), ch.result.for_line(hit.line), &mono);
                    let selected = all.current == Some((k, m));
                    div()
                        .id(eid("hit-line", ix))
                        .size_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(8.))
                        .pr(px(8.))
                        .rounded(px(5.))
                        .font_family(MONO_FONT)
                        .text_size(px(11.5))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(ca(SELECTION)))
                        .when(!selected, |d| d.hover(|s| s.bg(ca(0xffffff0f))))
                        .child(rail())
                        .child(div().w(px(34.)).flex_none().text_right().text_color(c(FG_LINE_NO)).child(no.to_string()))
                        .child(div().w(px(10.)).flex_none().text_color(c(colors.sign_color)).child(colors.sign))
                        .child(div().min_w_0().overflow_hidden().child(StyledText::new(SharedString::from(shown)).with_runs(runs)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_hit(k, m, cx)))
                        .into_any_element()
                }
            }
        };
        self.side_list(&all.layout, rows).into_any_element()
    }
}

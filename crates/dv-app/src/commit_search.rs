//! Search across every commit of the comparison (Commits tab, "All commits"): each
//! commit's own patch, results grouped by commit, then file.

use crate::commits_view::{CommitsState, Panel, Selection, short};
use dv_core::when::short as age;
use crate::diff_pane::eid;
use crate::file_filter::FileFilter;
use crate::review::Review;
use crate::side_panel::excerpt;
use crate::glass::Glass;
use crate::theme::*;
use crate::vlist::Layout;
use crate::ui::note;
use dv_core::model::{Diff, LineKind};
use dv_core::search::{SearchOptions, SearchResult, matcher, search_diff};
use dv_core::tree::FileTree;
use dv_core::{Match, commits};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, StyledText, Styled, div, prelude::FluentBuilder, px,
};
use futures::FutureExt;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

const H_COMMIT: f32 = 48.;
const H_FILE: f32 = 26.;
const H_HIT: f32 = 22.;

/// How long the patches read for a search are kept after it.
const KEEP_PATCHES: std::time::Duration = std::time::Duration::from_secs(60);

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
    /// Commits with matches, newest first as they are listed.
    pub hits: Vec<CommitHits>,
    pub total: usize,
    /// There are more than that: the search stopped.
    more: bool,
    pub rows: Vec<HitRow>,
    pub layout: Layout,
    /// (hits entry, match index).
    pub current: Option<(usize, usize)>,
    /// The search that found them ([`Review::hits_generation`]): until a newer search
    /// finishes they stay listed, but can't be opened.
    token: u64,
    /// The commits couldn't be read: there are none.
    failed: bool,
}

/// The base and target commits a range's patches were read for.
pub type Range = (String, String);

/// Every commit's patch in the range, oldest first.
pub type Patches = Arc<Vec<Arc<dv_core::model::Diff>>>;

/// [`Patches`] being read, shared by every search waiting for them.
pub type PatchRead = futures::future::Shared<gpui::Task<Result<Patches, String>>>;

impl AllHits {
    fn new(hits: Vec<CommitHits>, token: u64) -> AllHits {
        let mut rows = Vec::new();
        for (k, ch) in hits.iter().enumerate() {
            rows.push(HitRow::Commit(k));
            for (s, fm) in ch.result.files.iter().enumerate() {
                rows.push(HitRow::File(k, s));
                rows.extend((fm.start..fm.start + fm.count).map(|m| HitRow::Hit(k, m as usize)));
            }
        }
        let layout = Self::layout_of(&rows);
        let total = hits.iter().map(|h| h.result.matches.len()).sum();
        let more = hits.last().is_some_and(|h| h.result.more);
        AllHits { hits, total, more, rows, layout, current: None, token, failed: false }
    }

    /// A search whose commits couldn't be read.
    fn failed(token: u64) -> AllHits {
        AllHits { failed: true, ..AllHits::new(Vec::new(), token) }
    }

    fn layout_of(rows: &[HitRow]) -> Layout {
        Layout::new(rows.iter().map(|r| match r {
            HitRow::Commit(_) => ux(H_COMMIT),
            HitRow::File(..) => ux(H_FILE),
            HitRow::Hit(..) => ux(H_HIT),
        }))
    }

    /// Row heights follow the interface size.
    pub fn relayout(&mut self) {
        self.layout = Self::layout_of(&self.rows);
    }

    fn row_of(&self, k: usize, m: usize) -> Option<usize> {
        self.rows.iter().position(|r| *r == HitRow::Hit(k, m))
    }
}

/// Each commit's matches, newest first, as far as the limit goes; `None` once `current` (asked
/// before each commit) says another search has begun.
fn search_commits(patches: &Patches, re: &dv_core::search::Regex, opts: SearchOptions, filter: &FileFilter, current: impl Fn() -> bool) -> Option<Vec<CommitHits>> {
    let mut hits: Vec<CommitHits> = Vec::new();
    let mut left = opts.limit;
    // As listed, newest first: what there is room for is the latest.
    for (commit, diff) in patches.iter().enumerate().rev() {
        if !current() {
            return None;
        }
        let order: Vec<u32> = FileTree::build_with(diff, |f| filter.shows(&diff.files[f]))
            .file_order(diff)
            .into_iter()
            .map(|i| i as u32)
            .collect();
        let result = search_diff(diff, &order, re, SearchOptions { limit: left, ..opts });
        left -= result.matches.len();
        let more = result.more;
        if !result.matches.is_empty() {
            hits.push(CommitHits { commit, diff: diff.clone(), result });
        } else if more && let Some(last) = hits.last_mut() {
            last.result.more = true;
        }
        if more {
            break;
        }
    }
    Some(hits)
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
    /// range).
    pub fn rerun_commit_search(&mut self, cx: &mut Context<Self>) {
        let token = self.next_hits();
        let re = match matcher(&self.query, self.search_opts) {
            Ok(Some(re)) if self.searching_all_commits() => re,
            _ => {
                self.all_hits = None;
                return self.forget_patches(token, cx);
            }
        };
        let CommitsState::Ready(cs) = &self.commits else { return };
        let range = (cs.base_sha.clone(), cs.target_sha.clone());
        let cached = self.patches.clone().filter(|(r, _)| *r == range).map(|(_, p)| p);
        // Reading the patches takes seconds on a long range: every query typed meanwhile
        // waits for the one read.
        let loading = match (&cached, &self.patches_loading) {
            (Some(_), _) => None,
            (None, Some((r, l))) if *r == range => Some(l.clone()),
            (None, _) => {
                let repo = self.repo.clone();
                let (base, target) = range.clone();
                let read = cx
                    .background_executor()
                    .spawn(async move {
                        let mut p = commits::patches(&repo, &base, &target, 3).map_err(|e| e.to_string())?;
                        p.reverse();
                        Ok::<Patches, String>(Arc::new(p.into_iter().map(Arc::new).collect()))
                    })
                    .shared();
                self.patches_loading = Some((range.clone(), read.clone()));
                Some(read)
            }
        };
        let opts = self.search_opts;
        let filter = self.filter.clone();
        let live = self.hits_live.clone();
        cx.spawn(async move |this, cx| {
            let patches = match (cached, loading) {
                (Some(p), _) => Ok(p),
                (None, Some(read)) => read.await,
                (None, None) => return,
            };
            // Another search began while the patches were read: that one searches them.
            if live.load(Relaxed) != token {
                return;
            }
            let found = cx
                .background_executor()
                .spawn(async move {
                    let patches = patches?;
                    let hits = search_commits(&patches, &re, opts, &filter, || live.load(Relaxed) == token);
                    Ok::<_, String>((patches, hits))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.hits_generation != token {
                    return;
                }
                match found {
                    Ok((_, None)) => return,
                    Ok((patches, Some(hits))) => {
                        this.patches = Some((range, patches));
                        this.all_hits = Some(AllHits::new(hits, token));
                    }
                    Err(e) => {
                        // Read again next time.
                        this.patches_loading = None;
                        this.all_hits = Some(AllHits::failed(token));
                        (this.notice, this.notice_done) = (Some(e.into()), false);
                    }
                }
                this.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Begins a search of all commits, or drops the one running: the token of its results.
    pub(crate) fn next_hits(&mut self) -> u64 {
        self.hits_generation += 1;
        self.hits_live.store(self.hits_generation, Relaxed);
        self.hits_generation
    }

    /// Every commit's patch can take more memory than all else: they go a while after the last
    /// search of them (`token`: none was begun since).
    fn forget_patches(&mut self, token: u64, cx: &mut Context<Self>) {
        if self.patches.is_none() && self.patches_loading.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(KEEP_PATCHES).await;
            this.update(cx, |this, _| {
                if this.hits_generation == token {
                    (this.patches, this.patches_loading) = (None, None);
                }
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
        let generation = self.hits_generation;
        let Some(all) = self.all_hits.as_mut().filter(|a| a.token == generation) else { return };
        let Some(ch) = all.hits.get(k) else { return };
        let (commit, target) = (ch.commit, ch.result.matches[m]);
        all.current = Some((k, m));
        // Browsing these results: keep them when the hit's commit gets selected.
        self.commit_scope = CommitScope::All;
        if self.shown == Selection::Commit(commit) {
            // Another commit may be on its way: this one stays.
            if self.selection != self.shown {
                self.selection = self.shown;
                self.select_generation += 1;
                self.pending_match = None;
            }
            self.go_to_match(target, cx);
        } else {
            // The commit's document has the same lines as its patch.
            self.select(Selection::Commit(commit), cx);
            self.pending_match = Some((self.select_generation, target));
        }
        self.reveal_hit_row(k, m);
        cx.notify();
    }

    /// The next or previous hit across all commits.
    pub fn step_hit(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(all) = self.all_hits.as_ref().filter(|a| a.token == self.hits_generation) else { return };
        if all.total == 0 {
            return;
        }
        let len = |k: usize| all.hits[k].result.matches.len();
        let n = all.hits.len();
        let (k, m) = match all.current {
            None if forward => (0, 0),
            None => (n - 1, len(n - 1) - 1),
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
        if top < y || top + ux(H_HIT) > y + h {
            self.side_scroll.set_offset(gpui::point(px(0.), px(-(top - h / 2.).max(0.))));
        }
    }

    /// "3 / 12 · 2 commits".
    pub fn all_hits_summary(&self) -> Option<SharedString> {
        let all = self.all_hits.as_ref()?;
        if all.failed {
            return Some("Search failed".into());
        }
        if all.total == 0 {
            return Some("0 matches".into());
        }
        let total = crate::review::count(all.total, all.more);
        Some(
            match all.current {
                Some((k, m)) => {
                    let pos = all.hits[..k].iter().map(|h| h.result.matches.len()).sum::<usize>() + m + 1;
                    format!("{} / {total}", dv_core::doc::fmt_thousands(pos as u64))
                }
                None => {
                    let n = all.hits.len();
                    format!("{total} in {} {}", dv_core::doc::fmt_thousands(n as u64), if n == 1 { "commit" } else { "commits" })
                }
            }
            .into(),
        )
    }

    /// Selected commit | All commits, under the search field in the Commits tab.
    pub fn render_commit_scope(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let CommitsState::Ready(cs) = &self.commits else { return None };
        if self.panel != Panel::Commits || !self.showing_results() || cs.list.is_empty() {
            return None;
        }
        let selected = match self.selection {
            Selection::Commit(i) => cs.list.get(i).map(|c| short(&c.sha).to_owned()),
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
                .glass_segment(on)
                .text_size(tx(SECONDARY))
                .text_color(c(if on { FG_ON } else { FG_DIM }))
                .when(disabled, |d| d.opacity(0.45))
                .when(!disabled, |d| d.cursor_pointer())
                .child(label)
        };
        Some(
            div()
                .flex()
                .gap(px(2.))
                .p(px(2.))
                .glass_track()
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
        let message = |text: &'static str| note(text).into_any_element();
        let (Some(all), CommitsState::Ready(cs)) = (&self.all_hits, &self.commits) else { return message("Searching…") };
        if all.failed {
            return message("Search failed.");
        }
        if all.total == 0 {
            return message("No matches.");
        }
        let mono = code_font();
        let rail = || div().relative().w(px(16.)).flex_none().h_full().child(div().absolute().top_0().bottom_0().left(px(7.)).w(px(2.)).bg(ca(RAIL)));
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
                        .glass_row(on)
                        .when(!on, |d| d.hover(|s| s.bg(ca(HOVER))))
                        .cursor_pointer()
                        .child(
                            div().relative().w(px(16.)).flex_none().h_full().flex().justify_center().child(
                                div().mt(px(11.)).size(px(10.)).rounded(px(5.)).border_2().border_color(c(if cs.is_unpushed(ch.commit) { WIP } else { PUSHED })),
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
                                                .text_size(tx(TEXT))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(cm.subject.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .px(px(6.))
                                                .rounded(px(8.))
                                                .bg(c(RESULT_MATCH_BG))
                                                .text_size(tx(SMALL))
                                                .font_weight(FontWeight::BOLD)
                                                .line_height(tx(16.))
                                                .text_color(c(MATCH_CURRENT_FG))
                                                .child(dv_core::doc::fmt_thousands(ch.result.matches.len() as u64)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(7.))
                                        .text_size(tx(SMALL))
                                        .text_color(c(FG_DIM))
                                        .child(div().font_family(MONO_FONT).child(short(&cm.sha).to_owned()))
                                        .child(age(cm.time)),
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
                        .glass_row(false)
                        .text_size(tx(SECONDARY))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER)))
                        .child(rail())
                        .child(
                            div()
                                .w(px(12.))
                                .flex_none()
                                .text_center()
                                .font_family(MONO_FONT)
                                .text_size(tx(SMALL))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(status_color(f.status)))
                                .child(f.status.letter().to_string()),
                        )
                        .child(div().flex_none().max_w(px(150.)).overflow_hidden().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SMALL)).text_color(c(FG_DIM)).child(dir.to_owned()))
                        .child(div().text_size(tx(SMALL)).text_color(c(FG_HIT_COUNT)).child(fm.count.to_string()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_hit(k, first, cx)))
                        .into_any_element()
                }
                HitRow::Hit(k, m) => {
                    let ch = &all.hits[k];
                    let hit: Match = ch.result.matches[m];
                    let line = &ch.diff.lines[hit.line as usize];
                    let colors = line_colors(line.kind);
                    let no = if line.kind == LineKind::Removed { line.old_no } else { line.new_no };
                    let (shown, runs) = excerpt(ch.diff.line_text(line), ch.result.for_line(hit.line), &hit, &mono);
                    let selected = all.current == Some((k, m));
                    div()
                        .id(eid("hit-line", ix))
                        .size_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(8.))
                        .pr(px(8.))
                        .glass_row(false)
                        .font_family(MONO_FONT)
                        .text_size(tx(SECONDARY))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .cursor_pointer()
                        .when(selected, |d| d.glass_row(true))
                        .when(!selected, |d| d.hover(|s| s.bg(ca(HOVER))))
                        .child(rail())
                        .child(div().w(px(34.)).flex_none().text_right().text_color(c(FG_LINE_NO)).child(no.to_string()))
                        .child(div().w(px(10.)).flex_none().text_color(c(colors.sign_color)).child(colors.sign))
                        .child(div().min_w_0().overflow_hidden().child(StyledText::new(SharedString::from(shown)).with_runs(runs)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_hit(k, m, cx)))
                        .into_any_element()
                }
            }
        };
        self.side_list(&all.layout, rows, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_search_of_all_commits_stops_once_another_begins() {
        let one = |n: u32| {
            let patch = format!("diff --git a/f{n} b/f{n}\n--- a/f{n}\n+++ b/f{n}\n@@ -1 +1 @@\n-a\n+needle {n}\n");
            Arc::new(dv_core::parse::parse(patch.as_bytes()).unwrap())
        };
        let patches: Patches = Arc::new((0..4).map(one).collect());
        let opts = SearchOptions { limit: 100, ..Default::default() };
        let re = matcher("needle", opts).unwrap().unwrap();
        let filter = FileFilter::default();
        let hits = search_commits(&patches, &re, opts, &filter, || true).unwrap();
        assert_eq!(hits.iter().map(|h| h.commit).collect::<Vec<_>>(), [3, 2, 1, 0]);
        // Another began while the second was searched.
        let asked = Cell::new(0);
        let current = || {
            asked.set(asked.get() + 1);
            asked.get() <= 2
        };
        assert!(search_commits(&patches, &re, opts, &filter, current).is_none());
        assert_eq!(asked.get(), 3, "no commit searched after");
    }
}

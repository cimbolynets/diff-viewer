//! Side panel: the shared search field, the file tree and grouped search results.

use crate::diff_pane::{counts, eid};
use crate::commits_view::Panel;
use crate::review::Review;
use crate::ui::{
    CONTROL_H, INNER_H, PANEL_GAP, PANEL_INSET, ROW_END, UNDER_PANEL_HEAD, RowExt, TipExt, icon_button, inner_button, note, sign_toggle, tag,
};
use crate::review::MenuTarget;
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::vlist::{Layout, Scroll};
use dv_core::model::LineKind;
use dv_core::search::SearchResult;
use dv_core::tree::{TreeRow, TreeRowKind};
use gpui::{
    AnyElement, App, ClickEvent, Entity, Focusable, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, ScrollHandle, SharedString,
    StatefulInteractiveElement, StyledText, Styled, TextRun, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::InputState;
use gpui_component::{Icon, IconName};
use serde::{Deserialize, Serialize};

const H_TREE: f32 = 24.;
/// How much of a viewed file's row shows.
const VIEWED_FADE: f32 = 0.5;
const H_RESULT_FILE: f32 = 30.;
const H_RESULT_HIT: f32 = 22.;
/// Longest line excerpt shown in a result row.
const EXCERPT_BYTES: usize = 240;

/// A result row's text, with `hits` (byte ranges in `text`) highlighted: [`excerpt_text`].
pub(crate) fn excerpt(text: &str, hits: &[dv_core::Match], at: &dv_core::Match, mono: &gpui::Font) -> (String, Vec<TextRun>) {
    let (shown, parts) = excerpt_text(text, hits, at);
    let runs = parts
        .into_iter()
        .map(|(len, hit)| TextRun {
            len,
            font: mono.clone(),
            color: c(if hit { MATCH_CURRENT_FG } else { FG_CODE }),
            background_color: hit.then(|| c(RESULT_MATCH_BG)),
            underline: None,
            strikethrough: None,
        })
        .collect();
    (shown, runs)
}

/// Chars of a result row's text kept before its match.
const EXCERPT_BEFORE: usize = 12;

/// A result row's text: the line without its indentation, from a little before the row's
/// match `at` (`…` where it's cut) so the match shows in a narrow panel, at most
/// [`EXCERPT_BYTES`] long; and its runs, (bytes, hit). `hits` are the line's, in order.
fn excerpt_text(text: &str, hits: &[dv_core::Match], at: &dv_core::Match) -> (String, Vec<(usize, bool)>) {
    // The indentation is looked along only for a match near it: for each row of a line, a long
    // one would be.
    let at_start = text.floor_char_boundary(at.start as usize);
    let back = text[..at_start].char_indices().rev().nth(EXCERPT_BEFORE - 1).map(|(i, _)| i);
    let (start, cut) = match back {
        Some(b) if text[..b].chars().rev().any(|c| !c.is_whitespace()) => (b, true),
        _ => {
            let lead = text.len() - text.trim_start().len();
            let at_start = text.floor_char_boundary((at.start as usize).max(lead));
            let start = text[lead..at_start].char_indices().rev().nth(EXCERPT_BEFORE - 1).map_or(lead, |(i, _)| lead + i);
            (start, start > lead)
        }
    };
    let prefix = if cut { "…" } else { "" };
    let mut end = (start + EXCERPT_BYTES).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // Tabs only occur in the leading whitespace we cut, or are 1:1 replaced.
    let shown = format!("{prefix}{}", text[start..end].replace('\t', " "));
    // Where `text`'s byte `b` is in `shown`.
    let to_shown = |b: usize| text.floor_char_boundary(b.clamp(start, end)) - start + prefix.len();
    let mut runs: Vec<(usize, bool)> = Vec::new();
    let mut pos = 0usize;
    // Only those that start in it: `hits` are in order (a dense line has many).
    let from = hits.partition_point(|h| (h.start as usize) < start);
    let to = from + hits[from..].partition_point(|h| (h.start as usize) < end);
    for hm in &hits[from..to] {
        let (s, e) = (to_shown(hm.start as usize), to_shown(hm.end as usize));
        if s < pos || s >= e || (hm.start as usize) < start || !shown.is_char_boundary(s) || !shown.is_char_boundary(e) {
            continue;
        }
        if s > pos {
            runs.push((s - pos, false));
        }
        runs.push((e - s, true));
        pos = e;
    }
    if pos < shown.len() {
        runs.push((shown.len() - pos, false));
    }
    (shown, runs)
}

/// Folders pinned over the top of the tree, scrolled to `y` with rows `row_h` high: the
/// folders of the row under them, outermost first (a folder pins as its own row goes
/// under), at most `max`; and how far the innermost is pushed up by the row after its
/// folder (`-row_h..=0`).
pub fn sticky_dirs(rows: &[dv_core::tree::TreeRow], y: f32, row_h: f32, max: usize) -> (Vec<usize>, f32) {
    let open_with_rows = |i: usize| {
        matches!(rows[i].kind, TreeRowKind::Dir { open: true, .. }) && rows.get(i + 1).is_some_and(|n| n.depth > rows[i].depth)
    };
    let mut pinned: Vec<usize> = Vec::new();
    while pinned.len() < max {
        let d = pinned.len();
        let free = y + d as f32 * row_h;
        let r = (free / row_h).floor().max(0.) as usize;
        let Some(row) = rows.get(r) else { break };
        let next = match row.depth as usize {
            depth if depth > d => (0..r).rev().find(|&i| rows[i].depth as usize == d),
            depth if depth == d && (r as f32 * row_h) < free && open_with_rows(r) => Some(r),
            _ => None,
        };
        let Some(next) = next else { break };
        pinned.push(next);
    }
    let push = pinned.last().map_or(0., |&last| {
        let depth = rows[last].depth;
        let end = (last + 1..rows.len()).find(|&i| rows[i].depth <= depth);
        end.map_or(0., |e| (e as f32 * row_h - y - pinned.len() as f32 * row_h).clamp(-row_h, 0.))
    });
    (pinned, push)
}

/// A folder of a tree: chevron, name, `count` and changes; `viewed`: all its files are, and it is
/// faded as they are. To be given the look of a row.
pub fn dir_row(id: gpui::ElementId, r: &dv_core::tree::TreeRow, open: bool, viewed: bool, count: Option<AnyElement>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(8. + r.depth as f32 * 14.))
        .pr(px(ROW_END))
        .text_size(tx(TEXT))
        .whitespace_nowrap()
        .text_color(c(FG_FOLDER))
        .child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(12.)).text_color(c(FG_DIM)))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().when(viewed, |d| d.opacity(VIEWED_FADE)).child(r.label.clone()))
        .children(count)
        .child(div().flex_none().when(viewed, |d| d.opacity(VIEWED_FADE)).child(counts(r.additions, r.deletions)))
}

pub fn tree_layout(n: usize) -> Layout {
    Layout::new(std::iter::repeat_n(ux(H_TREE), n))
}

pub fn results_layout(r: &SearchResult) -> Layout {
    Layout::new(r.files.iter().flat_map(|f| std::iter::once(ux(H_RESULT_FILE)).chain(std::iter::repeat_n(ux(H_RESULT_HIT), f.count as usize))))
}

/// A field that searches a list of the panel; its buttons go after it.
pub fn search_field(input: &Entity<InputState>, window: &Window, cx: &App) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .h(px(CONTROL_H))
        .pl(px(3.))
        .pr(px(3.))
        .glass_field(input.focus_handle(cx).is_focused(window))
        // As in the find bar.
        .on_action(|_: &gpui_component::input::Enter, _, _| {})
        // The search stays, to go on with in the diff.
        .on_action(|_: &gpui_component::input::Escape, window, cx| window.dispatch_action(Box::new(crate::actions::FocusDiff), cx))
        .child(
            div().size(px(INNER_H)).flex_none().flex().items_center().justify_center().text_color(c(FG_DIM)).child(Icon::new(IconName::Search).size(px(13.))),
        )
        .child(crate::ui::typed_in(input, cx))
}

/// Empties a search field.
pub fn clear_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    inner_button(id, Icon::new(IconName::Close))
        .debug_selector(move || id.into())
        .tip("Clear")
}

/// A file that something was found in: its name, folder, and how many.
pub(crate) fn path_row(id: gpui::ElementId, status: Option<dv_core::model::FileStatus>, path: &str, hits: usize) -> gpui::Stateful<gpui::Div> {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    div()
        .id(id)
        .h(px(26.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .list_row(false)
        .text_size(tx(SECONDARY))
        .whitespace_nowrap()
        .map(|d| match status {
            Some(s) => d.child(crate::file_mark::letter(s)),
            None => d.child(crate::file_mark::glyph(path)),
        })
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SMALL)).text_color(c(FG_DIM)).child(dir.to_owned()))
        .when(hits > 0, |d| d.child(div().text_size(tx(SMALL)).text_color(c(FG_HIT_COUNT)).child(hits.to_string())))
}

/// A line that something was found in; `sign`: how it changed, in a diff.
pub(crate) fn hit_row(
    id: gpui::ElementId,
    no: u32,
    sign: Option<(&'static str, gpui::Hsla)>,
    shown: String,
    runs: Vec<TextRun>,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(10.))
        .pr(px(8.))
        .list_row(selected)
        .font_family(mono_font())
        .text_size(tx(SECONDARY))
        .whitespace_nowrap()
        .overflow_hidden()
        .child(div().w(px(26.)).flex_none().text_right().text_color(c(FG_LINE_NO)).when(no > 0, |d| d.child(no.to_string())))
        .child(div().w(px(10.)).flex_none().when_some(sign, |d, (sign, color)| d.text_color(color).child(sign)))
        .child(div().min_w_0().overflow_hidden().child(StyledText::new(SharedString::from(shown)).with_runs(runs)))
}

/// The first row seen of the tree, by its folder or its first file, and where it is on screen.
#[derive(Clone)]
pub struct TreePlace {
    pub dir: Option<String>,
    pub file: usize,
    pub top: f32,
}

/// A row of a tree by its path, a folder's with a slash at its end, and where it is on screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeAt {
    pub path: String,
    pub top: f32,
}

/// Under the last row of a list in the panel.
const LIST_END: f32 = 10.;

/// Where a list in the panel is scrolled to.
pub(crate) fn scrolled_to(scroll: &ScrollHandle, layout: &Layout) -> f32 {
    crate::vlist::scroll_top(f32::from(scroll.offset().y), layout.total() + LIST_END, f32::from(scroll.bounds().size.height))
}

/// [`sticky_dirs`] of a tree in the panel.
pub(crate) fn pinned_dirs(scroll: &ScrollHandle, tree: &[TreeRow], layout: &Layout) -> (Vec<usize>, f32) {
    let h = ux(H_TREE);
    // None is known before it was drawn: as many as there are, then.
    let view = Some(f32::from(scroll.bounds().size.height)).filter(|&h| h > 0.).unwrap_or(f32::MAX);
    sticky_dirs(tree, scrolled_to(scroll, layout), h, ((view * 0.4) / h).floor().max(1.) as usize)
}

/// The first row seen of a tree in the panel, under the folders pinned over it, and where it is on
/// screen.
pub(crate) fn first_seen(scroll: &ScrollHandle, tree: &[TreeRow], layout: &Layout) -> Option<(usize, f32)> {
    let y = scrolled_to(scroll, layout);
    let under = pinned_dirs(scroll, tree, layout).0.len() as f32 * ux(H_TREE);
    let at = layout.row_at(y + under);
    (at < tree.len()).then(|| (at, layout.top(at) - y))
}

impl Review {
    /// The side panel beside what this tab shows. A file gone to from a list has that list's, as it
    /// was there.
    pub fn render_side(&mut self, shows: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.list_beside(cx) {
            Some(list) => {
                self.explorer_left();
                list.update(cx, |r, cx| {
                    if r.comments.stale {
                        r.load_comments(cx);
                    }
                    r.follow_writing(window, cx);
                    r.follow_mentions(cx);
                    let panel = r.render_side_panel(1., true, window, cx).into_any_element();
                    r.watch_unseen(window, cx);
                    // For the message gone to: there is no diff of it here to outline a file in.
                    r.render_flash(window, cx);
                    panel
                })
            }
            None => self.render_side_panel(shows, false, window, cx).into_any_element(),
        }
    }

    /// `shows`: how far what the diff brought has faded in; `aside`: it is beside another tab's file.
    pub fn render_side_panel(&mut self, shows: f32, aside: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Trackpad input, in step with frames, before anything reads where things are.
        let scroll = self.list_scroll().clone();
        crate::smooth::apply(&mut self.side_wheel_input, &scroll, window);
        self.update_found(window, cx);
        // A file has no diff to list: what is searched for, or the files of its version.
        let file = self.file.clone();
        let alone = file.is_some();
        let has_query = self.showing_results();
        if has_query {
            self.explorer_left();
        }
        // In a commit: its files, as those of the whole comparison are listed.
        let commits = self.panel == Panel::Commits && !self.in_commit();
        let comments = self.panel == Panel::Comments;
        if !comments {
            self.comments.confirm_listed = None;
        }
        let list = match (has_query, commits) {
            _ if alone && !has_query => self.in_list_room(Self::render_explorer, cx),
            _ if comments => self.render_comments(window, cx),
            (true, _) if self.lists_found() => self.in_list_room(|r, window, cx| r.render_found(window, cx), cx),
            (true, _) if self.searching_all_commits() => self.in_list_room(|r, window, cx| r.render_all_hits(window, cx), cx),
            (true, _) => self.in_list_room(Self::render_results, cx),
            (false, true) => self.render_commits(cx),
            (false, false) => self.in_list_room(Self::render_tree, cx),
        };
        // The other lists have one of their own.
        let line = match (alone, has_query || comments || commits) {
            (_, true) => None,
            (true, _) => self.render_explorer_line(cx),
            (false, _) => self.render_totals(window, cx),
        };
        glass::panel(div()
            .debug_selector(|| "side-panel".into())
            .relative()
            .w(px(crate::ui::panels(cx).side_w - glass::GAP))
            .ml(px(glass::GAP))
            .mt(px(glass::GAP))
            .mb(px(PANEL_FOOT))
            .flex_none()
            .min_h_0()
            .flex()
            .flex_col()
            .map(|d| match &file {
                Some(file) => d.child(self.render_explorer_head(file, aside, cx)),
                None => d.child(self.render_panel_tabs(cx)),
            })
            .children(self.render_commit_bar(cx))
            .children((!comments).then(|| self.render_search_block(window, cx)))
            .child(div().flex_1().min_h_0().flex().flex_col().opacity(shows).children(line).child(list))
            .child(crate::ui::resize_handle(crate::ui::Edge::SidePanel)))
    }

    fn render_search_block(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_query = !self.query.is_empty();
        let o = self.search_opts;
        let field = search_field(&self.search_input, window, cx)
            .when(has_query, |d| d.child(clear_button("clear-search").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_search(window, cx)))))
            .child(
                sign_toggle("match-case", "Aa", o.case_sensitive).tip("Match case")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.case_sensitive = !o.case_sensitive, cx))),
            )
            .child(
                sign_toggle("regex", ".*", o.regex).tip("Regular expression")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.regex = !o.regex, cx))),
            );
        let all_commits = self.searching_all_commits();
        let found = self.lists_found();
        let (list, known) = if found {
            ("said-found", (!self.found_looking()).then(|| self.found_summary()))
        } else if all_commits && !self.search_error {
            ("said-all-commits", self.all_hits_summary())
        } else {
            ("said-diff", self.searching.is_none().then(|| self.results_summary()))
        };
        let meanwhile = || if found { self.found_summary() } else { "…".into() };
        let summary = crate::ui::said(list, known, meanwhile, window, cx);
        let scope = |id: &'static str, sign: &'static str, on: bool| sign_toggle(id, sign, on).size(px(CONTROL_H)).text_size(tx(TEXT));
        let controls = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(tx(SECONDARY))
            .text_color(c(FG_DIM))
            // Only a diff has lines that were added or removed.
            .when(!found, |d| d.child(scope("scope-add", "+", o.added).tip("Added lines").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.added = !o.added, cx))))
                .child(scope("scope-del", "−", o.removed).tip("Removed lines").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.removed = !o.removed, cx))))
                .child(scope("scope-ctx", "·", o.context).tip("Context lines").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.context = !o.context, cx)))))
            .child(
                div().flex_1().min_w_0().overflow_hidden().text_ellipsis().px(px(4.)).whitespace_nowrap().when(!found, |d| d.text_right()).child(summary),
            )
            .child(icon_button("prev-match", Icon::new(IconName::ChevronUp)).debug_selector(|| "prev-match".into()).tip_keys("Previous match", Some("⇧↩")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_match(false, window, cx))))
            .child(icon_button("next-match", Icon::new(IconName::ChevronDown)).debug_selector(|| "next-match".into()).tip_keys("Next match", Some("↩")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_match(true, window, cx))));
        let scope = self.render_commit_scope(cx).or_else(|| self.render_scopes(cx));
        div()
            .flex()
            .flex_col()
            .gap(px(PANEL_GAP))
            .px(px(PANEL_INSET))
            .pt(px(self.under_head()))
            .pb(px(PANEL_GAP))
            .child(
                div()
                    .flex()
                    .gap(px(PANEL_INSET))
                    .child(field.debug_selector(|| "search-field".into()).flex_1().min_w_0())
                    // What else there is to do with the list.
                    .child(if self.file.is_some() { self.render_fold_explorer(cx) } else { self.render_funnel(cx) }),
            )
            .children(scope)
            .when(has_query, |d| d.child(controls))
    }

    /// Over the search field: less under the panel's tabs than under a commit's header.
    pub fn under_head(&self) -> f32 {
        if self.on_commit() { PANEL_GAP } else { UNDER_PANEL_HEAD }
    }

    /// The list that `draw` makes with [`Review::side_list`], or what is there instead: made once the
    /// room it has is known, for it to be drawn to its ends, where it is scrolled to.
    pub(crate) fn in_list_room(&self, draw: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> AnyElement + 'static, cx: &Context<Self>) -> AnyElement {
        let review = cx.entity();
        let list = crate::vlist::scrolled_in_room(self.list_scroll(), move |window, cx| {
            let list = review.update(cx, |r, cx| draw(r, window, cx));
            div().size_full().flex().flex_col().child(list).into_any_element()
        });
        div().flex_1().min_h_0().w_full().child(list).into_any_element()
    }

    /// Visible part of a side list, in its room ([`Review::in_list_room`]).
    pub(crate) fn side_list(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement, window: &Window, cx: &Context<Self>) -> gpui::Div {
        self.side_list_with(layout, rows, None, window, cx)
    }

    /// [`Self::side_list`], with row `kept` also while it is out of view.
    pub(crate) fn side_list_keeping(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement, kept: Option<usize>, window: &Window, cx: &Context<Self>) -> gpui::Div {
        self.side_rows(layout, rows, None, kept, window, cx)
    }

    /// Visible part of a side list, with `overlay` (and its height) over its top: rows start
    /// under it.
    pub fn side_list_with(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement, overlay: Option<(AnyElement, f32)>, window: &Window, cx: &Context<Self>) -> gpui::Div {
        self.side_rows(layout, rows, overlay, None, window, cx)
    }

    fn side_rows(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement, overlay: Option<(AnyElement, f32)>, kept: Option<usize>, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let scroll = self.list_scroll();
        let h = f32::from(scroll.bounds().size.height);
        scroll.settle(h, layout.total() + LIST_END);
        let y = scrolled_to(scroll, layout);
        let clip = y + overlay.as_ref().map_or(0., |o| o.1);
        let visible = layout.visible(y, h, 1);
        let kept = kept.filter(|ix| !visible.contains(ix));
        let children: Vec<AnyElement> = visible
            .chain(kept)
            .map(|ix| div().absolute().top(px(layout.top(ix) - clip)).left_0().right_0().h(px(layout.height(ix))).child(rows(ix)).into_any_element())
            .collect();
        div().relative().flex_1().min_h_0().flex().flex_col().child(
            div()
                .id("side-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .px(px(PANEL_INSET))
                .child(
                    crate::smooth::content(div(), window.current_view(), cx, |r| Some(&mut r.side_wheel_input))
                        .relative()
                        .w_full()
                        .h(px(layout.total() + LIST_END))
                        .child(div().absolute().top(px(clip)).left_0().right_0().h(px((y + h - clip).max(0.))).overflow_hidden().children(children)),
                ),
        )
        .children(overlay.map(|o| o.0))
        .child(crate::vlist::is_filled("side-list", scroll, (y, y + h), layout.total()))
        .child(crate::ui::scrollbar("side-scrollbar", scroll))
    }

    /// The folders of the rows at the top of the tree, pinned over it; a click scrolls back
    /// to the folder.
    pub fn render_pinned_dirs(&self, tree: &[TreeRow], layout: &Layout, cx: &Context<Self>) -> Option<(AnyElement, f32)> {
        let h = ux(H_TREE);
        let (pinned, push) = pinned_dirs(self.list_scroll(), tree, layout);
        if pinned.is_empty() {
            return None;
        }
        let n = pinned.len();
        let rows: Vec<AnyElement> = pinned
            .iter()
            .enumerate()
            .map(|(k, &ix)| {
                let r = &tree[ix];
                let TreeRowKind::Dir { path, open } = &r.kind else { return div().into_any_element() };
                // Pushed up, the innermost slides under its parent: clipped there.
                let push = if k == n - 1 { push } else { 0. };
                let row = dir_row(eid("tree-pinned", ix), r, *open, self.row_viewed(r), None)
                    .list_row(false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        // The folder's own row where its pinned copy was: its first rows below.
                        this.list_scroll().set_offset(gpui::point(px(0.), px(-(ix as f32 - k as f32) * h)));
                        cx.notify();
                    }));
                let target = MenuTarget::Dir { path: path.to_string() };
                div()
                    .absolute()
                    .top(px(k as f32 * h))
                    .left_0()
                    .right_0()
                    .h(px(h + push))
                    .overflow_hidden()
                    .child(
                        div().absolute().top(px(push)).left_0().right_0().h(px(h)).child(crate::menus::menu_row(row.into_any_element(), target, cx)),
                    )
                    .into_any_element()
            })
            .collect();
        let pinned_h = n as f32 * h + push;
        Some((
            div()
                .id("tree-pinned")
                .absolute()
                .top_0()
                .left(px(PANEL_INSET))
                .right(px(PANEL_INSET))
                .h(px(pinned_h))
                .border_b_1()
                .border_color(ca(HAIRLINE))
                .block_mouse_except_scroll()
                .children(rows)
                .into_any_element(),
            pinned_h,
        ))
    }

    /// Where the list in the panel is scrolled to.
    pub(crate) fn list_scroll(&self) -> &Scroll {
        if self.tree_shown() { &self.tree_scroll } else { &self.side_scroll }
    }

    /// Whether the panel lists the files of the diff.
    fn tree_shown(&self) -> bool {
        self.file.is_none() && !self.showing_results() && (self.panel == Panel::Files || self.panel == Panel::Commits && self.in_commit())
    }

    /// Lists the tree's rows anew after folders of it closed or opened: the rest stays where it is
    /// on screen, and a folder that closed is where its files were.
    pub(crate) fn refresh_tree_in_place(&mut self) {
        let was = self.tree_place();
        self.refresh_tree();
        self.put_tree_back(was);
    }

    /// Where the tree is, to be put back after its rows changed; none at its top, where it stays.
    pub(crate) fn tree_place(&self) -> Option<TreePlace> {
        if scrolled_to(&self.tree_scroll, &self.shown.tree_layout) <= 0. {
            return None;
        }
        let (at, top) = first_seen(&self.tree_scroll, &self.shown.tree_rows, &self.shown.tree_layout)?;
        let row = &self.shown.tree_rows[at];
        let dir = match &row.kind {
            TreeRowKind::Dir { path, .. } => Some(path.clone()),
            TreeRowKind::File { .. } => None,
        };
        let file = *self.shown.doc.as_ref()?.order.get(row.first as usize)? as usize;
        Some(TreePlace { dir, file, top })
    }

    /// Where the tree of the tab is, for one opened again to have it there.
    pub(crate) fn tree_at(&self, cx: &App) -> Option<TreeAt> {
        if self.pending_tree.is_some() {
            return self.pending_tree.clone();
        }
        if self.file.is_some() {
            return self.explorer_at(cx);
        }
        let TreePlace { dir, file, top } = self.tree_place()?;
        let path = dir.map_or_else(|| self.shown.doc.as_ref().map(|d| d.diff.files[file].path().to_owned()), |d| Some(d + "/"))?;
        Some(TreeAt { path, top })
    }

    /// [`Review::put_tree_back`], in a tab opened again.
    pub(crate) fn put_tree_at(&mut self, at: &TreeAt) {
        let Some(doc) = &self.shown.doc else { return };
        let dir = at.path.strip_suffix('/').map(str::to_owned);
        let is_it = |path: &str| if dir.is_some() { path.starts_with(&at.path) } else { path == at.path };
        let file = doc.order.iter().map(|&f| f as usize).find(|&f| is_it(doc.diff.files[f].path()));
        self.put_tree_back(file.map(|file| TreePlace { dir, file, top: at.top }));
    }

    pub(crate) fn put_tree_back(&mut self, was: Option<TreePlace>) {
        let (Some(was), Some(doc)) = (was, &self.shown.doc) else { return };
        let dir = |r: &TreeRow| matches!((&r.kind, &was.dir), (TreeRowKind::Dir { path, .. }, Some(dir)) if path == dir);
        let file = || self.tree_row_at(doc.order.iter().position(|&f| f as usize == was.file)?);
        if let Some(row) = self.shown.tree_rows.iter().position(dir).or_else(file) {
            self.tree_scroll.set_offset(gpui::point(px(0.), px((was.top - self.shown.tree_layout.top(row)).min(0.))));
        }
    }

    /// The row of the file at this place in the tree, or of the closed folder it is in.
    pub(crate) fn tree_row_at(&self, place: usize) -> Option<usize> {
        self.shown.tree_rows.iter().position(|r| !matches!(r.kind, TreeRowKind::Dir { open: true, .. }) && r.files().contains(&place))
    }

    fn render_tree(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pinned = self.render_pinned_dirs(&self.shown.tree_rows, &self.shown.tree_layout, cx);
        let Some(doc) = &self.shown.doc else { return div().into_any_element() };
        let serial = self.shown.serial;
        let current = self.current_file().and_then(|file| self.tree_row_at(doc.order.iter().position(|&f| f as usize == file)?));
        let new_in = self.new_in_files();
        // How many comments each file has: room for the most its count says.
        let mut on_file: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for &f in self.comments.files.values() {
            *on_file.entry(f).or_default() += 1;
        }
        let rows = |ix: usize| -> AnyElement {
            let r = &self.shown.tree_rows[ix];
            let pad = 8. + r.depth as f32 * 14.;
            let base = div()
                .id(eid("tree", ix))
                .size_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(pad))
                .pr(px(ROW_END))
                .text_size(tx(TEXT))
                .whitespace_nowrap();
            let target = match &r.kind {
                TreeRowKind::Dir { path, .. } => MenuTarget::Dir { path: path.to_string() },
                TreeRowKind::File { file } => MenuTarget::File { path: doc.diff.files[*file].path().to_owned(), file: *file, line: None, serial },
            };
            let el = match &r.kind {
                TreeRowKind::Dir { path, open } => {
                    let path = path.clone();
                    // What is new in it is seen while it is closed too.
                    let files = doc.order.get(r.files()).filter(|_| !*open && !new_in.is_empty()).unwrap_or_default();
                    let (new, answers) = files.iter().filter_map(|&f| new_in.get(&(f as usize))).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
                    let count = (new > 0).then(|| {
                        let on: usize = files.iter().filter_map(|&f| on_file.get(&(f as usize))).sum();
                        let count = crate::comments_panel::comment_count(format!("tree-comments-in-{ix}"), 0, new, on.to_string().len());
                        count.id(eid("tree-comments-in", ix)).tip_keys(crate::unseen::says_new(answers), Some("U")).into_any_element()
                    });
                    dir_row(eid("tree", ix), r, *open, self.row_viewed(r), count)
                        .debug_selector(move || format!("tree-row-{ix}"))
                        .list_row(current == Some(ix))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_dir(&path, cx)))
                        .into_any_element()
                }
                TreeRowKind::File { file } => {
                    let file = *file;
                    let f = &doc.diff.files[file];
                    let generated = doc.cards[file].is_some_and(|c| c.is_generated());
                    // Viewed: a check where its glyph is, and the rest of it faded.
                    let viewed = self.view(file) == dv_core::marks::View::Yes;
                    let faded = |d: gpui::Div| d.when(viewed, |d| d.opacity(VIEWED_FADE));
                    base.relative()
                        .debug_selector(move || format!("tree-row-{ix}"))
                        .text_color(c(FG))
                        .list_row(current == Some(ix))
                        .child(crate::file_mark::edge_bar(f.status, 5., 2.5))
                        .child(crate::file_mark::letter(f.status))
                        .when(viewed, |d| {
                            d.child(div().debug_selector(move || format!("tree-viewed-{ix}")).flex_none().child(Icon::new(IconName::Check).size(px(14.)).text_color(c(ACCENT))))
                        })
                        .when(!viewed, |d| d.child(crate::file_mark::glyph(f.path())))
                        .child(faded(crate::file_mark::name(r.label.clone(), f.status).flex_1().min_w_0().overflow_hidden().text_ellipsis()))
                        .when(generated, |d| d.child(tag("generated", FG_DIM, NUMBER_BG)))
                        .children({
                            let open = self.comments.open_in.get(&file).copied().unwrap_or(0);
                            let (new, answers) = new_in.get(&file).copied().unwrap_or_default();
                            (open > 0 || new > 0).then(|| {
                                let room = on_file.get(&file).copied().unwrap_or(0).to_string().len();
                                let count = crate::comments_panel::comment_count(format!("tree-comments-{file}"), open, new, room).id(eid("tree-comments", file));
                                count.when(new > 0, |d| d.tip_keys(crate::unseen::says_new(answers), Some("U")))
                            })
                        })
                        .child(faded(div().flex_none().debug_selector(move || format!("tree-counts-{ix}")).child(counts(r.additions, r.deletions))))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.emit(crate::review::ReviewEvent::Jump(this.look()));
                            this.go_to_file(file, cx)
                        }))
                        .into_any_element()
                }
            };
            crate::menus::menu_row(el, target, cx)
        };
        self.with_list_menu(self.side_list_with(&self.shown.tree_layout, rows, pinned, window, cx), cx).into_any_element()
    }

    fn render_results(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = &self.shown.doc else { return div().into_any_element() };
        if self.search.matches.is_empty() {
            return if self.searching.is_some() { crate::ui::busy_note("results-loading", "Searching…") } else { note("No matches") }.into_any_element();
        }
        let mono = code_font();
        let row_el = |ix: usize| -> AnyElement {
            let slot = self.result_headers.partition_point(|&h| (h as usize) <= ix) - 1;
            let fm = self.search.files[slot];
            let header = self.result_headers[slot] as usize;
            let file = fm.file as usize;
            if ix == header {
                let f = &doc.diff.files[file];
                let row = path_row(eid("result-file", ix), Some(f.status), f.path(), fm.count as usize).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.emit(crate::review::ReviewEvent::Jump(this.look()));
                    this.go_to_file(file, cx)
                }));
                return div().pt(px(4.)).size_full().child(row).into_any_element();
            }
            let mi = fm.start as usize + (ix - header - 1);
            let m = self.search.matches[mi];
            let line = &doc.diff.lines[m.line as usize];
            let colors = line_colors(line.kind);
            let no = if line.kind == LineKind::Removed { line.old_no } else { line.new_no };
            let (shown, runs) = excerpt(doc.diff.line_text(line), self.search.for_line(m.line), &m, &mono);
            let selected = self.current_match == Some(mi);
            hit_row(eid("result-hit", ix), no, Some((colors.sign, c(colors.sign_color))), shown, runs, selected)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.emit(crate::review::ReviewEvent::Jump(this.look()));
                    this.select_match(mi, cx)
                }))
                .into_any_element()
        };
        let rows = |ix: usize| -> AnyElement {
            let slot = self.result_headers.partition_point(|&h| (h as usize) <= ix) - 1;
            let file = self.search.files[slot].file as usize;
            let target = MenuTarget::File { path: doc.diff.files[file].path().to_owned(), file, line: None, serial: self.shown.serial };
            crate::menus::menu_row(row_el(ix), target, cx)
        };
        self.with_list_menu(self.side_list(&self.results_layout, rows, window, cx), cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(start: usize, end: usize) -> dv_core::Match {
        dv_core::Match { line: 0, start: start as u32, end: end as u32 }
    }

    /// [`excerpt_text`] as it was, reading along the indentation for each row.
    fn excerpt_reference(text: &str, hits: &[dv_core::Match], at: &dv_core::Match) -> (String, Vec<(usize, bool)>) {
        let lead = text.len() - text.trim_start().len();
        let at_start = text.floor_char_boundary((at.start as usize).max(lead));
        let start = text[lead..at_start].char_indices().rev().nth(EXCERPT_BEFORE - 1).map_or(lead, |(i, _)| lead + i);
        let prefix = if start > lead { "…" } else { "" };
        let mut end = (start + EXCERPT_BYTES).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let shown = format!("{prefix}{}", text[start..end].replace('\t', " "));
        let to_shown = |b: usize| text.floor_char_boundary(b.clamp(start, end)) - start + prefix.len();
        let mut runs: Vec<(usize, bool)> = Vec::new();
        let mut pos = 0usize;
        let from = hits.partition_point(|h| (h.start as usize) < start);
        let to = from + hits[from..].partition_point(|h| (h.start as usize) < end);
        for hm in &hits[from..to] {
            let (s, e) = (to_shown(hm.start as usize), to_shown(hm.end as usize));
            if s < pos || s >= e || (hm.start as usize) < start || !shown.is_char_boundary(s) || !shown.is_char_boundary(e) {
                continue;
            }
            if s > pos {
                runs.push((s - pos, false));
            }
            runs.push((e - s, true));
            pos = e;
        }
        if pos < shown.len() {
            runs.push((shown.len() - pos, false));
        }
        (shown, runs)
    }

    /// Cut where reading along the whole indentation for each row cut it.
    #[test]
    fn an_excerpt_is_cut_as_it_was_without_reading_the_indentation_for_each_row() {
        let wide = " ".repeat(40);
        let words = "word ".repeat(30);
        for indent in ["", "  ", "\t\t", "\u{3000} \u{a0}", wide.as_str()] {
            for body in ["x", "let é = 日本語 + ab;", words.as_str(), "a\tb  c d e f g h i j k l m"] {
                let text = format!("{indent}{body}");
                let bounds: Vec<usize> = (0..=text.len()).filter(|&i| text.is_char_boundary(i)).collect();
                for (k, &s) in bounds.iter().enumerate() {
                    let m = hit(s, bounds[(k + 2).min(bounds.len() - 1)]);
                    let hits = [hit(0, bounds[1.min(bounds.len() - 1)]), m];
                    let hits = if hits[0].start == m.start { &hits[1..] } else { &hits[..] };
                    assert_eq!(excerpt_text(&text, hits, &m), excerpt_reference(&text, hits, &m), "{text:?} at {s}");
                }
            }
        }
    }

    /// The highlighted parts of an excerpt.
    fn hits_of(shown: &str, runs: &[(usize, bool)]) -> Vec<String> {
        let mut pos = 0;
        let mut out = Vec::new();
        for &(len, h) in runs {
            if h {
                out.push(shown[pos..pos + len].to_owned());
            }
            pos += len;
        }
        assert_eq!(pos, shown.len(), "runs cover the text");
        out
    }

    #[test]
    fn a_result_shows_its_match_however_far_along_the_line() {
        // Near the start: the line as it is, from its indentation.
        let text = "    let assistant = 1;";
        let (shown, runs) = excerpt_text(text, &[hit(8, 17)], &hit(8, 17));
        assert_eq!(shown, "let assistant = 1;");
        assert_eq!(hits_of(&shown, &runs), ["assistant"]);

        // Far along: from a few chars before it, marked as cut.
        let text = format!("{}assistant tail", "x".repeat(70));
        let (shown, runs) = excerpt_text(&text, &[hit(70, 79)], &hit(70, 79));
        assert_eq!(shown, format!("…{}assistant tail", "x".repeat(EXCERPT_BEFORE)));
        assert_eq!(hits_of(&shown, &runs), ["assistant"]);

        // Past the longest excerpt: still shown.
        let text = format!("{}assistant", "y".repeat(400));
        let (shown, runs) = excerpt_text(&text, &[hit(400, 409)], &hit(400, 409));
        assert!(shown.ends_with("assistant"));
        assert_eq!(hits_of(&shown, &runs), ["assistant"]);

        // Each row starts at its own match; earlier ones on the line aren't shown.
        let text = format!("assistant {}assistant", "z".repeat(60));
        let (shown, runs) = excerpt_text(&text, &[hit(0, 9), hit(70, 79)], &hit(70, 79));
        assert!(shown.starts_with('…'));
        assert_eq!(hits_of(&shown, &runs), ["assistant"]);

        // Multi-byte chars before the match cut on a char boundary.
        let text = format!("{}assistant", "é".repeat(40));
        let (shown, runs) = excerpt_text(&text, &[hit(80, 89)], &hit(80, 89));
        assert_eq!(shown, format!("…{}assistant", "é".repeat(EXCERPT_BEFORE)));
        assert_eq!(hits_of(&shown, &runs), ["assistant"]);
        // A match that is most of a long line is cut too.
        let long = "x".repeat(200_000);
        let all = dv_core::Match { line: 0, start: 0, end: 200_000 };
        let (shown, parts) = excerpt_text(&long, &[all], &all);
        assert_eq!((shown.len(), parts), (EXCERPT_BYTES, vec![(EXCERPT_BYTES, true)]));
    }
    use dv_core::tree::TreeRow;

    fn row(depth: u32, dir: bool) -> TreeRow {
        let kind = if dir { TreeRowKind::Dir { path: String::new(), open: true } } else { TreeRowKind::File { file: 0 } };
        TreeRow { depth, label: String::new(), kind, additions: 0, deletions: 0, file_count: 0, first: 0 }
    }

    /// a/ (0) › b/ (1) › x.ts (2), y.ts (3); a/c.ts (4); d/ (5) › z.ts (6); rows 10 high.
    fn rows() -> Vec<TreeRow> {
        vec![row(0, true), row(1, true), row(2, false), row(2, false), row(1, false), row(0, true), row(1, false)]
    }

    #[test]
    fn parent_folders_stay_on_top() {
        let r = rows();
        let pinned = |y: f32, max: usize| sticky_dirs(&r, y, 10., max);
        assert_eq!(pinned(0., 9), (vec![], 0.), "nothing scrolled under the top");
        assert_eq!(pinned(3., 9), (vec![0, 1], 0.), "folders pin as they go under");
        assert_eq!(pinned(25., 9), (vec![0, 1], -5.), "a/c.ts pushes b/ up");
        assert_eq!(pinned(32., 9), (vec![0], 0.));
        assert_eq!(pinned(45., 9), (vec![0], -5.), "d/ pushes a/ up");
        assert_eq!(pinned(52., 9), (vec![5], 0.));
        assert_eq!(pinned(25., 1), (vec![0], 0.), "at most `max`");
        assert_eq!(sticky_dirs(&[], 0., 10., 9), (vec![], 0.));
        // A closed folder has nothing under it to pin it for.
        let mut closed = rows();
        closed[5].kind = TreeRowKind::Dir { path: String::new(), open: false };
        closed.truncate(6);
        assert_eq!(sticky_dirs(&closed, 52., 10., 9), (vec![], 0.));
    }
}

//! Side panel: the shared search field, the file tree and grouped search results.

use crate::diff_pane::{counts, eid, tag};
use crate::commits_view::Panel;
use crate::file_filter::SearchMode;
use crate::review::{Review, app_icon};
use crate::ui::TipExt;
use crate::review::MenuTarget;
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::model::LineKind;
use dv_core::search::SearchResult;
use dv_core::tree::TreeRowKind;
use gpui::{
    AnyElement, ClickEvent, Focusable, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, StyledText, Styled, TextRun, Window, div, font, prelude::FluentBuilder, px,
};
use gpui_component::input::Input;
use gpui_component::{Icon, IconName};

const H_TREE: f32 = 24.;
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
/// [`EXCERPT_BYTES`] long; and its runs, (bytes, hit).
fn excerpt_text(text: &str, hits: &[dv_core::Match], at: &dv_core::Match) -> (String, Vec<(usize, bool)>) {
    let lead = text.len() - text.trim_start().len();
    let at_start = (at.start as usize).clamp(lead, text.len());
    let start = text[lead..at_start].char_indices().rev().nth(EXCERPT_BEFORE - 1).map_or(lead, |(i, _)| lead + i);
    let prefix = if start > lead { "…" } else { "" };
    let mut end = (start + EXCERPT_BYTES).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // Tabs only occur in the leading whitespace we cut, or are 1:1 replaced.
    let shown = format!("{prefix}{}", text[start..end].replace('\t', " "));
    // Where `text`'s byte `b` is in `shown`.
    let to_shown = |b: usize| (b.clamp(start, end) - start + prefix.len()).min(shown.len());
    let mut runs: Vec<(usize, bool)> = Vec::new();
    let mut pos = 0usize;
    for hm in hits {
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

/// A folder's row in the tree: chevron, name, counts.
fn dir_row(id: gpui::ElementId, r: &dv_core::tree::TreeRow, open: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(8. + r.depth as f32 * 14.))
        .pr(px(8.))
        .glass_row(false)
        .text_size(tx(12.5))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_color(c(FG_FOLDER))
        .child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(12.)).text_color(c(FG_DIM)))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(r.label.clone()))
        .child(counts(r.additions, r.deletions, 10.5))
}

pub fn tree_layout(n: usize) -> Layout {
    Layout::new(std::iter::repeat_n(ux(H_TREE), n))
}

pub fn results_layout(r: &SearchResult) -> Layout {
    Layout::new(r.files.iter().flat_map(|f| std::iter::once(ux(H_RESULT_FILE)).chain(std::iter::repeat_n(ux(H_RESULT_HIT), f.count as usize))))
}

fn toggle(id: &'static str, label: &'static str, on: bool, mono: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(26.))
        .h(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(tx(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .when(mono, |d| d.font_family(MONO_FONT))
        .bg(if on { ca(ACTIVE_SCOPE) } else { ca(CLEAR) })
        .text_color(c(if on { FG_ACTIVE } else { FG_DIM }))
        .cursor_pointer()
        .hover(|s| s.bg(ca(HOVER_STRONG)))
        .child(label)
}

fn nav_button(id: &'static str, icon: IconName) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .w(px(24.))
        .h(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .glass_button()
        .text_color(c(FG))
        .cursor_pointer()
        .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
        .child(Icon::new(icon).size(px(13.)))
}

impl Review {
    /// `shows`: how far what the diff brought has faded in.
    pub fn render_side_panel(&mut self, shows: f32, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // While filtering, the tree shows what the filter keeps (search results wait).
        let has_query = self.showing_results();
        let commits = self.panel == Panel::Commits;
        let comments = self.panel == Panel::Comments;
        let list = match (has_query, commits) {
            _ if comments => self.render_comments(cx),
            (true, true) if self.searching_all_commits() => self.render_all_hits(cx),
            (true, _) => self.render_results(window, cx),
            (false, true) => self.render_commits(cx),
            (false, false) => self.render_tree(window, cx),
        };
        let totals = self.doc.as_ref().filter(|_| !has_query && !commits && !comments).map(|doc| {
            let (shown, all) = (doc.order.len(), doc.diff.files.len());
            let (adds, dels) = if shown == all {
                (doc.diff.additions(), doc.diff.deletions())
            } else {
                doc.order.iter().map(|&f| &doc.diff.files[f as usize]).fold((0, 0), |(a, d), f| (a + f.additions as u64, d + f.deletions as u64))
            };
            let n = |v: usize| dv_core::doc::fmt_thousands(v as u64);
            div()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .px(px(16.))
                .pt(px(2.))
                .pb(px(8.))
                .text_size(tx(12.))
                .text_color(c(FG_FAINT))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(n(shown)))
                        .when(shown != all, |d| d.child(format!("of {}", n(all))))
                        .child("files"),
                )
                .child(counts(adds, dels, 11.5))
        });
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
            .child(self.render_panel_tabs(cx))
            .children((!comments).then(|| self.render_search_block(window, cx)))
            .child(div().flex_1().min_h_0().flex().flex_col().opacity(shows).children(totals).child(list))
            .child(crate::ui::resize_handle(crate::ui::Edge::SidePanel)))
    }

    fn render_search_block(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let files = self.search_mode == SearchMode::Files;
        let input = if files { &self.filter_input } else { &self.search_input };
        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        let has_query = !self.query.is_empty();
        let has_text = if files { !self.filter_text.is_empty() } else { has_query };
        let o = self.search_opts;
        let mode_button = div()
            .id("search-mode")
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .text_color(c(if files { ICON_ACTIVE } else { FG_DIM }))
            .cursor_pointer()
            .hover(|s| s.bg(ca(HOVER_STRONG)))
            .child(if files { app_icon("funnel") } else { Icon::new(IconName::Search) }.size(px(14.)))
            .tip_keys(if files { "Search all files" } else { "Filter files" }, if files { Some("⇧⌘F") } else { None })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let next = if files { SearchMode::Content } else { SearchMode::Files };
                this.set_search_mode(next, window, cx);
            }));
        let field = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(30.))
            .pl(px(3.))
            .pr(px(4.))
            .glass_field(focused)
            .child(mode_button)
            .child(div().flex_1().min_w_0().child(Input::new(input).appearance(false).font_family(MONO_FONT).text_size(tx(12.))))
            .when(has_text && files, |d| {
                d.child(
                    div()
                        .id("clear-filter")
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_color(c(FG_DIM))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER_STRONG)))
                        .child(Icon::new(IconName::Close).size(px(12.)))
                        .tip("Clear")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_filter(window, cx))),
                )
            })
            .when(has_text && !files, |d| {
                d.child(
                    div()
                        .id("clear-search")
                        .debug_selector(|| "clear-search".into())
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_color(c(FG_DIM))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER_STRONG)))
                        .child(Icon::new(IconName::Close).size(px(12.)))
                        .tip("Clear")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_search(window, cx))),
                )
            })
            .when(!files, |d| d.child(
                toggle("match-case", "Aa", o.case_sensitive, false).tip("Match case")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.case_sensitive = !o.case_sensitive, cx))),
            )
            .child(
                toggle("regex", ".*", o.regex, true).tip("Regular expression")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.regex = !o.regex, cx))),
            ));
        // An active filter stays in sight while searching content.
        let filter_chip = (!files && !self.filter.is_empty()).then(|| {
            div()
                .id("filter-chip")
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(24.))
                .pl(px(8.))
                .pr(px(2.))
                .rounded_full()
                .bg(ca(ACTIVE_CHIP))
                .text_size(tx(11.5))
                .text_color(c(FG_ACTIVE))
                .cursor_pointer()
                .child(app_icon("funnel").size(px(12.)).flex_none())
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().font_family(MONO_FONT).child(self.filter_text.clone()))
                .child(
                    div()
                        .id("filter-chip-clear")
                        .size(px(20.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .hover(|s| s.bg(ca(HOVER_STRONG)))
                        .child(Icon::new(IconName::Close).size(px(11.)))
                        .tip("Clear filter")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.clear_filter(window, cx);
                        })),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.set_search_mode(SearchMode::Files, window, cx)))
        });

        let all_commits = self.searching_all_commits();
        let summary: SharedString = if let Some(s) = self.all_hits_summary().filter(|_| all_commits && !self.search_error) {
            s
        } else if all_commits && !self.search_error {
            "…".into()
        } else {
            self.results_summary()
        };
        let scope = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .h(px(22.))
                .min_w(px(30.))
                .px(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .border_1()
                .border_color(ca(if on { ACTIVE_BORDER } else { GLASS_BUTTON_EDGE }))
                .bg(if on { ca(ACTIVE_SCOPE) } else { ca(CLEAR) })
                .text_color(c(if on { FG_ACTIVE } else { FG_FAINT }))
                .font_family(MONO_FONT)
                .text_size(tx(11.))
                .cursor_pointer()
                .child(label)
        };
        let controls = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(tx(12.))
            .text_color(c(FG_FAINT))
            .child(scope("scope-add", "+", o.added).tip("Added lines").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.added = !o.added, cx))))
            .child(scope("scope-del", "−", o.removed).tip("Removed lines").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.removed = !o.removed, cx))))
            .child(scope("scope-ctx", "·", o.context).tip("Context lines").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_opt(|o| o.context = !o.context, cx))))
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_right().pr(px(4.)).whitespace_nowrap().child(summary))
            .child(nav_button("prev-match", IconName::ChevronUp).tip_keys("Previous match", Some("⇧↩")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_match(false, window, cx))))
            .child(nav_button("next-match", IconName::ChevronDown).tip_keys("Next match", Some("↩")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_match(true, window, cx))));
        let scope = self.render_commit_scope(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(10.))
            .pt(px(10.))
            .pb(px(8.))
            .child(field)
            .children(filter_chip)
            .children(scope)
            .when(has_query && !files, |d| d.child(controls))
    }

    /// Visible part of a side list.
    pub(crate) fn side_list(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement, cx: &Context<Self>) -> gpui::Div {
        self.side_list_with(layout, rows, None, cx)
    }

    /// Where a side list is scrolled to.
    fn side_y(&self, layout: &Layout) -> f32 {
        crate::vlist::scroll_top(f32::from(self.side_scroll.offset().y), layout.total() + 10., f32::from(self.side_scroll.bounds().size.height))
    }

    /// Visible part of a side list, with `overlay` (and its height) over its top: rows start
    /// under it.
    fn side_list_with(&self, layout: &Layout, rows: impl Fn(usize) -> AnyElement, overlay: Option<(AnyElement, f32)>, cx: &Context<Self>) -> gpui::Div {
        let content = layout.total() + 10.;
        let y = crate::vlist::scroll_top(f32::from(self.side_scroll.offset().y), content, f32::from(self.side_scroll.bounds().size.height));
        let h = f32::from(self.side_scroll.bounds().size.height).max(600.);
        let clip = y + overlay.as_ref().map_or(0., |o| o.1);
        let children: Vec<AnyElement> = layout
            .visible(y, h, 4)
            .map(|ix| div().absolute().top(px(layout.top(ix) - clip)).left_0().right_0().h(px(layout.height(ix))).child(rows(ix)).into_any_element())
            .collect();
        div().relative().flex_1().min_h_0().flex().flex_col().child(
            div()
                .id("side-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.side_scroll)
                .px(px(6.))
                .child(
                    crate::smooth::content(div(), cx, |r| Some(&mut r.side_wheel_input))
                        .relative()
                        .w_full()
                        .h(px(layout.total() + 10.))
                        .child(div().absolute().top(px(clip)).left_0().right_0().h(px((y + h - clip).max(0.))).overflow_hidden().children(children)),
                ),
        )
        .children(overlay.map(|o| o.0))
        .child(crate::ui::scrollbar("side-scrollbar", &self.side_scroll))
    }

    /// The folders of the rows at the top of the tree, pinned over it; a click scrolls back
    /// to the folder.
    fn render_pinned_dirs(&self, cx: &mut Context<Self>) -> Option<(AnyElement, f32)> {
        let h = ux(H_TREE);
        let view = f32::from(self.side_scroll.bounds().size.height);
        let max = ((view * 0.4) / h).floor().max(1.) as usize;
        let (pinned, push) = sticky_dirs(&self.tree_rows, self.side_y(&self.tree_layout), h, max);
        if pinned.is_empty() {
            return None;
        }
        let n = pinned.len();
        let rows: Vec<AnyElement> = pinned
            .iter()
            .enumerate()
            .map(|(k, &ix)| {
                let r = &self.tree_rows[ix];
                let TreeRowKind::Dir { path, open } = &r.kind else { return div().into_any_element() };
                // Pushed up, the innermost slides under its parent: clipped there.
                let push = if k == n - 1 { push } else { 0. };
                let row = dir_row(eid("tree-pinned", ix), r, *open)
                    .hover(|s| s.bg(ca(HOVER)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        // The folder's own row where its pinned copy was: its first rows below.
                        this.side_scroll.set_offset(gpui::point(px(0.), px(-(ix as f32 - k as f32) * h)));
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
                .left(px(6.))
                .right(px(6.))
                .h(px(pinned_h))
                .border_b_1()
                .border_color(ca(HAIRLINE))
                .block_mouse_except_scroll()
                .children(rows)
                .into_any_element(),
            pinned_h,
        ))
    }

    fn render_tree(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pinned = self.render_pinned_dirs(cx);
        let Some(doc) = &self.doc else { return div().into_any_element() };
        let current = self.current_file();
        let rows = |ix: usize| -> AnyElement {
            let r = &self.tree_rows[ix];
            let pad = 8. + r.depth as f32 * 14.;
            let base = div()
                .id(eid("tree", ix))
                .size_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(pad))
                .pr(px(8.))
                .glass_row(false)
                .text_size(tx(12.5))
                .whitespace_nowrap()
                .cursor_pointer();
            let target = match &r.kind {
                TreeRowKind::Dir { path, .. } => MenuTarget::Dir { path: path.to_string() },
                TreeRowKind::File { file } => MenuTarget::File { path: doc.diff.files[*file].path().to_owned(), file: *file, line: None },
            };
            let el = match &r.kind {
                TreeRowKind::Dir { path, open } => {
                    let path = path.clone();
                    dir_row(eid("tree", ix), r, *open)
                        .hover(|s| s.bg(ca(HOVER)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_dir(&path, cx)))
                        .into_any_element()
                }
                TreeRowKind::File { file } => {
                    let file = *file;
                    let f = &doc.diff.files[file];
                    let generated = doc.cards[file].is_some_and(|c| c.is_generated());
                    base.relative()
                        .text_color(c(FG))
                        .when(current == Some(file), |d| d.glass_row(true))
                        .when(current != Some(file), |d| d.hover(|s| s.bg(ca(HOVER))))
                        .child(crate::file_mark::edge_bar(f.status, 5., 2.5))
                        .child(crate::file_mark::letter(f.status))
                        .child(crate::file_mark::glyph(f.path()))
                        .child(crate::file_mark::name(r.label.clone(), f.status).flex_1().min_w_0().overflow_hidden().text_ellipsis())
                        .when(generated, |d| d.child(tag("generated", FG_FAINT, c(TAG_BORDER))))
                        .children(self.comments.open_in.get(&file).map(|&n| crate::comments_panel::comment_count(n)))
                        .child(counts(r.additions, r.deletions, 10.5))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_file(file, cx)))
                        .into_any_element()
                }
            };
            crate::menus::menu_row(el, target, cx)
        };
        self.with_list_menu(self.side_list_with(&self.tree_layout, rows, pinned, cx), cx).into_any_element()
    }

    fn render_results(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = &self.doc else { return div().into_any_element() };
        if self.search.matches.is_empty() {
            return div().p(px(10.)).text_size(tx(12.5)).text_color(c(FG_FAINT)).child("No matches.").into_any_element();
        }
        let mono = font(MONO_FONT);
        let row_el = |ix: usize| -> AnyElement {
            let slot = self.result_headers.partition_point(|&h| (h as usize) <= ix) - 1;
            let fm = self.search.files[slot];
            let header = self.result_headers[slot] as usize;
            let file = fm.file as usize;
            if ix == header {
                let f = &doc.diff.files[file];
                let path = f.path();
                let (dir, name) = match path.rfind('/') {
                    Some(i) => (&path[..i], &path[i + 1..]),
                    None => ("", path),
                };
                return div()
                    .pt(px(4.))
                    .size_full()
                    .child(
                        div()
                            .id(eid("result-file", ix))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .text_size(tx(12.))
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(HOVER)))
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(tx(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(status_color(f.status)))
                                    .child(f.status.letter().to_string()),
                            )
                            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(11.)).text_color(c(FG_DIM)).child(dir.to_owned()))
                            .child(div().text_size(tx(11.)).text_color(c(FG_HIT_COUNT)).child(fm.count.to_string()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_file(file, cx))),
                    )
                    .into_any_element();
            }
            let mi = fm.start as usize + (ix - header - 1);
            let m = self.search.matches[mi];
            let line = &doc.diff.lines[m.line as usize];
            let colors = line_colors(line.kind);
            let no = if line.kind == LineKind::Removed { line.old_no } else { line.new_no };
            let (shown, runs) = excerpt(doc.diff.line_text(line), self.search.for_line(m.line), &m, &mono);
            let selected = self.current_match == Some(mi);
            div()
                .id(eid("result-hit", ix))
                .size_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(10.))
                .pr(px(8.))
                .rounded(px(5.))
                .font_family(MONO_FONT)
                .text_size(tx(11.5))
                .whitespace_nowrap()
                .overflow_hidden()
                .cursor_pointer()
                .when(selected, |d| d.glass_row(true))
                .when(!selected, |d| d.hover(|s| s.bg(ca(HOVER))))
                .child(div().w(px(26.)).flex_none().text_right().text_color(c(FG_LINE_NO)).child(no.to_string()))
                .child(div().w(px(10.)).flex_none().text_color(c(colors.sign_color)).child(colors.sign))
                .child(div().min_w_0().overflow_hidden().child(StyledText::new(SharedString::from(shown)).with_runs(runs)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_match(mi, cx)))
                .into_any_element()
        };
        let rows = |ix: usize| -> AnyElement {
            let slot = self.result_headers.partition_point(|&h| (h as usize) <= ix) - 1;
            let file = self.search.files[slot].file as usize;
            let target = MenuTarget::File { path: doc.diff.files[file].path().to_owned(), file, line: None };
            crate::menus::menu_row(row_el(ix), target, cx)
        };
        self.with_list_menu(self.side_list(&self.results_layout, rows, cx), cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(start: usize, end: usize) -> dv_core::Match {
        dv_core::Match { line: 0, start: start as u32, end: end as u32 }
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
        TreeRow { depth, label: String::new(), kind, additions: 0, deletions: 0, file_count: 0 }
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

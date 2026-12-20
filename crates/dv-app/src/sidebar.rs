//! Workspace sidebar (⌘0): repositories and their worktrees and branches.

use crate::assets::icon;
use crate::diff_pane::eid;
use crate::review::app_icon;
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::{Edge, TipExt, panels, resize_handle};
use crate::vlist::Layout;
use crate::workspace::{Feature, RepoEntry, Workspace, display_path};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};

/// A repository's row, and the space over it.
const REPO_H: f32 = 30.;
const REPO_GAP: f32 = 4.;
/// Over and under a branch's name (and its worktree's path).
const FEATURE_PAD: f32 = 5.;
/// Between a branch's name and its worktree's path.
const FEATURE_GAP: f32 = 1.;
/// Under the last row.
const LIST_FOOT: f32 = 8.;

/// A row of the list: a repository (with how many it lists), or one of its branches and worktrees
/// (with its place among them).
enum Row {
    Repo(usize, usize),
    Feature(Box<Feature>, usize),
}

/// The rows, and where they are at the sizes they were laid out for.
struct Listed {
    rows: Vec<Row>,
    layout: Layout,
    metrics: Metrics,
}

pub struct Sidebar {
    workspace: WeakEntity<Workspace>,
    pub(crate) scroll: ScrollHandle,
    wheel_input: crate::smooth::Smooth,
    /// Until the workspace changes.
    listed: Option<Listed>,
    _follows: Option<Subscription>,
    #[cfg(feature = "dev-tools")]
    pub renders: usize,
}

impl Sidebar {
    pub fn new(workspace: WeakEntity<Workspace>) -> Sidebar {
        Sidebar {
            workspace,
            scroll: ScrollHandle::new(),
            wheel_input: Default::default(),
            listed: None,
            _follows: None,
            #[cfg(feature = "dev-tools")]
            renders: 0,
        }
    }

    /// Draws again when the workspace changes, and not with every frame of what is beside it.
    pub fn follow(&mut self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        self._follows = Some(cx.observe(workspace, |this, _, cx| {
            this.listed = None;
            cx.notify();
        }));
    }

    fn list(&mut self, ws: &Workspace) {
        if self.listed.as_ref().is_some_and(|l| l.metrics == metrics()) {
            return;
        }
        let mut rows = Vec::new();
        for (ri, repo) in ws.repos.iter().enumerate() {
            let features = repo.features(ri);
            rows.push(Row::Repo(ri, features.len()));
            if !repo.collapsed {
                rows.extend(features.into_iter().enumerate().map(|(fi, f)| Row::Feature(Box::new(f), fi)));
            }
        }
        let layout = Layout::new(rows.iter().map(|r| match r {
            Row::Repo(..) => REPO_GAP + REPO_H,
            Row::Feature(f, _) => feature_h(f.worktree.is_some()),
        }));
        self.listed = Some(Listed { rows, layout, metrics: metrics() });
    }
}

/// Height of a branch's row: its name, and under it its worktree's path.
fn feature_h(path: bool) -> f32 {
    // As high as GPUI makes a line of text.
    let line = |size: f32| f32::from(tx(size)) * std::f32::consts::GOLDEN_RATIO;
    2. * FEATURE_PAD + line(12.5) + if path { FEATURE_GAP + line(11.) } else { 0. }
}

fn header_button(id: &'static str, icon: Icon) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_color(c(FG_MUTED))
        .cursor_pointer()
        .hover(|s| s.bg(ca(HOVER_STRONG)))
        .child(icon.size(px(15.)))
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "dev-tools")]
        {
            self.renders += 1;
        }
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        let Some(ws) = self.workspace.upgrade() else { return div().into_any_element() };
        let p = panels(cx);
        let ws = ws.read(cx);
        if !p.sidebar_open {
            return div().into_any_element();
        }
        let workspace = self.workspace.clone();
        self.list(ws);
        let listed = self.listed.as_ref().expect("just listed");
        // Only the rows in view are drawn.
        let total = listed.layout.total() + LIST_FOOT;
        let view = f32::from(self.scroll.bounds().size.height);
        let y = crate::vlist::scroll_top(f32::from(self.scroll.offset().y), total, view);
        let h = view.max(600.);
        let rows: Vec<AnyElement> = listed.layout.visible(y, h, 4).map(|ix| {
            let (top, high) = (listed.layout.top(ix) - y, listed.layout.height(ix));
            let slot = |gap: f32| div().absolute().top(px(top + gap)).left_0().right_0().h(px(high - gap));
            match &listed.rows[ix] {
                &Row::Repo(ri, count) => match ws.repos.get(ri) {
                    Some(repo) => slot(REPO_GAP).child(repo_row(&workspace, ri, repo, count)).into_any_element(),
                    None => div().into_any_element(),
                },
                Row::Feature(f, fi) => slot(0.).child(feature_row(&workspace, ws, f, *fi)).into_any_element(),
            }
        }).collect();
        let list = crate::smooth::content(div(), cx, |s| Some(&mut s.wheel_input))
            .relative()
            .w_full()
            .h(px(total))
            .child(div().absolute().top(px(y)).left(px(8.)).right(px(8.)).h(px(h)).overflow_hidden().children(rows));
        let w_switch = workspace.clone();
        let w_add = workspace.clone();
        // Laid out as a view of its own, at the size it is given (see `embed`).
        div().size_full().flex().child(glass::panel(div()
            .relative()
            .w(px(p.sidebar_w - glass::GAP))
            .ml(px(glass::GAP))
            .mt(px(glass::GAP))
            .mb(px(PANEL_FOOT))
            .flex_none()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .h(px(38.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .pl(px(16.))
                    .pr(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(tx(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(FG_DIM))
                            .child("WORKSPACE"),
                    )
                    .child(header_button("ws-switch", Icon::new(IconName::Search)).tip_keys("Open branch or worktree", Some("⌘K")).on_click(move |_: &ClickEvent, window, cx| {
                        w_switch.update(cx, |ws, cx| ws.open_switcher(false, window, cx)).ok();
                    }))
                    .child(header_button("ws-add", Icon::new(IconName::Plus)).tip_keys("Add repository", Some("⌘O")).on_click(move |_: &ClickEvent, window, cx| {
                        w_add.update(cx, |ws, cx| ws.prompt_add_repo(window, cx)).ok();
                    })),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(div().id("ws-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(list))
                    .child(crate::ui::scrollbar("ws-scrollbar", &self.scroll)),
            )
            .child(resize_handle(Edge::Sidebar)))).into_any_element()
    }
}

/// The sidebar beside what the window shows: drawn again only when it changes itself, not with
/// every frame of the diff.
pub fn embed(view: gpui::AnyView, cx: &gpui::App) -> impl IntoElement {
    let p = panels(cx);
    let w = if p.sidebar_open { p.sidebar_w } else { 0. };
    view.cached(gpui::StyleRefinement::default().w(px(w)).h_full().flex_none())
}

/// A repository's row: folds it, or takes it out of the workspace.
fn repo_row(workspace: &WeakEntity<Workspace>, ri: usize, repo: &RepoEntry, count: usize) -> gpui::Stateful<gpui::Div> {
    let open = !repo.collapsed;
    let w = workspace.clone();
    let w_remove = workspace.clone();
    let group: gpui::SharedString = format!("repo-row-{ri}").into();
    div()
        .id(eid("repo", ri))
        .debug_selector(move || format!("repo-row-{ri}"))
        .group(group.clone())
        .relative()
        .flex()
        .items_center()
        .gap(px(7.))
        .h(px(REPO_H))
        .px(px(8.))
        .glass_row(false)
        .text_size(tx(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.bg(ca(HOVER_FAINT)))
        .child(
            Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight })
                .size(px(12.))
                .text_color(c(FG_DIM)),
        )
        .child(div().size(px(8.)).flex_none().rounded(px(4.)).bg(c(repo_display(repo.color))))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(repo.name.clone()))
        .child(
            div()
                .id(eid("repo-count", ri))
                .text_size(tx(11.))
                .font_weight(FontWeight::NORMAL)
                .text_color(c(if repo.error.is_some() { FG_DEL } else { FG_DIM }))
                .group_hover(group.clone(), |s| s.opacity(0.))
                .when_some(repo.error.clone(), |d, e| d.tip(e))
                .child(if repo.error.is_some() { "error".to_owned() } else if repo.info.is_some() { count.to_string() } else { "…".to_owned() }),
        )
        // Shown on hover in place of the count, so nothing moves.
        .child(
            div()
                .id(eid("repo-remove", ri))
                .absolute()
                .right(px(4.))
                .top(px(5.))
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_color(c(FG_MUTED))
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.))
                .hover(|s| s.bg(ca(PRESSED)))
                .child(Icon::new(IconName::Close).size(px(12.)))
                .tip("Remove from workspace")
                .on_click(move |_: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    w_remove.update(cx, |ws, cx| ws.remove_repo(ri, cx)).ok();
                }),
        )
        .on_click(move |_: &ClickEvent, _, cx| {
            w.update(cx, |ws, cx| ws.toggle_repo(ri, cx)).ok();
        })
}

/// A branch or worktree: opens it.
fn feature_row(workspace: &WeakEntity<Workspace>, ws: &Workspace, f: &Feature, fi: usize) -> gpui::Stateful<gpui::Div> {
    let ri = f.repo;
    let on = ws.active_key.as_ref() == Some(&f.key);
    let ab = f.ahead_behind();
    let path = f.worktree.as_ref().map(|p| display_path(p));
    let is_base = ws.repos.get(ri).and_then(|r| r.info.as_ref()).and_then(|i| i.base.as_deref()) == Some(f.branch.as_str());
    let w = workspace.clone();
    let feature = f.clone();
    div()
        .id(eid("feature", ri * 100_000 + fi))
        .debug_selector(move || format!("feature-{ri}-{fi}"))
        .flex()
        .flex_col()
        .gap(px(FEATURE_GAP))
        .size_full()
        .pl(px(26.))
        .pr(px(8.))
        .py(px(FEATURE_PAD))
        .glass_row(on)
        .cursor_pointer()
        .when(!on, |d| d.hover(|s| s.bg(ca(HOVER_FAINT))))
        .child(
            div()
                .debug_selector(move || format!("feature-name-{ri}-{fi}"))
                .flex()
                .items_center()
                .gap(px(7.))
                .w_full()
                .text_size(tx(12.5))
                .child(if f.worktree.is_some() {
                    app_icon("folder-git-2").size(px(14.)).text_color(c(WORKTREE_ICON))
                } else {
                    Icon::empty().path(icon("git-branch")).size(px(14.)).text_color(c(BRANCH_ICON))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(c(if is_base { FG_MUTED } else { FG }))
                        .child(f.label()),
                )
                .when(f.dirty > 0, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(3.))
                            .text_size(tx(11.))
                            .text_color(c(FG_HIT_COUNT))
                            .child(div().size(px(6.)).rounded(px(3.)).bg(c(WIP)))
                            .child(f.dirty.to_string()),
                    )
                })
                .when(!ab.is_empty(), |d| {
                    d.child(div().flex_none().font_family(MONO_FONT).text_size(tx(10.5)).text_color(c(FG_DIM)).child(ab))
                }),
        )
        .when_some(path, |d, p| {
            d.child(
                div()
                    .debug_selector(move || format!("feature-path-{ri}-{fi}"))
                    .w_full()
                    .pl(px(21.))
                    .text_size(tx(11.))
                    .text_color(c(if on { FG_ACTIVE } else { FG_DIM }))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(p),
            )
        })
        .on_click(move |ev: &ClickEvent, window, cx| {
            let new_tab = ev.modifiers().platform;
            w.update(cx, |ws, cx| ws.open_feature(&feature, new_tab, window, cx)).ok();
        })
}

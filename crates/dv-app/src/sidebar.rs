//! Workspace sidebar (⌘0): repositories and their worktrees and branches.

use crate::assets::icon;
use crate::diff_pane::eid;
use crate::review::app_icon;
use crate::theme::*;
use crate::workspace::{Workspace, display_path};
use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::scroll::ScrollableElement;
use gpui_component::{Icon, IconName};

pub const SIDEBAR_W: f32 = 256.;

pub struct Sidebar {
    workspace: WeakEntity<Workspace>,
    scroll: ScrollHandle,
}

impl Sidebar {
    pub fn new(workspace: WeakEntity<Workspace>) -> Sidebar {
        Sidebar { workspace, scroll: ScrollHandle::new() }
    }
}

fn header_button(id: &'static str, icon: Icon) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_color(c(FG_MUTED))
        .cursor_pointer()
        .hover(|s| s.bg(ca(0xffffff14)))
        .child(icon.size(px(15.)))
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(ws) = self.workspace.upgrade() else { return div() };
        let ws = ws.read(cx);
        if !ws.sidebar_open {
            return div();
        }
        let workspace = self.workspace.clone();
        let mut list = div().flex().flex_col().px(px(8.)).pb(px(8.));
        for (ri, repo) in ws.repos.iter().enumerate() {
            let features = repo.features(ri);
            let open = !repo.collapsed;
            let w = workspace.clone();
            let w_remove = workspace.clone();
            let group: gpui::SharedString = format!("repo-row-{ri}").into();
            list = list.child(
                div()
                    .id(eid("repo", ri))
                    .group(group.clone())
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(px(30.))
                    .mt(px(4.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(0xffffff0a)))
                    .child(
                        Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight })
                            .size(px(12.))
                            .text_color(c(FG_DIM)),
                    )
                    .child(div().size(px(8.)).flex_none().rounded(px(4.)).bg(c(repo.color)))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(repo.name.clone()))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(c(if repo.error.is_some() { FG_DEL } else { FG_DIM }))
                            .group_hover(group.clone(), |s| s.opacity(0.))
                            .child(if repo.error.is_some() { "error".to_owned() } else if repo.info.is_some() { features.len().to_string() } else { "…".to_owned() }),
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
                            .rounded(px(5.))
                            .text_color(c(FG_MUTED))
                            .opacity(0.)
                            .group_hover(group, |s| s.opacity(1.))
                            .hover(|s| s.bg(ca(0xffffff1a)))
                            .child(Icon::new(IconName::Close).size(px(12.)))
                            .on_click(move |_: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                w_remove.update(cx, |ws, cx| ws.remove_repo(ri, cx)).ok();
                            }),
                    )
                    .on_click(move |_: &ClickEvent, _, cx| {
                        w.update(cx, |ws, cx| ws.toggle_repo(ri, cx)).ok();
                    }),
            );
            if !open {
                continue;
            }
            for (fi, f) in features.into_iter().enumerate() {
                let on = ws.active_key.as_ref() == Some(&f.key);
                let ab = f.ahead_behind();
                let path = f.worktree.as_ref().map(|p| display_path(p));
                let is_base = repo.info.as_ref().and_then(|i| i.base.as_deref()) == Some(f.branch.as_str());
                let w = workspace.clone();
                let feature = f.clone();
                list = list.child(
                    div()
                        .id(eid("feature", ri * 100_000 + fi))
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .w_full()
                        .pl(px(26.))
                        .pr(px(8.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(if on { ca(0x0a84ff4d) } else { ca(0) })
                        .cursor_pointer()
                        .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff0a))))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .w_full()
                                .text_size(px(12.5))
                                .child(if f.worktree.is_some() {
                                    app_icon("folder-git-2").size(px(14.)).text_color(c(0xd8b56a))
                                } else {
                                    Icon::empty().path(icon("git-branch")).size(px(14.)).text_color(c(0x9ab0c8))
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
                                            .text_size(px(11.))
                                            .text_color(c(FG_HIT_COUNT))
                                            .child(div().size(px(6.)).rounded(px(3.)).bg(c(WIP)))
                                            .child(f.dirty.to_string()),
                                    )
                                })
                                .when(!ab.is_empty(), |d| {
                                    d.child(div().flex_none().font_family(MONO_FONT).text_size(px(10.5)).text_color(c(FG_DIM)).child(ab))
                                }),
                        )
                        .when_some(path, |d, p| {
                            d.child(
                                div()
                                    .w_full()
                                    .pl(px(21.))
                                    .text_size(px(11.))
                                    .text_color(c(if on { 0xd3e4f7 } else { FG_DIM }))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(p),
                            )
                        })
                        .on_click(move |ev: &ClickEvent, window, cx| {
                            let new_tab = ev.modifiers().platform;
                            w.update(cx, |ws, cx| ws.open_feature(&feature, new_tab, window, cx)).ok();
                        }),
                );
            }
        }
        let w_switch = workspace.clone();
        let w_add = workspace.clone();
        div()
            .w(px(SIDEBAR_W))
            .flex_none()
            .flex()
            .flex_col()
            .min_h_0()
            .bg(c(0x262629))
            .border_r_1()
            .border_color(c(BORDER))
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
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(FG_DIM))
                            .child("WORKSPACE"),
                    )
                    .child(header_button("ws-switch", Icon::new(IconName::Search)).on_click(move |_: &ClickEvent, window, cx| {
                        w_switch.update(cx, |ws, cx| ws.open_switcher(false, window, cx)).ok();
                    }))
                    .child(header_button("ws-add", Icon::new(IconName::Plus)).on_click(move |_: &ClickEvent, window, cx| {
                        w_add.update(cx, |ws, cx| ws.prompt_add_repo(window, cx)).ok();
                    })),
            )
            .child(
                div()
                    .id("ws-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

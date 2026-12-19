//! ⌘K: switch to any branch or worktree of any repository in the workspace, or reopen a
//! recent comparison. ↵ opens in this tab, ⌘↵ in a new one.

use crate::actions::*;
use crate::assets::icon;
use crate::diff_pane::eid;
use crate::palette::{fuzzy_from, highlighted};
use crate::persist::Recent;
use crate::review::{app_icon, kbd};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::vlist::Layout;
use crate::workspace::{Feature, display_path};
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::Icon;

pub enum SwitchEntry {
    Feature { project: SharedString, current: bool, feature: Feature },
    Recent { color: u32, recent: Recent },
}

pub enum SwitcherEvent {
    Feature(Feature, bool),
    Recent(Recent, bool),
    Dismissed,
}

/// A visible row: an entry (with the matched character positions) or a section title.
enum Item {
    Title(&'static str),
    Entry(usize, Vec<usize>),
}

const ROW_H: f32 = 46.;
const RECENT_H: f32 = 34.;
const TITLE_H: f32 = 28.;

pub struct Switcher {
    pub input: Entity<InputState>,
    entries: Vec<SwitchEntry>,
    items: Vec<Item>,
    /// Index into `items` of the selected entry.
    selected: usize,
    new_tab: bool,
    done: bool,
    scroll: ScrollHandle,
    wheel_input: crate::smooth::Smooth,
    _subscription: Subscription,
}

impl EventEmitter<SwitcherEvent> for Switcher {}

impl Switcher {
    pub fn new(entries: Vec<SwitchEntry>, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) -> Switcher {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Project, branch or worktree"));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                this.refilter(&q);
                cx.notify();
            }
            InputEvent::PressEnter { secondary, .. } => this.confirm(*secondary, cx),
            _ => {}
        });
        let mut s = Switcher {
            input,
            entries,
            items: Vec::new(),
            selected: 0,
            new_tab,
            done: false,
            scroll: ScrollHandle::new(),
            wheel_input: Default::default(),
            _subscription: sub,
        };
        s.refilter("");
        s
    }

    pub fn refilter(&mut self, query: &str) {
        let q: Vec<char> = query.trim().to_lowercase().chars().collect();
        let mut features: Vec<(f32, usize, Vec<usize>)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            let SwitchEntry::Feature { project, feature, .. } = e else { continue };
            if q.is_empty() {
                features.push((0., i, Vec::new()));
                continue;
            }
            let label: Vec<char> = feature.label().to_lowercase().chars().collect();
            if let Some((score, hits)) = fuzzy_from(&q, &label, 0) {
                features.push((score, i, hits));
            } else {
                // "project branch" also finds a feature, without highlights.
                let both: Vec<char> = format!("{} {}", project, feature.label()).to_lowercase().chars().collect();
                if let Some((score, _)) = fuzzy_from(&q, &both, 0) {
                    features.push((score - 5., i, Vec::new()));
                }
            }
        }
        if !q.is_empty() {
            features.sort_by(|a, b| b.0.total_cmp(&a.0));
        }
        self.items.clear();
        self.items.push(Item::Title("BRANCHES AND WORKTREES"));
        self.items.extend(features.into_iter().map(|(_, i, hits)| Item::Entry(i, hits)));
        if q.is_empty() {
            let recents: Vec<usize> =
                self.entries.iter().enumerate().filter(|(_, e)| matches!(e, SwitchEntry::Recent { .. })).map(|(i, _)| i).collect();
            if !recents.is_empty() {
                self.items.push(Item::Title("RECENT COMPARISONS"));
                self.items.extend(recents.into_iter().map(|i| Item::Entry(i, Vec::new())));
            }
        }
        self.selected = self.items.iter().position(|i| matches!(i, Item::Entry(..))).unwrap_or(0);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
    }

    fn height(&self, item: &Item) -> f32 {
        match item {
            Item::Title(_) => ux(TITLE_H),
            Item::Entry(i, _) => match &self.entries[*i] {
                SwitchEntry::Feature { feature, .. } if feature.worktree.is_some() => ux(ROW_H),
                SwitchEntry::Feature { .. } => ux(RECENT_H),
                SwitchEntry::Recent { .. } => ux(RECENT_H),
            },
        }
    }

    fn confirm(&mut self, secondary: bool, cx: &mut Context<Self>) {
        self.pick(self.selected, secondary, cx);
    }

    fn pick(&mut self, item: usize, secondary: bool, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        let Some(Item::Entry(i, _)) = self.items.get(item) else { return };
        let new_tab = self.new_tab || secondary;
        self.done = true;
        match &self.entries[*i] {
            SwitchEntry::Feature { feature, .. } => cx.emit(SwitcherEvent::Feature(feature.clone(), new_tab)),
            SwitchEntry::Recent { recent, .. } => cx.emit(SwitcherEvent::Recent(recent.clone(), new_tab)),
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.done {
            self.done = true;
            cx.emit(SwitcherEvent::Dismissed);
        }
    }

    fn move_selection(&mut self, delta: isize, layout: &Layout, cx: &mut Context<Self>) {
        let entries: Vec<usize> =
            self.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Entry(..))).map(|(ix, _)| ix).collect();
        let Some(pos) = entries.iter().position(|&ix| ix == self.selected) else { return };
        let next = (pos as isize + delta).clamp(0, entries.len() as isize - 1) as usize;
        self.selected = entries[next];
        // Keep the selection in view.
        let top = layout.top(self.selected);
        let bottom = top + layout.height(self.selected);
        let y = f32::from(-self.scroll.offset().y);
        let h = f32::from(self.scroll.bounds().size.height);
        if top < y {
            self.scroll.set_offset(gpui::point(px(0.), px(-top)));
        } else if h > 0. && bottom > y + h {
            self.scroll.set_offset(gpui::point(px(0.), px(h - bottom)));
        }
        cx.notify();
    }

    fn layout(&self) -> Layout {
        Layout::new(self.items.iter().map(|i| self.height(i)))
    }

    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let entry = match &self.items[ix] {
            Item::Title(t) => {
                return div()
                    .h_full()
                    .px(px(10.))
                    .pt(px(10.))
                    .text_size(tx(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG_DIM))
                    .child(*t)
                    .into_any_element();
            }
            Item::Entry(i, hits) => (*i, hits),
        };
        let (i, hits) = entry;
        let on = ix == self.selected;
        let row = div()
            .id(eid("switch", ix))
            .h_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .glass_row(on)
            .cursor_pointer()
            .when(!on, |d| d.hover(|s| s.bg(ca(HOVER_FAINT))))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.pick(ix, ev.modifiers().platform, cx)));
        match &self.entries[i] {
            SwitchEntry::Feature { project, current, feature, .. } => {
                let label = feature.label();
                let sub = feature.worktree.as_ref().map(|p| {
                    let mut s = display_path(p);
                    if feature.main_worktree {
                        s.push_str(" (main worktree)");
                    }
                    s
                });
                let ab = feature.ahead_behind();
                row.child(if feature.worktree.is_some() {
                    app_icon("folder-git-2").size(px(16.)).text_color(c(WORKTREE_ICON))
                } else {
                    Icon::empty().path(icon("git-branch")).size(px(16.)).text_color(c(BRANCH_ICON))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .text_size(tx(13.))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(div().flex_none().text_color(c(FG_FAINT)).child(format!("{project} › ")))
                                .child(highlighted(&label, hits, c(FG), c(ICON_ACTIVE), true)),
                        )
                        .when_some(sub, |d, s| {
                            d.child(
                                div()
                                    .text_size(tx(11.5))
                                    .text_color(c(FG_FAINT))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(s),
                            )
                        }),
                )
                .when(feature.dirty > 0, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(4.))
                            .text_size(tx(11.5))
                            .text_color(c(FG_HIT_COUNT))
                            .child(div().size(px(6.)).rounded(px(3.)).bg(c(WIP)))
                            .child(feature.dirty.to_string()),
                    )
                })
                .when(!ab.is_empty(), |d| d.child(div().flex_none().font_family(MONO_FONT).text_size(tx(11.)).text_color(c(FG_FAINT)).child(ab)))
                .when(*current, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(ca(ACTIVE_BORDER))
                            .text_size(tx(10.5))
                            .text_color(c(FG_ACTIVE))
                            .child("current tab"),
                    )
                })
                .into_any_element()
            }
            SwitchEntry::Recent { color, recent, .. } => row
                .text_size(tx(12.5))
                .child(div().size(px(8.)).mx(px(4.)).flex_none().rounded(px(4.)).bg(c(repo_display(*color))))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(recent.label.clone()))
                .child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .rounded(px(4.))
                        .bg(c(MUTED_BG))
                        .text_size(tx(11.5))
                        .text_color(c(FG_RANGE))
                        .child(recent.preset.label()),
                )
                .child(div().w(px(76.)).flex_none().text_right().text_size(tx(11.5)).text_color(c(FG_FAINT)).child(ago_secs(recent.at)))
                .into_any_element(),
        }
    }
}

fn ago_secs(at: u64) -> String {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(at);
    crate::compare_bar::ago(t)
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        let layout = self.layout();
        let y = crate::vlist::scroll_top(f32::from(self.scroll.offset().y), layout.total(), f32::from(self.scroll.bounds().size.height));
        let h = f32::from(self.scroll.bounds().size.height).max(470.);
        let rows: Vec<AnyElement> = layout
            .visible(y, h, 4)
            .map(|ix| {
                div().absolute().top(px(layout.top(ix))).left_0().right_0().h(px(layout.height(ix))).child(self.render_item(ix, cx)).into_any_element()
            })
            .collect();
        let empty = !self.items.iter().any(|i| matches!(i, Item::Entry(i, _) if matches!(self.entries[*i], SwitchEntry::Feature { .. })));
        let list_h = layout.total().min(470.) + if empty { 40. } else { 0. };
        let hint = |k: &'static str, label: &'static str| div().flex().items_center().gap(px(5.)).child(kbd(k)).child(label);
        let up_layout = layout.clone();
        let down_layout = layout.clone();
        let panel = glass::popover(div()
            .id("switcher")
            .occlude()
            .mt(px(104.))
            .w(px(680.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .key_context(PALETTE)
            .on_action(cx.listener(move |this, _: &PaletteUp, _, cx| this.move_selection(-1, &up_layout, cx)))
            .on_action(cx.listener(move |this, _: &PaletteDown, _, cx| this.move_selection(1, &down_layout, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirm, _, cx| this.confirm(false, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirmNewTab, _, cx| this.confirm(true, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.dismiss(cx)))
            .child(
                div()
                    .h(px(50.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .border_b_1()
                    .border_color(ca(HAIRLINE))
                    .child(div().flex_1().child(Input::new(&self.input).appearance(false).text_size(tx(16.))))
                    .child(kbd("esc")),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .id("switcher-list")
                            .h(px(list_h))
                            .px(px(6.))
                            .py(px(6.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(crate::smooth::content(div(), cx, |v| Some(&mut v.wheel_input)).relative().w_full().h(px(layout.total())).children(rows))
                            .when(empty, |d| {
                                d.child(div().p(px(10.)).text_size(tx(12.5)).text_color(c(FG_FAINT)).child("No branch or worktree matches."))
                            })
                    )
                    .child(crate::ui::scrollbar("switcher-scrollbar", &self.scroll)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .px(px(16.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(ca(HAIRLINE))
                    .text_size(tx(11.5))
                    .text_color(c(FG_FAINT))
                    .child(hint("↵", if self.new_tab { "Open in a new tab" } else { "Open in this tab" }))
                    .when(!self.new_tab, |d| d.child(hint("⌘↵", "Open in a new tab"))),
            ));
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .child(
                div()
                    .id("switcher-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(ca(SCRIM))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.dismiss(cx))),
            )
            .child(panel)
    }
}

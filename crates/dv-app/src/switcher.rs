//! ⌘K: switch to any branch or worktree of any repository in the workspace, or reopen a
//! recent comparison. ↵ opens in this tab, ⌘↵ in a new one.

use crate::actions::*;
use crate::diff_pane::eid;
use crate::palette::{fuzzy_from, highlighted};
use crate::persist::Recent;
use crate::review::app_icon;
use crate::glass;
use crate::popup;
use crate::theme::*;
use crate::vlist::Layout;
use crate::workspace::{Feature, display_path};
use dv_core::Target;
use crate::ui::uncommitted;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, EventEmitter, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};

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
    Title(&'static str, usize),
    Entry(usize, Vec<usize>),
}

/// Of its list, at most.
const HEIGHT: f32 = 450.;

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
        if !features.is_empty() {
            self.items.push(Item::Title("Branches and worktrees", features.len()));
        }
        self.items.extend(features.into_iter().map(|(_, i, hits)| Item::Entry(i, hits)));
        if q.is_empty() {
            let recents: Vec<usize> =
                self.entries.iter().enumerate().filter(|(_, e)| matches!(e, SwitchEntry::Recent { .. })).map(|(i, _)| i).collect();
            if !recents.is_empty() {
                self.items.push(Item::Title("Recent", recents.len()));
                self.items.extend(recents.into_iter().map(|i| Item::Entry(i, Vec::new())));
            }
        }
        self.selected = self.items.iter().position(|i| matches!(i, Item::Entry(..))).unwrap_or(0);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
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

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let entries: Vec<usize> = (0..self.items.len()).filter(|&ix| matches!(self.items[ix], Item::Entry(..))).collect();
        let Some(pos) = entries.iter().position(|&ix| ix == self.selected) else { return };
        self.selected = entries[(pos as isize + delta).rem_euclid(entries.len() as isize) as usize];
        // The title over the first one of its kind comes into view with it.
        let first = self.selected.checked_sub(1).filter(|&i| matches!(self.items[i], Item::Title(..))).unwrap_or(self.selected);
        popup::reveal(&self.scroll, &self.layout(), first, self.selected);
        cx.notify();
    }

    fn layout(&self) -> Layout {
        Layout::new(self.items.iter().map(|i| if matches!(i, Item::Title(..)) { ux(popup::LABEL_H) } else { ux(popup::ROW_H) }))
    }

    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let (i, hits) = match &self.items[ix] {
            &Item::Title(text, n) => return popup::label(text, n).into_any_element(),
            Item::Entry(i, hits) => (*i, hits),
        };
        let row = popup::row(eid("switch", ix), ix == self.selected)
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.pick(ix, ev.modifiers().secondary(cx), cx)));
        // What is said of it takes the room that is left.
        let beside = |text: String| {
            div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(text)
        };
        match &self.entries[i] {
            SwitchEntry::Feature { project, current, feature, .. } => {
                let ab = feature.ahead_behind();
                row.child(popup::mark().child(if feature.worktree.is_some() {
                    app_icon("folder-git-2").size(px(15.)).text_color(c(WORKTREE_ICON))
                } else {
                    app_icon("git-branch").size(px(15.)).text_color(c(BRANCH_ICON))
                }))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .child(div().text_color(c(FG_DIM)).child(format!("{project} › ")))
                        .child(highlighted(&feature.label(), hits, c(FG), c(FUZZY_HIT), true)),
                )
                .child(beside(feature.worktree.as_ref().map(|p| display_path(p)).unwrap_or_default()))
                .when(feature.dirty > 0, |d| d.child(uncommitted(feature.dirty)))
                .when(!ab.is_empty(), |d| d.child(popup::aside(ab).font_family(MONO_FONT).text_size(tx(SMALL))))
                .when(*current, |d| d.child(popup::aside("current")))
                .into_any_element()
            }
            SwitchEntry::Recent { color, recent, .. } => row
                .child(popup::mark().child(div().size(px(8.)).rounded_full().bg(c(repo_display(*color)))))
                .child(div().flex_none().child(recent.label.clone()))
                .child(beside(compared(recent)))
                .child(popup::aside(dv_core::when::short(recent.at as i64)))
                .into_any_element(),
        }
    }
}

/// What a recent comparison is of: its refs as git has them, if they were picked.
fn compared(recent: &Recent) -> String {
    match &recent.explicit {
        Some(e) => {
            let target = if let Target::Rev(rev) = &e.target { rev } else { "working tree" };
            format!("{}{}{target}", e.base, if e.merge_base { "..." } else { ".." })
        }
        None => recent.preset.label().to_owned(),
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        let layout = self.layout();
        let empty = self.items.is_empty();
        let height = if empty { ux(popup::ROW_H) } else { layout.total().min(HEIGHT) };
        let rows = popup::rows("switcher-list", (&layout, height), &self.scroll, |v: &mut Self| Some(&mut v.wheel_input), cx, |ix, cx| self.render_item(ix, cx));
        let keys: &[_] = if self.new_tab { &[("↵", "New tab")] } else { &[("↵", "Open"), ("⌘↵", "New tab")] };
        let panel = glass::popover(popup::frame("switcher", popup::WIDTH)
            .mt(px(TITLE_BAR_H + popup::TOP))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirm, _, cx| this.confirm(false, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirmNewTab, _, cx| this.confirm(true, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.dismiss(cx)))
            .child(popup::search(&self.input, false, None))
            .child(rows.when(empty, |d| d.child(popup::note("No branch or worktree matches").absolute().top_0().left_0())))
            .child(popup::foot(keys)));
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
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.dismiss(cx))),
            )
            .child(panel)
    }
}

//! The window: repositories in the workspace sidebar, one review per tab, the title bar
//! and the ⌘K switcher.

use crate::actions::*;
use crate::file_tab::{FileRef, Version};
use crate::persist::{self, Recent, RepoState, State, TabSpec, WindowState};
use crate::review::{FetchState, Review, ReviewEvent, app_icon};
use crate::sidebar::Sidebar;
use crate::switcher::{SwitchEntry, Switcher, SwitcherEvent};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::{TipExt, button, button_if, icon_button, icon_button_if, inner_button, lit, segment, segments};
use dv_core::{DiffSpec, RepoInfo};
use dv_core::compare::Preset;
use dv_core::repo::{self, Head};
use gpui::{
    AnyElement, AnyView, AppContext, ClickEvent, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, NavigationDirection, ParentElement, PathPromptOptions, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, WindowButton, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName, InteractiveElementExt};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Colours handed to repositories in the order they are added.
const REPO_COLORS: [u32; 8] = [0x5aa9ff, 0xffb340, 0xc49bff, 0x5fd17a, 0xff8a80, 0x6bdfff, 0xf2a7d6, 0xd9c97c];

/// What a tab reviews, independent of how: a worktree, or a branch without one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FeatureKey {
    /// The repository (`RepoInfo::common_dir`).
    pub repo: PathBuf,
    pub worktree: Option<PathBuf>,
    pub branch: String,
}

pub struct RepoEntry {
    /// Where the repository is read from (a worktree root).
    pub path: PathBuf,
    pub name: SharedString,
    pub color: u32,
    pub collapsed: bool,
    pub info: Option<RepoInfo>,
    /// Uncommitted files per worktree root.
    pub dirty: HashMap<PathBuf, usize>,
    pub error: Option<SharedString>,
}

/// A branch or worktree of a repository, as listed in the sidebar and the switcher.
#[derive(Clone, Debug)]
pub struct Feature {
    pub repo: usize,
    /// Branch name, or `HEAD` for a detached worktree.
    pub branch: String,
    pub detached: bool,
    pub worktree: Option<PathBuf>,
    pub dirty: usize,
    pub ahead: u32,
    pub behind: u32,
    pub key: FeatureKey,
}

impl Feature {
    /// "↑3 ↓1" against the base branch.
    pub fn ahead_behind(&self) -> String {
        let mut parts = Vec::new();
        if self.ahead > 0 {
            parts.push(format!("↑{}", self.ahead));
        }
        if self.behind > 0 {
            parts.push(format!("↓{}", self.behind));
        }
        parts.join(" ")
    }

    pub fn label(&self) -> String {
        if self.detached {
            let sha = match &self.key.worktree {
                Some(_) => self.key.branch.trim_start_matches("HEAD@"),
                None => "",
            };
            format!("HEAD {sha}").trim_end().to_owned()
        } else {
            self.branch.clone()
        }
    }
}

/// The main worktree of `info`, if there is one and git knows where.
fn main_worktree(info: &RepoInfo) -> Option<PathBuf> {
    info.worktrees.iter().find(|w| w.is_main && !w.prunable).map(|w| w.path.clone())
}

impl RepoEntry {
    /// Whether it is the repository of `info`, whichever worktree either was read in.
    fn is(&self, info: &RepoInfo) -> bool {
        self.info.as_ref().is_some_and(|i| i.common_dir == info.common_dir)
    }

    /// Whether `info` says as much as what is known: git can't always tell from a linked
    /// worktree where the main one is.
    fn is_news(&self, info: &RepoInfo) -> bool {
        main_worktree(info).is_some() || self.info.as_ref().is_none_or(|i| main_worktree(i).is_none())
    }

    /// Worktrees first, then branches without one, newest first; the base branch last.
    pub fn features(&self, repo: usize) -> Vec<Feature> {
        let Some(info) = &self.info else { return Vec::new() };
        let id = info.common_dir.clone();
        let base = info.base.as_deref();
        let branch = |name: &str| info.branches.iter().find(|b| b.name == name);
        let mut out: Vec<(i64, bool, Feature)> = Vec::new();
        // Worktrees whose directory is gone (git lists them as prunable) can't be opened; a
        // branch checked out only there is listed as a branch of its own.
        let gone = |p: &Path| info.worktrees.iter().any(|w| w.prunable && w.path == p);
        for w in info.worktrees.iter().filter(|w| !w.prunable) {
            let (name, detached) = match &w.head {
                Head::Branch(b) | Head::Unborn(b) => (b.clone(), false),
                Head::Detached(sha) => (format!("HEAD@{}", dv_core::commits::short(sha)), true),
            };
            let b = if detached { None } else { branch(&name) };
            out.push((
                b.map_or(i64::MAX, |b| b.time),
                Some(name.as_str()) == base,
                Feature {
                    repo,
                    branch: if detached { "HEAD".to_owned() } else { name.clone() },
                    detached,
                    worktree: Some(w.path.clone()),
                    dirty: self.dirty.get(&w.path).copied().unwrap_or(0),
                    ahead: b.map_or(0, |b| b.ahead_base),
                    behind: b.map_or(0, |b| b.behind_base),
                    key: FeatureKey { repo: id.clone(), worktree: Some(w.path.clone()), branch: name },
                },
            ));
        }
        for b in info.branches.iter().filter(|b| b.worktree.as_deref().is_none_or(gone)) {
            out.push((
                b.time,
                Some(b.name.as_str()) == base,
                Feature {
                    repo,
                    branch: b.name.clone(),
                    detached: false,
                    worktree: None,
                    dirty: 0,
                    ahead: b.ahead_base,
                    behind: b.behind_base,
                    key: FeatureKey { repo: id.clone(), worktree: None, branch: b.name.clone() },
                },
            ));
        }
        // Stable: worktrees stay ahead of plain branches at equal times.
        out.sort_by_key(|(time, is_base, f)| (*is_base, f.worktree.is_none(), std::cmp::Reverse(*time)));
        out.into_iter().map(|(_, _, f)| f).collect()
    }

    /// Where to open a review of `feature`.
    pub fn tab_spec(&self, feature: &Feature) -> TabSpec {
        match &feature.worktree {
            Some(w) => TabSpec { path: w.clone(), ..TabSpec::default() },
            None => {
                // A branch without a worktree is read from any worktree of the repository.
                let path = self
                    .info
                    .as_ref()
                    .and_then(|i| i.worktrees.iter().find(|w| w.is_main).or(i.worktrees.first()))
                    .map(|w| w.path.clone())
                    .unwrap_or_else(|| self.path.clone());
                TabSpec { path, branch: Some(feature.branch.clone()), ..TabSpec::default() }
            }
        }
    }
}

fn window_state(window: &Window) -> WindowState {
    let wb = window.window_bounds();
    let b = wb.get_bounds();
    WindowState {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
        maximized: matches!(wb, gpui::WindowBounds::Maximized(_)),
    }
}

/// `~/…` for paths in the home directory.
pub fn display_path(p: &Path) -> String {
    if let Some(home) = std::env::home_dir()
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    p.display().to_string()
}

pub struct Workspace {
    pub repos: Vec<RepoEntry>,
    pub tabs: Vec<Entity<Review>>,
    pub active: usize,
    pub one_file: bool,
    pub split: bool,
    pub recents: Vec<Recent>,
    /// Feature of the active tab, once its repository is read.
    pub active_key: Option<FeatureKey>,
    window: Option<WindowState>,
    /// Repositories are read after the first diff loads.
    refresh_pending: bool,
    /// They are being read.
    pub(crate) repos_reading: bool,
    sidebar: Entity<Sidebar>,
    switcher: Option<Entity<Switcher>>,
    pub(crate) keys: Option<Entity<crate::keys::Keys>>,
    #[cfg(feature = "dev-tools")]
    pub(crate) gallery: Option<Entity<crate::gallery::Gallery>>,
    /// Tabs closed, the last one last.
    pub closed: Vec<crate::history::Closed>,
    /// The settings, while they are open over the window.
    settings: Option<Entity<crate::settings::SettingsView>>,
    state_path: PathBuf,
    /// Bumped with each read of the repositories: an older one that ends later is dropped.
    repo_reads: u64,
    focus: FocusHandle,
    /// The tabs, when there are more than fit.
    tab_scroll: ScrollHandle,
    /// The active tab, and how many there were, when the user scrolled the tabs. Until then,
    /// and from the next change on, the active one is kept in view.
    tabs_scrolled: Option<(usize, usize)>,
    /// The answers in the tabs that aren't shown.
    pub(crate) behind: crate::unseen::Behind,
    /// Back and forward.
    pub history: crate::history::History,
    pub(crate) live: crate::live::Live,
    /// The tab kept last, which shows it for a moment.
    pub kept: Option<gpui::EntityId>,
    /// The tab drawn last.
    shown: Option<Entity<Review>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(state: State, open: Option<TabSpec>, window: &mut Window, cx: &mut Context<Self>) -> Workspace {
        crate::settings::on_screen(window.scale_factor(), cx);
        let weak = cx.weak_entity();
        let sidebar = cx.new(|_| Sidebar::new(weak));
        cx.defer_in(window, |this, _, cx| {
            let ws = cx.entity();
            this.sidebar.update(cx, |s, cx| s.follow(&ws, cx));
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            dv_navigation::keep(window.is_window_active());
            if window.is_window_active() && !crate::entrance::just_opened(cx) {
                this.refresh_repos(cx);
                this.come_back(window, cx);
                this.prepare_lookups(cx);
            }
        });
        let bounds = cx.observe_window_bounds(window, |this, window, cx| {
            this.window = Some(window_state(window));
            crate::settings::on_screen(window.scale_factor(), cx);
        });
        // Comments written in one tab (closed since, maybe) are read again in the others.
        let written = cx.observe_global::<crate::comments::Written>(|this, cx| {
            let by = cx.global::<crate::comments::Written>().0;
            this.read_answers(cx);
            for tab in this.tabs.iter().filter(|t| t.entity_id() != by) {
                tab.update(cx, |r, cx| {
                    r.comments.stale = true;
                    cx.notify();
                });
            }
        });
        let visible = cx.observe_window_visibility(window, |this, _, window, cx| this.seen_or_not(window, cx));
        // The digits are elsewhere on some (see `workspace_context`).
        let layout = cx.on_keyboard_layout_change(|cx| cx.refresh_windows());
        // The app quits with its window: nothing would bring one back.
        let (this, id) = (cx.weak_entity(), window.window_handle().window_id());
        let gone = cx.on_window_closed(move |cx, closed| {
            if closed == id {
                this.update(cx, |w, cx| w.window_closed(cx)).ok();
                cx.quit();
            }
        });
        let quit = cx.on_app_quit(|this, cx| {
            this.save(cx);
            crate::comments::finish_writes();
            crate::drafts::flush_at_quit();
            async {}
        });
        crate::agents::load(cx);
        crate::drafts::prune(cx);
        cx.set_global(crate::ui::Panels { sidebar_open: state.sidebar, sidebar_w: state.sidebar_w, side_w: state.side_panel_w, side_open: state.side_panel });
        let mut ws = Workspace {
            repos: state
                .repos
                .iter()
                .map(|r| RepoEntry {
                    path: r.path.clone(),
                    name: r.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into(),
                    color: r.color,
                    collapsed: r.collapsed,
                    info: None,
                    dirty: HashMap::new(),
                    error: None,
                })
                .collect(),
            tabs: Vec::new(),
            active: 0,
            one_file: state.one_file,
            split: state.split,
            recents: state.recents.clone(),
            window: Some(window_state(window)),
            refresh_pending: false,
            repos_reading: false,
            active_key: None,
            sidebar,
            switcher: None,
            settings: None,
            state_path: persist::dir().join("workspace.json"),
            repo_reads: 0,
            focus: cx.focus_handle(),
            tab_scroll: ScrollHandle::new(),
            tabs_scrolled: None,
            behind: Default::default(),
            history: Default::default(),
            live: Default::default(),
            closed: Vec::new(),
            keys: None,
            #[cfg(feature = "dev-tools")]
            gallery: None,
            kept: None,
            shown: None,
            _subscriptions: vec![activation, visible, bounds, quit, layout, gone, written, cx.observe_global::<crate::marks::Marks>(|_, cx| cx.notify())],
        };
        for t in &state.tabs {
            let review = ws.make_review(t.clone(), false, window, cx);
            ws.tabs.push(review);
        }
        ws.active = state.active.min(ws.tabs.len().saturating_sub(1));
        // Reading every repository competes with the first diff: it waits for that.
        ws.refresh_pending = open.is_some() || !ws.tabs.is_empty();
        match open {
            Some(spec) => ws.open(spec, None, false, true, window, cx),
            None if !ws.tabs.is_empty() => ws.activate(ws.active, window, cx),
            None => window.focus(&ws.focus, cx),
        }
        if !ws.refresh_pending {
            ws.refresh_repos(cx);
        }
        ws
    }

    pub fn make_review(&mut self, spec: TabSpec, load: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let sidebar: AnyView = self.sidebar.clone().into();
        let (one_file, split) = (self.one_file, self.split);
        let review = cx.new(|cx| {
            let mut r = Review::new(spec, false, sidebar, window, cx);
            r.one_file = one_file;
            r.split = split;
            if load {
                r.ensure_loaded(cx);
            }
            r
        });
        cx.subscribe_in(&review, window, Self::on_review_event).detach();
        review
    }

    /// Whether the diff shown has come, or can't.
    pub fn settle(&self, cx: &mut Context<Self>) -> bool {
        self.active_review().is_none_or(|r| r.clone().update(cx, |r, cx| r.settle(cx)))
    }

    /// Whether nothing is still to come that would move what is seen of it.
    pub fn is_whole(&self, cx: &gpui::App) -> bool {
        self.active_review().is_none_or(|r| r.read(cx).has_all())
    }

    pub fn active_review(&self) -> Option<&Entity<Review>> {
        self.tabs.get(self.active)
    }

    /// Whether the tab is a comparison's: a file's has no layout of files, nor sides, to change.
    fn shows_comparison(&self, cx: &gpui::App) -> bool {
        self.active_review().is_some_and(|r| r.read(cx).file.is_none())
    }

    /// The tab the window shows: the active one, or the one that keeps its place until it has come.
    #[cfg(all(test, feature = "dev-tools"))]
    pub fn drawn_tab(&self, cx: &gpui::App) -> Option<Entity<Review>> {
        let active = self.active_review()?;
        let mut tab = active.clone();
        for _ in 0..8 {
            let Some(b) = tab.read(cx).in_place_of.clone() else { break };
            tab = b;
        }
        Some(tab)
    }

    /// The active tab, until it has come and is laid out, looks like the tab shown until now: a file
    /// gone to takes the place of the one before in one piece, not as an empty tab that fills in, and
    /// nothing in it moves then.
    fn hold_shown(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(active) = self.active_review().cloned() else { return };
        let Some(mut before) = self.shown.clone() else { return };
        // That one may look like another still, which may look like another.
        for _ in 0..8 {
            let Some(b) = before.read(cx).in_place_of.clone() else { break };
            before = b;
        }
        if before != active && !active.update(cx, |r, cx| r.is_laid_out(window, cx)) {
            active.update(cx, |r, cx| r.take_place_of(before, cx));
        }
    }

    #[cfg(all(test, feature = "dev-tools"))]
    pub fn sidebar(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    #[cfg(feature = "dev-tools")]
    pub fn switcher(&self) -> Option<&Entity<Switcher>> {
        self.switcher.as_ref()
    }

    #[cfg(feature = "dev-tools")]
    pub fn settings(&self) -> Option<&Entity<crate::settings::SettingsView>> {
        self.settings.as_ref()
    }

    // ---- tabs --------------------------------------------------------------------------

    /// Shows `spec`: in a tab that already reviews `key` (unless `new_tab`), else in the
    /// active tab, else (or if that one is to be kept) in a new one.
    pub fn open(
        &mut self,
        spec: TabSpec,
        key: Option<FeatureKey>,
        new_tab: bool,
        match_path: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !new_tab {
            let existing = self.tabs.iter().position(|t| {
                let r = t.read(cx);
                r.file.is_none() && match &key {
                    Some(k) => r.feature_key().as_ref() == Some(k),
                    None => match_path && r.spec_path() == spec.path && r.branch_override() == spec.branch.as_deref(),
                }
            });
            if let Some(ix) = existing {
                let review = self.tabs[ix].clone();
                review.update(cx, |r, cx| r.apply(&spec, cx));
                self.activate(ix, window, cx);
                return;
            }
        }
        let review = self.make_review(spec, true, window, cx);
        // A file isn't replaced by a comparison, nor a comment that is being written.
        let old = self.active_review().filter(|_| !new_tab).cloned();
        let keep = old.as_ref().is_some_and(|old| is_file_tab(old, cx) || old.read(cx).comments.writing(cx));
        match old.filter(|_| !keep) {
            Some(old) => {
                self.tabs[self.active] = review;
                old.update(cx, |r, _| r.closed = true);
                self.offer_texts(&old, cx);
                self.activate(self.active, window, cx);
            }
            None => {
                self.tabs.push(review);
                self.activate(self.tabs.len() - 1, window, cx);
            }
        }
    }

    /// A tab added behind the others, not read until shown.
    #[cfg(all(test, feature = "dev-tools"))]
    pub fn background_tab(&mut self, spec: TabSpec, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
        let review = self.make_review(spec, false, window, cx);
        self.tabs.push(review.clone());
        review
    }

    fn come_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One that is being read as its files change is read again after that.
        if self.active_review().is_some_and(|r| r.read(cx).quietly && r.read(cx).is_reading()) {
            for tab in self.tabs.iter().filter(|t| Some(*t) != self.active_review()) {
                tab.update(cx, |r, _| r.stale = true);
            }
            return self.on_disk(crate::watch::News::Began, window, cx);
        }
        self.refresh_tabs(cx);
    }

    /// Back in the app: the repositories may have changed meanwhile. The tab shown reads
    /// its comparison again now, the others when they are shown.
    pub fn refresh_tabs(&mut self, cx: &mut Context<Self>) {
        self.refresh_tabs_of(None, cx);
    }

    /// Those of the worktree `root`, as its files change, or all of them.
    pub(crate) fn refresh_tabs_of(&mut self, root: Option<&Path>, cx: &mut Context<Self>) {
        self.disk_read(cx);
        let refresh = |r: &mut Review, cx: &mut Context<Review>| {
            r.refresh(cx);
            r.quietly = root.is_some();
        };
        for (ix, tab) in self.tabs.iter().enumerate() {
            if root.is_some_and(|root| tab.read(cx).info.as_ref().is_none_or(|i| i.root != root)) {
                continue;
            }
            tab.update(cx, |r, cx| if ix == self.active { refresh(r, cx) } else { r.stale = true });
        }
        // So is the list beside it, which may be in no tab.
        let shown = self.active_review().map(|r| r.read(cx));
        if let Some(list) = shown.and_then(|r| r.list_beside(cx).or_else(|| r.lists.clone().filter(|l| !self.tabs.contains(l)))) {
            list.update(cx, refresh);
        }
    }

    /// Has the compiler read the project in view, so that the first lookup doesn't wait for that.
    fn prepare_lookups(&self, cx: &mut Context<Self>) {
        // Headless tests have no worker executable.
        #[cfg(not(test))]
        if let Some(what) = self.active_review().and_then(|r| r.read(cx).preparation(cx)) {
            dv_navigation::prepare(what);
        }
        #[cfg(test)]
        let _ = cx;
    }

    /// An agent answered comments on `repository` (its common git directory), likely after
    /// changing the code too: both are read again.
    pub fn comments_changed(&mut self, repository: &Path, cx: &mut Context<Self>) {
        for (ix, tab) in self.tabs.iter().enumerate() {
            tab.update(cx, |r, cx| match r.comments.may_be_of(repository) {
                true if ix == self.active => r.refresh(cx),
                true => r.stale = true,
                false => {}
            });
        }
        self.read_answers(cx);
    }

    /// Tab `gone` is closed, or another is in its place: what was written in it, being written
    /// or put away, is the next of its branch's to show.
    fn offer_texts(&self, gone: &Entity<Review>, cx: &mut Context<Self>) {
        let c = &gone.read(cx).comments;
        if !c.writing(cx) && !c.has_kept() {
            return;
        }
        for tab in &self.tabs {
            tab.update(cx, |r, cx| {
                r.comments.stale = true;
                cx.notify();
            });
        }
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.tabs.get(ix).cloned() else { return };
        if let Some(old) = self.active_review().filter(|old| **old != review).cloned() {
            old.update(cx, |r, cx| {
                r.dismiss_beside(cx);
                r.hidden = true;
            });
            let owner = old.read(cx).list_beside(cx).unwrap_or(old);
            owner.update(cx, |r, _| {
                r.cancel_step();
                r.comments.confirm_listed = None;
            });
        }
        self.close_overlays(cx);
        self.active = ix;
        let (split, one_file) = (self.split, self.one_file);
        let shown_w = self.shown.as_ref().map_or(0., |r| r.read(cx).area_w);
        let mut stale = false;
        review.update(cx, |r, cx| {
            // About as wide, until its own room is measured: it is read and laid out for that.
            if r.area_w <= 0. {
                r.area_w = shown_w;
            }
            r.come_into_sight(split, one_file, cx);
            r.ensure_loaded(cx);
            stale = r.stale;
            if stale {
                r.refresh(cx);
            }
        });
        self.prepare_lookups(cx);
        self.follow_disk(stale, cx);
        // At the start, with the repositories, after the first diff.
        if !self.refresh_pending && (stale || !self.answers_known(cx)) {
            self.read_answers(cx);
        }
        let r = review.read(cx);
        self.active_key = r.feature_key();
        // Behind the open settings, a tab changes without taking the keys from them.
        if self.settings.is_none() {
            window.focus(&r.diff_focus.clone(), cx);
        }
        self.hold_shown(window, cx);
        self.save(cx);
        cx.notify();
    }

    /// Its window is gone: what is shown in its tabs can't be seen any more, so what can't be
    /// saved is copied, as when they are closed.
    fn window_closed(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        for tab in &self.tabs {
            tab.update(cx, |r, _| r.closed = true);
        }
    }

    pub fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.remember_closed(ix, cx);
        let closed = self.tabs.remove(ix);
        closed.update(cx, |r, _| r.closed = true);
        self.hand_over(&closed, cx);
        // No other tab looks like it while that comes.
        for tab in &self.tabs {
            tab.update(cx, |r, cx| {
                if r.in_place_of.as_ref() == Some(&closed) {
                    r.in_place_of = None;
                    cx.notify();
                }
            });
        }
        self.offer_texts(&closed, cx);
        // A file closes onto the tab it was opened from.
        let opener = closed.read(cx).opener.as_ref().and_then(|o| o.upgrade()).filter(|_| ix == self.active);
        if self.tabs.is_empty() {
            self.active = 0;
            self.active_key = None;
            self.switcher = None;
            window.focus(&self.focus, cx);
            self.save(cx);
            cx.notify();
        } else {
            let next = opener.and_then(|o| self.tabs.iter().position(|t| *t == o)).unwrap_or({
                if ix < self.active || self.active >= self.tabs.len() { self.active.saturating_sub(1) } else { self.active }
            });
            let next = next.min(self.tabs.len() - 1);
            // Only while one shown before is laid out anew: one that is read or shown for the first
            // time isn't waited for behind a tab that is gone.
            if self.shown.as_ref() == Some(&closed) && !self.tabs[next].update(cx, |r, cx| r.was_shown(cx)) {
                self.shown = None;
            }
            self.activate(next, window, cx);
        }
    }

    /// Shows `file` in a tab, at `line`: in its own if it has one, else in the temporary one.
    #[allow(clippy::too_many_arguments)]
    fn open_file(&mut self, from: &Entity<Review>, file: &FileRef, line: Option<u32>, keep: bool, preview: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.contains(from) {
            return;
        }
        let root = from.read(cx).root();
        let own = self.tabs.iter().find(|t| t.read(cx).is_tab_of(file, &root, cx)).cloned();
        // As the diff read it: its branch may have moved on since.
        let rev = from.read(cx).read_rev(&file.version);
        let tab = own.clone().unwrap_or_else(|| {
            let spec = TabSpec::of_file(file.clone(), !keep, from.read(cx).tab_spec(cx));
            let tab = self.make_review(spec, false, window, cx);
            tab.update(cx, |r, cx| {
                if let Some(on) = preview {
                    r.previews.choose(file.path.clone(), on);
                }
                r.start_from(from, cx);
                r.start_at(rev.clone(), cx);
            });
            tab
        });
        // Two files opened from each other: the first stays the first.
        let circular = from.read(cx).comes_from(&tab, cx);
        tab.update(cx, |r, cx| {
            if let Some(on) = preview {
                r.choose_preview(file.path.clone(), on, None);
                cx.notify();
            }
            if r.file.is_some() && tab != *from && !circular {
                r.opener = Some(from.downgrade());
                // One there already may have been read before the diff was, or after; one not
                // shown since it was restored starts as the diff read it.
                if own.is_some() {
                    r.stale = false;
                    if r.started() {
                        r.load_file(rev, cx);
                    } else {
                        r.start_from(from, cx);
                        r.start_at(rev, cx);
                    }
                }
            }
        });
        match own {
            None if keep => self.insert_after(from, &tab),
            None => self.show_temporary(from, &tab, window, cx),
            Some(_) => {}
        }
        tab.update(cx, |r, cx| {
            if r.stale {
                r.refresh(cx);
            }
            if line.is_some() {
                r.show_file(file.path.clone(), line, cx);
            }
        });
        if let Some(ix) = self.tabs.iter().position(|t| *t == tab) {
            if keep {
                self.keep_tab(ix, cx);
            }
            self.activate(ix, window, cx);
        }
    }

    /// Compares `spec` in a tab after `from`, of the same branch: in the one that does already, if
    /// there is one.
    fn compare_beside(&mut self, from: &Entity<Review>, spec: &DiffSpec, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(cx);
        let r = from.read(cx);
        let (path, branch, comments_of) = (r.root(), r.branch_override().map(str::to_owned), r.branch_compared());
        let same = |t: &Review| t.file.is_none() && t.explicit.as_ref() == Some(spec) && t.root() == path && t.branch_override() == branch.as_deref() && t.branch_compared().is_none_or(|b| comments_of.as_ref() == Some(&b));
        let tab = self.tabs.iter().find(|t| same(t.read(cx))).cloned().unwrap_or_else(|| {
            let tab = self.make_review(TabSpec { path: path.clone(), branch: branch.clone(), explicit: Some(spec.clone()), comments_of, ..TabSpec::default() }, true, window, cx);
            self.insert_after(from, &tab);
            tab
        });
        tab.update(cx, |t, cx| t.select(crate::commits_view::Selection::All, cx));
        if let Some(ix) = self.tabs.iter().position(|t| *t == tab) {
            self.activate(ix, window, cx);
        }
    }

    /// Closes what is open over the tab shown (but the settings), as something else takes
    /// the keys.
    fn close_overlays(&mut self, cx: &mut Context<Self>) {
        self.switcher = None;
        self.keys = None;
        if let Some(r) = self.active_review().cloned() {
            r.update(cx, |r, cx| r.close_overlays(cx));
        }
    }

    /// Opens the settings over the window.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(cx);
        if self.settings.is_none() {
            let workspace = cx.weak_entity();
            let view = cx.new(|cx| crate::settings::SettingsView::new(workspace, window, cx));
            cx.subscribe_in(&view, window, |this, _, _: &crate::settings::Closed, window, cx| this.close_settings(window, cx)).detach();
            window.focus(&gpui::Focusable::focus_handle(view.read(cx), cx), cx);
            self.settings = Some(view);
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// For a request from the command line: what it shows isn't left behind the settings.
    pub fn uncover(&mut self, cx: &mut Context<Self>) {
        self.settings = None;
        self.close_overlays(cx);
    }

    /// ⌘, opens the settings and closes them again.
    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() { self.close_settings(window, cx) } else { self.open_settings(window, cx) }
    }

    /// ⌘W: the settings, else the tab that is shown.
    fn close_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            self.close_settings(window, cx);
        } else {
            self.close_tab(self.active, window, cx);
        }
    }

    /// Moves tab `from` to position `to` (the active tab stays active).
    pub fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let n = self.tabs.len();
        if from == to || from >= n || to >= n {
            return;
        }
        let active = self.tabs[self.active].clone();
        let tab = self.tabs.remove(from);
        // One that is given a place is there to stay.
        tab.update(cx, |r, _| r.temporary = false);
        self.tabs.insert(to, tab);
        self.active = self.tabs.iter().position(|t| *t == active).unwrap_or(0);
        self.save(cx);
        cx.notify();
    }

    fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len();
        if n > 1 {
            let next = if forward { (self.active + 1) % n } else { (self.active + n - 1) % n };
            self.activate(next, window, cx);
        }
    }

    fn on_review_event(&mut self, review: &Entity<Review>, ev: &ReviewEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let ReviewEvent::CloseRequested = ev {
            if let Some(ix) = self.tabs.iter().position(|t| t == review) {
                self.close_tab(ix, window, cx);
            }
            return;
        }
        match ev {
            ReviewEvent::OpenFile { file, line, keep, preview } => {
                self.leave(cx);
                // From a tab that is shown where the active one comes: from that one.
                let from = self.active_review().filter(|a| a.read(cx).in_place_of.as_ref() == Some(review)).cloned();
                return self.open_file(from.as_ref().unwrap_or(review), file, *line, *keep, *preview, window, cx);
            }
            ReviewEvent::Compare(spec) => return self.compare_beside(review, spec, window, cx),
            ReviewEvent::Locations { name, list } => return self.open_locations(review, name, list, window, cx),
            ReviewEvent::Go { to, rev, beside } => return self.go_to(review, to, rev.clone(), *beside, window, cx),
            ReviewEvent::Jump(look) => return self.jumped(review, look.clone(), window, cx),
            ReviewEvent::KeysBack => return self.focus_active(window, cx),
            ReviewEvent::Revision(file) => {
                self.leave(cx);
                return review.update(cx, |r, cx| r.turn_to(file.clone(), cx));
            }
            _ => {}
        }
        let is_active = self.active_review() == Some(review);
        match ev {
            ReviewEvent::Loaded { first, read } => {
                let (info, key, dirty) = {
                    let r = review.read(cx);
                    (r.info.clone(), r.feature_key(), r.dirty)
                };
                if is_active {
                    self.active_key = key;
                    self.repository_read(review, cx);
                    self.follow_disk(*read, cx);
                }
                if let Some(info) = info {
                    if let Some(r) = self.repos.iter_mut().find(|r| r.is(&info)) {
                        r.dirty.insert(info.root.clone(), dirty);
                    }
                    if *first {
                        self.adopt_repo(info, cx);
                    } else if let Some(r) = self.repos.iter_mut().find(|r| r.is(&info) && r.is_news(&info)) {
                        r.info = Some(info);
                    }
                }
                self.remember(review, cx);
            }
            ReviewEvent::ComparisonChanged => self.remember(review, cx),
            ReviewEvent::Fetched => {
                // The others of its repository read what it changed when they are shown.
                let repo = review.read(cx).info.as_ref().map(|i| i.common_dir.clone());
                for tab in self.tabs.iter().filter(|t| *t != review) {
                    tab.update(cx, |r, _| r.stale |= r.info.as_ref().map(|i| &i.common_dir) == repo.as_ref());
                }
                self.refresh_repos(cx);
            }
            ReviewEvent::LayoutChanged | ReviewEvent::FoldersChanged => {}
            ReviewEvent::DiffLoaded => {
                // Not again and again as files change: a lookup then reads what it needs.
                if is_active && !review.read(cx).quietly {
                    self.prepare_lookups(cx);
                }
                // Startup: the sidebar's repositories are read once the first diff is up.
                if std::mem::take(&mut self.refresh_pending) {
                    self.refresh_repos(cx);
                }
            }
            ReviewEvent::CloseRequested
            | ReviewEvent::OpenFile { .. }
            | ReviewEvent::Compare(_)
            | ReviewEvent::Locations { .. }
            | ReviewEvent::Go { .. }
            | ReviewEvent::Jump(_)
            | ReviewEvent::KeysBack
            | ReviewEvent::Revision(_) => {}
        }
        self.save(cx);
        cx.notify();
    }

    /// Records the review's comparison in the recent list.
    fn remember(&mut self, review: &Entity<Review>, cx: &mut Context<Self>) {
        let r = review.read(cx);
        let (Some(info), Some(subject)) = (&r.info, &r.subject) else { return };
        if r.file.is_some() {
            return;
        }
        let preset = if r.explicit.is_some() { Preset::Custom } else { r.cmp.preset };
        let tab = r.tab_spec(cx);
        State::push_recent(
            &mut self.recents,
            Recent {
                repo: info.main_root.clone(),
                path: tab.path,
                branch: tab.branch,
                label: format!("{} › {}", info.name, subject.branch),
                preset,
                comparison: tab.comparison,
                explicit: tab.explicit,
                at: persist::now(),
            },
        );
    }

    // ---- repositories ------------------------------------------------------------------

    /// Adds the repository of `info` to the sidebar if it isn't there, and takes the
    /// fresh info either way.
    fn adopt_repo(&mut self, info: RepoInfo, cx: &mut Context<Self>) {
        if let Some(r) = self.repos.iter_mut().find(|r| r.is(&info) || r.path == info.root || r.path == info.main_root) {
            let main = main_worktree(&info);
            let found_main = main.is_some() && r.info.as_ref().is_some_and(|i| main_worktree(i).is_none());
            if r.is_news(&info) {
                r.name = info.name.clone().into();
            }
            if r.info.is_none() || found_main {
                r.path = main.filter(|_| found_main).unwrap_or_else(|| r.path.clone());
                r.info = Some(info);
                // Its other worktrees are read with the others.
                if found_main || !(self.refresh_pending || self.repos_reading) {
                    self.refresh_repos(cx);
                }
            }
            return;
        }
        let color = REPO_COLORS
            .iter()
            .copied()
            .find(|c| !self.repos.iter().any(|r| r.color == *c))
            .unwrap_or(REPO_COLORS[self.repos.len() % REPO_COLORS.len()]);
        // Read through the main worktree: linked ones come and go. (A bare repository has
        // none; then the one it was opened in.)
        let path = main_worktree(&info).unwrap_or_else(|| info.root.clone());
        self.repos.push(RepoEntry {
            path,
            name: info.name.clone().into(),
            color,
            collapsed: false,
            info: Some(info),
            dirty: HashMap::new(),
            error: None,
        });
        if !self.refresh_pending {
            self.refresh_repos(cx);
        }
    }

    pub fn repo_color(&self, main_root: &Path) -> u32 {
        let at = |r: &&RepoEntry| r.info.as_ref().map_or(&r.path, |i| &i.main_root) == main_root;
        self.repos.iter().find(at).map_or(0x5aa9ff, |r| r.color)
    }

    /// Re-reads every repository (branches, worktrees, uncommitted counts) off the UI thread.
    pub fn refresh_repos(&mut self, cx: &mut Context<Self>) {
        self.read_answers(cx);
        let paths: Vec<PathBuf> = self.repos.iter().map(|r| r.path.clone()).collect();
        self.repo_reads += 1;
        self.repos_reading = !paths.is_empty();
        if paths.is_empty() {
            return;
        }
        let read = self.repo_reads;
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    paths
                        .into_iter()
                        .map(|p| {
                            let info = RepoInfo::load(&p);
                            let dirty = info.as_ref().map(|i| repo::dirty_counts(&i.worktrees)).unwrap_or_default();
                            (p, info, dirty)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            crate::pause("repos").await;
            this.update(cx, |this, cx| {
                if this.repo_reads != read {
                    return;
                }
                this.repos_reading = false;
                for (path, info, dirty) in loaded {
                    let Some(r) = this.repos.iter_mut().find(|r| r.path == path) else { continue };
                    match info {
                        Ok(info) => {
                            r.name = info.name.clone().into();
                            r.info = Some(info);
                            r.dirty = dirty;
                            r.error = None;
                        }
                        Err(e) => r.error = Some(e.to_string().into()),
                    }
                }
                // The same repository added through two of its worktrees shows once.
                let mut seen = std::collections::HashSet::new();
                this.repos.retain(|r| seen.insert(r.info.as_ref().map_or_else(|| r.path.clone(), |i| i.common_dir.clone())));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn prompt_add_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Add".into()) };
        let paths = crate::ui::ask_for_paths(options, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = paths.await else { return };
            let loaded = cx
                .background_executor()
                .spawn(async move { paths.into_iter().map(|p| RepoInfo::load(&p)).collect::<Vec<_>>() })
                .await;
            this.update_in(cx, |this, window, cx| {
                let mut first = None;
                for info in loaded.into_iter().flatten() {
                    let root = info.root.clone();
                    this.adopt_repo(info, cx);
                    first.get_or_insert(root);
                }
                if this.tabs.is_empty()
                    && let Some(path) = first
                {
                    this.open(TabSpec { path, ..TabSpec::default() }, None, true, false, window, cx);
                }
                this.save(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Branch label of each tab, in order (for development scripts).
    #[cfg(feature = "dev-tools")]
    pub fn tab_labels(&self, cx: &gpui::App) -> Vec<String> {
        self.tabs.iter().map(|t| t.read(cx).branch.to_string()).collect()
    }

    /// Drops a repository from the sidebar (tabs on it stay open), and what was said of language
    /// servers in it.
    pub fn remove_repo(&mut self, repo: usize, cx: &mut Context<Self>) {
        if repo < self.repos.len() {
            let gone = self.repos.remove(repo);
            let path = gone.info.map_or(gone.path, |i| i.main_root);
            crate::settings::update(cx, |s| s.navigation.repositories.retain(|p| p.repository.path != path));
            self.save(cx);
            cx.notify();
        }
    }

    pub fn toggle_repo(&mut self, repo: usize, cx: &mut Context<Self>) {
        if let Some(r) = self.repos.get_mut(repo) {
            r.collapsed = !r.collapsed;
            self.save(cx);
            cx.notify();
        }
    }

    pub fn open_feature(&mut self, feature: &Feature, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.repos.get(feature.repo) else { return };
        let spec = repo.tab_spec(feature);
        self.open(spec, Some(feature.key.clone()), new_tab, false, window, cx);
    }

    /// Opens the files of `feature`, none chosen: a worktree's as they are on disk, a branch's as
    /// it has them.
    pub fn browse_feature(&mut self, feature: &Feature, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.repos.get(feature.repo) else { return };
        let spec = repo.tab_spec(feature);
        let file = FileRef::none_of(match &spec.branch {
            Some(branch) => Version::of(branch.clone(), branch, false),
            None => Version::working_tree(false),
        });
        self.leave(cx);
        let own = self.tabs.iter().find(|t| t.read(cx).is_tab_of(&file, &spec.path, cx)).cloned();
        let tab = own.unwrap_or_else(|| {
            let tab = self.make_review(TabSpec { file: Some(file), temporary: true, ..spec }, true, window, cx);
            match self.active_review().cloned() {
                Some(from) => self.show_temporary(&from, &tab, window, cx),
                None => self.tabs.push(tab.clone()),
            }
            tab
        });
        if let Some(ix) = self.tabs.iter().position(|t| *t == tab) {
            self.activate(ix, window, cx);
        }
    }

    pub fn set_one_file(&mut self, on: bool, cx: &mut Context<Self>) {
        self.one_file = on;
        // Those out of sight when shown again.
        for t in self.tabs.clone() {
            t.update(cx, |r, cx| if !r.hidden { r.set_one_file(on, cx) });
        }
        self.save(cx);
        cx.notify();
    }

    pub fn set_split(&mut self, on: bool, cx: &mut Context<Self>) {
        self.split = on;
        // Those out of sight when shown again.
        for t in self.tabs.clone() {
            t.update(cx, |r, cx| if !r.hidden { r.set_split(on, cx) });
        }
        self.save(cx);
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        crate::ui::set_panels(cx, |p| p.sidebar_open = !p.sidebar_open);
        self.save(cx);
        cx.notify();
    }

    /// Shows or hides the Files/Commits panel of every tab.
    pub fn toggle_side_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::ui::set_panels(cx, |p| p.side_open = !p.side_open);
        for tab in &self.tabs {
            tab.update(cx, |r, _| r.comments.confirm_listed = None);
        }
        // Not left with a field that is out of sight.
        if !crate::ui::panels(cx).side_open && self.active_review().cloned().is_some_and(|r| r.update(cx, |r, cx| r.types_in_panel(window, cx))) {
            self.focus_active(window, cx);
        }
        self.save(cx);
        cx.notify();
    }

    /// ?: all the keys, over the window.
    fn show_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.close_overlays(cx);
        let keys = cx.new(crate::keys::Keys::new);
        cx.subscribe_in(&keys, window, |this, _, _: &crate::keys::Closed, window, cx| {
            this.keys = None;
            this.focus_active(window, cx);
            cx.notify();
        })
        .detach();
        window.focus(&gpui::Focusable::focus_handle(keys.read(cx), cx), cx);
        self.keys = Some(keys);
        cx.notify();
    }

    // ---- switcher ----------------------------------------------------------------------

    pub fn open_switcher(&mut self, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.close_overlays(cx);
        let mut entries = Vec::new();
        for (ri, r) in self.repos.iter().enumerate() {
            for f in r.features(ri) {
                let current = self.active_key.as_ref() == Some(&f.key);
                entries.push(SwitchEntry::Feature { project: r.name.clone(), current, feature: f });
            }
        }
        for rc in &self.recents {
            entries.push(SwitchEntry::Recent { color: self.repo_color(&rc.repo), recent: rc.clone() });
        }
        let switcher = cx.new(|cx| Switcher::new(entries, new_tab, window, cx));
        cx.subscribe_in(&switcher, window, |this, _, ev: &SwitcherEvent, window, cx| {
            this.switcher = None;
            match ev {
                SwitcherEvent::Feature(f, new_tab) => this.open_feature(f, *new_tab, window, cx),
                SwitcherEvent::Recent(rc, new_tab) => this.open(recent_spec(rc), None, *new_tab, true, window, cx),
                SwitcherEvent::Dismissed => this.focus_active(window, cx),
            }
            cx.notify();
        })
        .detach();
        let input = switcher.read(cx).input.clone();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.switcher = Some(switcher);
        cx.notify();
    }

    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_review() {
            Some(r) => {
                let f = r.read(cx).diff_focus.clone();
                window.focus(&f, cx);
            }
            None => window.focus(&self.focus, cx),
        }
    }

    // ---- persistence -------------------------------------------------------------------

    pub fn state(&self, cx: &gpui::App) -> State {
        State {
            repos: self
                .repos
                .iter()
                .map(|r| RepoState { path: r.path.clone(), color: r.color, collapsed: r.collapsed })
                .collect(),
            tabs: self.tabs.iter().map(|t| t.read(cx).tab_spec(cx)).collect(),
            active: self.active,
            sidebar: crate::ui::panels(cx).sidebar_open,
            one_file: self.one_file,
            split: self.split,
            recents: self.recents.clone(),
            window: self.window,
            sidebar_w: crate::ui::panels(cx).sidebar_w,
            side_panel_w: crate::ui::panels(cx).side_w,
            side_panel: crate::ui::panels(cx).side_open,
        }
    }

    pub fn save(&self, cx: &gpui::App) {
        if let Err(e) = self.state(cx).save(&self.state_path) {
            eprintln!("dv: can't save {}: {e}", self.state_path.display());
        }
    }

    // ---- rendering ---------------------------------------------------------------------

    fn render_title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // On Solstice the dark plum sky and the inactive tabs are almost the same colour.
        let solstice = cx.try_global::<persist::Settings>().is_some_and(|s| {
            matches!(s.background(is_light()), crate::backdrop::Background::Pattern(crate::patterns::Pattern::Solstice))
        });
        let tabs: Vec<gpui::AnyElement> = self.tabs.iter().enumerate().map(|(i, t)| {
            let r = t.read(cx);
            let on = i == self.active;
            let color = match (&r.info, &r.title_repo) {
                (Some(info), _) => self.repos.iter().find(|r| r.is(info)).map_or_else(|| self.repo_color(&info.main_root), |r| r.color),
                (None, Some(repo)) => self.repo_color(repo),
                _ => FG_LINE_NO.get(),
            };
            let project = if r.project.is_empty() { SharedString::from(r.spec_name()) } else { r.project.clone() };
            let group: SharedString = format!("tab-{i}").into();
            // One that goes through a list is called that, whichever file it is at.
            let list = r.lists.as_ref().map_or(r, |l| l.read(cx));
            let name: SharedString = match (&r.file, list.scope()) {
                (Some(_), crate::found::Scope::Definitions) => format!("Definitions · {}", list.query).into(),
                (Some(_), crate::found::Scope::References) => format!("References · {}", list.query).into(),
                (Some(f), _) if !f.is_chosen() => f.version.label.clone().into(),
                (Some(f), _) => f.name().to_owned().into(),
                _ => r.branch.clone(),
            };
            let repo_text = if on { TAB_REPO_ON } else { FG_MUTED };
            let temporary = r.temporary;
            let just_kept = self.kept == Some(t.entity_id());
            let file = r.file.as_ref().map(|f| f.path.clone());
            let (waiting, answers) = if on { (0, 0) } else { self.waiting_in(t.entity_id(), r, cx) };
            let dragged = DraggedTab { ix: i, color, file: file.clone(), project: project.clone(), name: name.clone(), temporary };
            glass::tab(div()
                .id(crate::diff_pane::eid("tab", i))
                .debug_selector(move || format!("tab-{i}"))
                .group(group.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(TAB_H))
                .min_w(tab_min_width(file.is_some(), &project, &name, window))
                .max_w(px(270.))
                .pl(px(14.))
                .pr(px(9.))
                .glass_tab(on)
                .when(solstice && !on, |d| d.bg(ca(TAB_WASH)).border_color(ca(GLASS_EDGE)))
                .when(temporary, |d| d.border_dashed().border_color(ca(TEMPORARY_EDGE)).tip("Double-click to keep"))
                .when(waiting > 0, |d| d.tip(crate::unseen::says_new(answers)))
                .relative()
                .overflow_hidden()
                .cursor_pointer()
                .when(!on, |d| d.hover(move |s| {
                    let s = crate::ui::pointed(s);
                    if temporary { s.border_color(ca(TEMPORARY_EDGE_HOVER)) } else { s }
                }))
                .when(just_kept && !cx.reduce_motion(), |d| d.child(kept_ring()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(i, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    this.activate(i, window, cx);
                    if ev.click_count() == 2 {
                        this.keep_tab(i, cx);
                    }
                }))
                .on_drag(dragged, |t: &DraggedTab, _, _, cx| cx.new(|_| t.clone()))
                .drag_over::<DraggedTab>(|s, _, _, _| s.border_color(c(ACCENT)))
                .on_drop(cx.listener(move |this, t: &DraggedTab, _, cx| this.move_tab(t.ix, i, cx)))
                .children(tab_label(file.as_deref(), color, project, name, on, temporary, repo_text))
                // Always there (so the tab doesn't change width), visible on the active or
                // hovered tab; else the count of its new answers is in its place.
                .child(div().relative().flex_none().when(waiting > 0, |d| {
                    let says = if waiting < 100 { waiting.to_string() } else { "99+".to_owned() };
                    let count = crate::ui::count_box(format!("tab-answers-{i}"), false, says, true, 1);
                    d.child(div().absolute().inset_0().flex().items_center().justify_center().group_hover(group.clone(), |s| s.invisible()).child(count))
                }).child(
                    inner_button(crate::diff_pane::eid("tab-close", i), Icon::new(IconName::Close))
                        .text_color(if on { c(FG_MUTED) } else { ca(CLEAR) })
                        .group_hover(group, |s| s.text_color(c(FG_MUTED)))
                        .tip_keys("Close tab", Some("⌘W"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.close_tab(i, window, cx);
                        })),
                ))).into_any_element()
        }).collect();
        let fetch = self.active_review().map(|r| r.read(cx)).map(|r| (r.fetch.clone(), r.fetched(), r.has_remote() != Some(false)));
        let fetch = fetch.map(|(state, at, enabled)| self.render_fetch_button(&state, at, enabled, window, cx));
        let [left, right] = crate::system::frame().buttons(window, cx).map(|side| window_buttons(side, window));
        div()
            .id("title-bar")
            .h(px(TITLE_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(crate::system::frame().left()))
            .pr(px(12.))
            .on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count == 1 {
                    window.start_window_move();
                }
            })
            .on_double_click(|_, window, _| crate::system::frame().double_clicked(window))
            .on_mouse_down(MouseButton::Right, |ev, window, _| crate::system::frame().right_clicked(ev.position, window))
            .children(left)
            .child(
                glass::capsule(lit(icon_button("toggle-sidebar", app_icon("panel-left")), crate::ui::panels(cx).sidebar_open)
                    .tip_keys("Workspace sidebar", Some("⌥⌘B"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_sidebar(cx)))),
            )
            .child(glass::capsule(div().flex().flex_none().children([false, true].map(|forward| {
                let (id, icon, tip, keys) = if forward {
                    ("go-forward", IconName::ChevronRight, "Forward", "⌘]")
                } else {
                    ("go-back", IconName::ChevronLeft, "Back", "⌘[")
                };
                let can = self.history.can(forward);
                icon_button_if(id, Icon::new(icon), can).tip_keys(tip, Some(keys))
                    .debug_selector(move || id.into())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .when(can, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.step_history(forward, window, cx))))
            }))))
            .child(
                div()
                    .relative()
                    .h_full()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .pr(px(8.))
                    .child(glass::strip_shadows(&self.tab_scroll, self.tabs.len()))
                    .child(
                        div()
                            .id("tabs")
                            .debug_selector(|| "tabs".into())
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .pl(px(8.))
                            .pr(px(2.))
                            .min_w_0()
                            .overflow_x_scroll()
                            .track_scroll(&self.tab_scroll)
                            .on_scroll(cx.listener(|this, _, _, _| {
                                if this.tab_scroll.max_offset().x > px(0.) {
                                    this.tabs_scrolled = Some((this.active, this.tabs.len()));
                                }
                            }))
                            .children(tabs),
                    )
                    // Beside them, so it stays when they don't all fit.
                    .child(
                        glass::capsule(icon_button("new-tab", Icon::new(IconName::Plus)).tip_keys("New tab", Some("⌘T"))
                            .debug_selector(|| "new-tab".into())
                            .flex_none()
                            .ml(px(4.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_switcher(true, window, cx)))),
                    ),
            )
            .child(div().flex_1())
            .children(fetch)
            .when(!self.tabs.is_empty(), |d| {
                // There in a file's tab too, dimmed, for the bar not to move.
                let compares = self.shows_comparison(cx);
                let seg = |id: &'static str, icon: &str, on: bool, tip: &'static str, keys: Option<&'static str>| {
                    segment(id, app_icon(icon).size(px(15.)), on, compares)
                        .debug_selector(move || id.into())
                        .w(px(30.))
                        .px(px(0.))
                        .tip_keys(tip, keys)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                };
                d.child(
                    glass::capsule(segments()
                        .ml(px(6.))
                        .child(
                            seg("layout-scroll", "layout-scroll", !self.one_file, "All files in one scroll", None)
                                .when(compares, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_one_file(false, cx)))),
                        )
                        .child(
                            seg("layout-file", "layout-file", self.one_file, "One file at a time", None)
                                .when(compares, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_one_file(true, cx)))),
                        )),
                )
                .child(
                    glass::capsule(segments()
                        .ml(px(6.))
                        .child(
                            seg("view-unified", "view-unified", !self.split, "Unified", Some("S"))
                                .when(compares, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_split(false, cx)))),
                        )
                        .child(
                            seg("view-split", "view-split", self.split, "Side by side", Some("S"))
                                .when(compares, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_split(true, cx)))),
                        )),
                )
            })
            .when(!self.tabs.is_empty(), |d| {
                d.child(
                    glass::capsule(icon_button("go-to-file", Icon::new(IconName::Search)).tip_keys("Go to file", Some("⌘P"))
                        .debug_selector(|| "go-to-file".into())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if let Some(r) = this.active_review().cloned() {
                                r.update(cx, |r, cx| r.open_palette(crate::palette::Mode::Files, window, cx));
                            }
                        }))),
                )
            })
            .child(
                glass::capsule(lit(icon_button("open-settings", app_icon("settings")), self.settings.is_some())
                    .tip_keys("Settings", Some("⌘,"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_settings(window, cx)))),
            )
            .children(right)
    }

    /// Always there, at the end of a room that is as wide whatever it says: the tabs have what is beside
    /// that, and stay put.
    fn render_fetch_button(&self, fetch: &FetchState, at: Option<std::time::SystemTime>, enabled: bool, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (label, note): (&str, String) = match (fetch, at) {
            (FetchState::Running(_), _) => ("Fetching", String::new()),
            (FetchState::Failed(..), _) => ("Fetch", "failed".to_owned()),
            (FetchState::Idle, Some(t)) => ("Fetch", dv_core::when::age(t)),
            (FetchState::Idle, None) => ("Fetch", String::new()),
        };
        let failed = matches!(fetch, FetchState::Failed(..));
        let button = button_if("fetch", enabled)
            .on_clear(false)
            .debug_selector(|| "fetch".into())
            .flex_none()
            .map(|d| if enabled { d.tip_keys("Fetch", Some("⌘R")) } else { d.tip("No remote") })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(app_icon("download").size(px(14.)).text_color(c(if enabled { FG_MUTED } else { FG_DISABLED })))
            .child(div().debug_selector(|| "fetch-label".into()).child(label))
            .when(!note.is_empty(), |d| d.child(div().debug_selector(|| "fetch-note".into()).text_color(c(if failed { DEL_ON_CLEAR } else { FG_MUTED })).child(note)))
            .when(enabled, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(r) = this.active_review().cloned() {
                    r.update(cx, |r, cx| r.fetch(cx));
                }
                cx.notify();
            })));
        div().debug_selector(|| "fetch-room".into()).flex_none().w(fetch_width(window)).flex().justify_end().child(glass::capsule(button)).into_any_element()
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .text_size(tx(TEXT))
            .text_color(c(FG_DIM))
            .child(
                glass::capsule(button("empty-add")
                    .on_clear(false)
                    .child(Icon::new(IconName::Plus).size(px(14.)))
                    .child("Add repository…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.prompt_add_repo(window, cx)))),
            )
            .when(!self.repos.is_empty(), |d| {
                d.child(
                    glass::label(div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(crate::review::kbd("⌘K"))
                        .child("Open a branch or worktree")),
                )
            })
    }
}

/// The window's buttons at one end of the title bar, where the app draws them.
fn window_buttons(buttons: Vec<WindowButton>, window: &Window) -> Option<AnyElement> {
    let maximized = window.is_maximized();
    let button = |b: WindowButton| {
        let icon = match b {
            WindowButton::Minimize => IconName::WindowMinimize,
            WindowButton::Maximize if maximized => IconName::WindowRestore,
            WindowButton::Maximize => IconName::WindowMaximize,
            WindowButton::Close => IconName::WindowClose,
        };
        icon_button(b.id(), Icon::new(icon))
            .debug_selector(move || format!("window-{}", b.id()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, _| match b {
                WindowButton::Minimize => window.minimize_window(),
                WindowButton::Maximize => window.zoom_window(),
                WindowButton::Close => window.remove_window(),
            })
    };
    (!buttons.is_empty()).then(|| glass::capsule(div().flex().flex_none().children(buttons.into_iter().map(button))).into_any_element())
}

fn is_file_tab(tab: &Entity<Review>, cx: &gpui::App) -> bool {
    tab.read(cx).file.is_some()
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Answers under the settings or the keys aren't seen; once those close, they wait anew.
        let covered = self.settings.is_some() || self.keys.is_some();
        let active = self.active_review().cloned();
        let beside = active.as_ref().and_then(|r| r.read(cx).list_beside(cx));
        for tab in &self.tabs {
            let aside = beside.as_ref() == Some(tab);
            if tab.read(cx).listed_aside != aside {
                tab.update(cx, |r, _| {
                    r.listed_aside = aside;
                    r.seeing.clear();
                });
            }
        }
        for r in beside.into_iter().chain(active) {
            r.update(cx, |r, cx| {
                if r.covered != covered {
                    r.covered = covered;
                    r.seeing.clear();
                    cx.notify();
                }
            });
        }
        // Whatever changes around it: the window, or what else the title bar shows.
        if self.tabs_scrolled != Some((self.active, self.tabs.len())) {
            self.tabs_scrolled = None;
            self.tab_scroll.scroll_to_item(self.active);
        }
        self.shown = self.active_review().cloned();
        let body = match self.active_review() {
            // Under what is over all of it, it is kept as it was drawn.
            Some(r) if covered || self.switcher.is_some() => div().flex_1().min_h_0().flex().child(r.clone().cached(gpui::StyleRefinement::default().size_full())),
            Some(r) => div().flex_1().min_h_0().flex().child(r.clone()),
            None => div()
                .flex_1()
                .min_h_0()
                .flex()
                .on_drag_move(cx.listener(|_, ev: &gpui::DragMoveEvent<crate::ui::Resize>, window, cx| {
                    let p = crate::ui::panels(cx);
                    let next = crate::ui::dragged(p, ev.drag(cx).0, ev.event.position.x, 0., window);
                    if next != p {
                        cx.set_global(next);
                        cx.notify();
                    }
                }))
                .child(crate::sidebar::embed(self.sidebar.clone().into(), cx))
                .child(self.render_empty(cx)),
        };
        let keys_to_diff = |this: &mut Workspace, _: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Workspace>| {
            if !window.default_prevented() && let Some(r) = this.active_review() {
                window.focus(&r.read(cx).diff_focus.clone(), cx);
                window.prevent_default();
            }
        };
        div()
            .id("workspace")
            .debug_selector(|| "workspace".into())
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_color(c(FG))
            .font_family(ui_font())
            .text_size(tx(TEXT))
            .key_context(workspace_context(cx))
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_switcher(true, window, cx)))
            .on_action(cx.listener(|this, _: &OpenSwitcher, window, cx| this.open_switcher(false, window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_current(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.toggle_settings(window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(true, window, cx)))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| this.step_tab(false, window, cx)))
            .on_action(cx.listener(|this, &GoToTab(ix): &GoToTab, window, cx| this.activate(if ix == 8 { this.tabs.len().saturating_sub(1) } else { ix }, window, cx)))
            .on_action(cx.listener(|this, _: &ReopenTab, window, cx| this.reopen_tab(window, cx)))
            .on_action(cx.listener(|this, _: &ShowKeys, window, cx| this.show_keys(window, cx)))
            .on_action(|_: &TextBigger, _, cx| crate::settings::step_text(Some(true), cx))
            .on_action(|_: &TextSmaller, _, cx| crate::settings::step_text(Some(false), cx))
            .on_action(|_: &TextReset, _, cx| crate::settings::step_text(None, cx))
            .on_action(|_: &ToggleWrap, _, cx| crate::settings::update(cx, |s| s.word_wrap = !s.word_wrap))
            .on_action(cx.listener(|this, _: &ToggleSplit, _, cx| if this.shows_comparison(cx) { this.set_split(!this.split, cx) }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ToggleSidePanel, window, cx| this.toggle_side_panel(window, cx)))
            .on_action(cx.listener(|this, _: &AddRepository, window, cx| this.prompt_add_repo(window, cx)))
            // Wherever the keys go: ⌘ is about what is under the pointer.
            .on_modifiers_changed(cx.listener(|this, ev: &gpui::ModifiersChangedEvent, window, cx| {
                if let Some(r) = this.active_review().cloned() {
                    r.update(cx, |r, cx| {
                        if let Some(p) = r.pointer() {
                            r.point(p, ev.modifiers.secondary(cx), window, cx);
                        }
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.step_history(false, window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.step_history(true, window, cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|this, _, window, cx| this.step_history(false, window, cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|this, _, window, cx| this.step_history(true, window, cx)))
            .on_action(cx.listener(|this, _: &LayoutOneFile, _, cx| if this.shows_comparison(cx) { this.set_one_file(true, cx) }))
            .on_action(cx.listener(|this, _: &LayoutScroll, _, cx| if this.shows_comparison(cx) { this.set_one_file(false, cx) }))
            .on_action(cx.listener(|this, _: &ViewUnified, _, cx| if this.shows_comparison(cx) { this.set_split(false, cx) }))
            .on_action(cx.listener(|this, _: &ViewSplit, _, cx| if this.shows_comparison(cx) { this.set_split(true, cx) }))
            .child(glass::ground(window, cx))
            .child(
                // A click nothing focusable takes (search fields and palettes do) returns
                // focus to the diff, so its keys keep working after clicking around.
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, cx.listener(keys_to_diff))
                    .on_mouse_down(MouseButton::Right, cx.listener(keys_to_diff))
                    .child(self.render_title_bar(window, cx))
                    .child(body),
            )
            .when_some(self.settings.clone(), |d, s| d.child(s))
            .when_some(self.switcher.clone(), |d, s| d.child(s))
            .when_some(self.keys.clone(), |d, k| d.child(k))
            .map(|d| {
                #[cfg(feature = "dev-tools")]
                let d = d.children(self.gallery.clone());
                d
            })
    }
}


/// Two rows of text at the largest interface font, and room around them in the title bar.
const TAB_H: f32 = 38.;
/// How narrow tabs get before they scroll: `feature/` and the start of what follows.
const TAB_MIN_W: f32 = 168.;

/// [`TAB_MIN_W`], or the whole width of a tab with shorter names.
fn tab_min_width(file: bool, project: &SharedString, name: &SharedString, window: &Window) -> Pixels {
    let width = |text: &SharedString, size, weight| crate::ui::text_width(text.clone(), gpui::Font { weight, ..gpui::font(ui_font()) }, size, window);
    let slanted = gpui::Font { weight: FontWeight::MEDIUM, style: gpui::FontStyle::Italic, ..gpui::font(ui_font()) };
    // Slanted or not: keeping a tab doesn't move the others.
    let text = width(project, tx(SMALL), FontWeight::NORMAL)
        .max(width(name, tx(TEXT), FontWeight::MEDIUM))
        .max(crate::ui::text_width(name.clone(), slanted, tx(TEXT), window));
    // The mark, the close button, the gaps and the edges.
    (text.ceil() + px(if file { 77. } else { 71. })).min(px(TAB_MIN_W))
}

/// The fetch button's with the longest that it says, which is the room it has.
fn fetch_width(window: &Window) -> Pixels {
    let width = |text: &'static str| crate::ui::text_width(text, gpui::font(ui_font()), tx(TEXT), window);
    let note = ["88 min", "888 d", "failed"].map(width).into_iter().fold(px(0.), Pixels::max);
    // The icon, the gaps, the room at its ends and the edges.
    (width("Fetch") + px(6.) + note).max(width("Fetching")).ceil() + px(14. + 6. + 2. * 12. + 2.)
}

/// How long the ring around a tab just kept takes to fade.
pub const KEPT_RING: std::time::Duration = std::time::Duration::from_millis(700);

/// Around a tab that was just kept, for a moment.
fn kept_ring() -> impl IntoElement {
    let fade = gpui::Animation::new(KEPT_RING).with_easing(gpui::ease_in_out);
    gpui::AnimationExt::with_animation(div().debug_selector(|| "kept-ring".into()).absolute().inset_0().rounded_full().border_2().border_color(c(ACCENT)), "kept", fade, |d, t| d.opacity(1. - t))
}

/// What a tab says: the branch (or the file), and over it the repository, small. Beside them
/// the repository's colour, or the file's kind. A temporary one is slanted.
fn tab_label(file: Option<&str>, color: u32, project: SharedString, name: SharedString, on: bool, temporary: bool, repo_text: Tone) -> [AnyElement; 2] {
    let row = |text: SharedString| div().whitespace_nowrap().overflow_hidden().text_ellipsis().child(text);
    [
        match file {
            Some(path) => crate::file_tab::tab_glyph(path),
            None => crate::ui::repo_dot(color).into_any_element(),
        },
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(row(project).debug_selector(|| "tab-project".into()).text_size(tx(SMALL)).line_height(tx(12.)).text_color(c(repo_text)))
            .child(
                row(name)
                    .debug_selector(|| "tab-name".into())
                    .text_size(tx(TEXT))
                    .line_height(tx(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(temporary, |d| d.italic())
                    .text_color(c(match (on, temporary) {
                        (true, _) => FG_ON,
                        (_, true) => FG_MUTED,
                        _ => FG,
                    })),
            )
            .into_any_element(),
    ]
}

/// A tab being dragged to another place in the title bar (also what the drag shows).
#[derive(Clone)]
pub struct DraggedTab {
    ix: usize,
    color: u32,
    /// A file's path: its name is shown with its kind.
    file: Option<String>,
    project: SharedString,
    name: SharedString,
    temporary: bool,
}

impl Render for DraggedTab {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        glass::bar(div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(TAB_H))
            .max_w(px(270.))
            .px(px(14.))
            .opacity(0.9)
            .font_family(ui_font())
            .children(tab_label(self.file.as_deref(), self.color, self.project.clone(), self.name.clone(), true, self.temporary, FG_MUTED)))
    }
}

/// What reopening `rc` shows: its refs, or its comparison with the options it had.
pub fn recent_spec(rc: &Recent) -> TabSpec {
    let comparison = rc.comparison.or_else(|| (rc.preset != Preset::Custom).then(|| dv_core::compare::Comparison::new(rc.preset)));
    TabSpec {
        path: rc.path.clone(),
        branch: rc.branch.clone(),
        comparison: if rc.explicit.is_some() { None } else { comparison },
        explicit: rc.explicit.clone(),
        ..TabSpec::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn worktrees_whose_directory_is_gone_are_not_listed() {
        let tmp = std::env::temp_dir().join(format!("dv-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let main = tmp.join("main");
        std::fs::create_dir_all(&main).unwrap();
        let main = main.canonicalize().unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        std::fs::write(main.join("a"), "a\n").unwrap();
        git(&main, &["add", "."]);
        git(&main, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "a"]);
        git(&main, &["worktree", "add", "-q", "--detach", "../gone-detached"]);
        git(&main, &["worktree", "add", "-q", "-b", "feat", "../gone-branch"]);
        git(&main, &["worktree", "add", "-q", "-b", "kept", "../kept"]);
        std::fs::remove_dir_all(tmp.join("gone-detached")).unwrap();
        std::fs::remove_dir_all(tmp.join("gone-branch")).unwrap();

        let info = RepoInfo::load(&main).unwrap();
        let entry = RepoEntry {
            path: main.clone(),
            name: "main".into(),
            color: 0,
            collapsed: false,
            info: Some(info),
            dirty: HashMap::new(),
            error: None,
        };
        let listed: Vec<(String, Option<String>)> = entry
            .features(0)
            .into_iter()
            .map(|f| (f.branch, f.worktree.map(|w| w.file_name().unwrap().to_string_lossy().into_owned())))
            .collect();
        // The detached one is gone; `feat` is still a branch, read without its worktree.
        assert!(listed.iter().all(|(b, _)| b != "HEAD"), "{listed:?}");
        assert!(listed.contains(&("feat".to_owned(), None)), "{listed:?}");
        assert!(listed.contains(&("kept".to_owned(), Some("kept".to_owned()))), "{listed:?}");
        assert!(listed.contains(&("main".to_owned(), Some("main".to_owned()))), "{listed:?}");
        std::fs::remove_dir_all(tmp).unwrap();
    }
}

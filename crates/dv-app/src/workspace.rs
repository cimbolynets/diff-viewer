//! The window: repositories in the workspace sidebar, one review per tab, the title bar
//! and the ⌘K switcher.

use crate::actions::*;
use crate::persist::{self, Recent, RepoState, State, WindowState};
use crate::review::{FetchState, Review, ReviewEvent, TabSpec, app_icon, icon_button};
use crate::sidebar::Sidebar;
use crate::switcher::{SwitchEntry, Switcher, SwitcherEvent};
use crate::theme::*;
use dv_core::RepoInfo;
use dv_core::compare::Preset;
use dv_core::repo::{self, Head};
use gpui::{
    AnyView, AppContext, ClickEvent, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName, InteractiveElementExt};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Colours handed to repositories in the order they are added.
const REPO_COLORS: [u32; 8] = [0x5aa9ff, 0xffb340, 0xc49bff, 0x5fd17a, 0xff8a80, 0x6bdfff, 0xf2a7d6, 0xd9c97c];

/// What a tab reviews, independent of how: a worktree, or a branch without one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FeatureKey {
    /// The repository's main root.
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
    pub main_worktree: bool,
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

impl RepoEntry {
    fn main_root(&self) -> &Path {
        self.info.as_ref().map(|i| i.main_root.as_path()).unwrap_or(&self.path)
    }

    /// Worktrees first, then branches without one, newest first; the base branch last.
    pub fn features(&self, repo: usize) -> Vec<Feature> {
        let Some(info) = &self.info else { return Vec::new() };
        let main_root = info.main_root.clone();
        let base = info.base.as_deref();
        let branch = |name: &str| info.branches.iter().find(|b| b.name == name);
        let mut out: Vec<(i64, bool, Feature)> = Vec::new();
        for w in &info.worktrees {
            let (name, detached) = match &w.head {
                Head::Branch(b) | Head::Unborn(b) => (b.clone(), false),
                Head::Detached(sha) => (format!("HEAD@{}", &sha[..sha.len().min(7)]), true),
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
                    main_worktree: w.is_main,
                    dirty: self.dirty.get(&w.path).copied().unwrap_or(0),
                    ahead: b.map_or(0, |b| b.ahead_base),
                    behind: b.map_or(0, |b| b.behind_base),
                    key: FeatureKey { repo: main_root.clone(), worktree: Some(w.path.clone()), branch: name },
                },
            ));
        }
        for b in info.branches.iter().filter(|b| b.worktree.is_none()) {
            out.push((
                b.time,
                Some(b.name.as_str()) == base,
                Feature {
                    repo,
                    branch: b.name.clone(),
                    detached: false,
                    worktree: None,
                    main_worktree: false,
                    dirty: 0,
                    ahead: b.ahead_base,
                    behind: b.behind_base,
                    key: FeatureKey { repo: main_root.clone(), worktree: None, branch: b.name.clone() },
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
    if let Some(home) = std::env::var_os("HOME")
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
    pub sidebar_open: bool,
    pub one_file: bool,
    pub split: bool,
    pub recents: Vec<Recent>,
    /// Feature of the active tab, once its repository is read.
    pub active_key: Option<FeatureKey>,
    window: Option<WindowState>,
    /// Repositories are read after the first diff loads.
    refresh_pending: bool,
    sidebar: Entity<Sidebar>,
    switcher: Option<Entity<Switcher>>,
    state_path: PathBuf,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(state: State, open: Option<TabSpec>, window: &mut Window, cx: &mut Context<Self>) -> Workspace {
        let weak = cx.weak_entity();
        let sidebar = cx.new(|_| Sidebar::new(weak));
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.refresh_repos(cx);
            }
        });
        let bounds = cx.observe_window_bounds(window, |this, window, _| this.window = Some(window_state(window)));
        let quit = cx.on_app_quit(|this, cx| {
            this.save(cx);
            async {}
        });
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
            sidebar_open: state.sidebar,
            one_file: state.one_file,
            split: state.split,
            recents: state.recents.clone(),
            window: Some(window_state(window)),
            refresh_pending: false,
            active_key: None,
            sidebar,
            switcher: None,
            state_path: persist::dir().join("workspace.json"),
            focus: cx.focus_handle(),
            _subscriptions: vec![activation, bounds, quit],
        };
        for t in &state.tabs {
            let spec = TabSpec::from_state(t);
            let review = ws.make_review(spec, false, window, cx);
            ws.tabs.push(review);
        }
        ws.active = state.active.min(ws.tabs.len().saturating_sub(1));
        match open {
            Some(spec) => ws.open(spec, None, false, true, window, cx),
            None if !ws.tabs.is_empty() => ws.activate(ws.active, window, cx),
            None => window.focus(&ws.focus, cx),
        }
        // Reading every repository competes with the first diff; wait for it.
        if ws.tabs.is_empty() {
            ws.refresh_repos(cx);
        } else {
            ws.refresh_pending = true;
        }
        ws
    }

    fn make_review(&mut self, spec: TabSpec, load: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<Review> {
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
        let sub = cx.subscribe_in(&review, window, Self::on_review_event);
        self._subscriptions.push(sub);
        review
    }

    pub fn active_review(&self) -> Option<&Entity<Review>> {
        self.tabs.get(self.active)
    }

    #[cfg(feature = "dev-tools")]
    pub fn switcher(&self) -> Option<&Entity<Switcher>> {
        self.switcher.as_ref()
    }

    // ---- tabs --------------------------------------------------------------------------

    /// Shows `spec`: in a tab that already reviews `key` (unless `new_tab`), else in the
    /// active tab, else in a new one.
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
                match &key {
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
        if new_tab || self.tabs.is_empty() {
            self.tabs.push(review);
            self.activate(self.tabs.len() - 1, window, cx);
        } else {
            self.tabs[self.active] = review;
            self.activate(self.active, window, cx);
        }
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.tabs.get(ix).cloned() else { return };
        self.active = ix;
        review.update(cx, |r, cx| r.ensure_loaded(cx));
        let r = review.read(cx);
        self.active_key = r.feature_key();
        window.focus(&r.diff_focus.clone(), cx);
        self.save(cx);
        cx.notify();
    }

    pub fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.tabs.remove(ix);
        if self.tabs.is_empty() {
            self.active = 0;
            self.active_key = None;
            window.focus(&self.focus, cx);
            self.save(cx);
            cx.notify();
        } else {
            let next = if ix < self.active || self.active >= self.tabs.len() { self.active.saturating_sub(1) } else { self.active };
            self.activate(next.min(self.tabs.len() - 1), window, cx);
        }
    }

    fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len();
        if n > 1 {
            let next = if forward { (self.active + 1) % n } else { (self.active + n - 1) % n };
            self.activate(next, window, cx);
        }
    }

    fn on_review_event(&mut self, review: &Entity<Review>, ev: &ReviewEvent, _: &mut Window, cx: &mut Context<Self>) {
        let is_active = self.active_review() == Some(review);
        match ev {
            ReviewEvent::Loaded { first } => {
                let (info, key) = {
                    let r = review.read(cx);
                    (r.info.clone(), r.feature_key())
                };
                if is_active {
                    self.active_key = key;
                }
                if let Some(info) = info {
                    if *first {
                        self.adopt_repo(info, cx);
                    } else if let Some(r) = self.repos.iter_mut().find(|r| r.main_root() == info.main_root) {
                        r.info = Some(info);
                    }
                }
                self.remember(review, cx);
            }
            ReviewEvent::ComparisonChanged => self.remember(review, cx),
            ReviewEvent::Fetched => self.refresh_repos(cx),
            ReviewEvent::LayoutChanged => {}
            ReviewEvent::DiffLoaded => {
                // Startup: the sidebar's repositories are read once the first diff is up.
                if std::mem::take(&mut self.refresh_pending) {
                    self.refresh_repos(cx);
                }
            }
        }
        self.save(cx);
        cx.notify();
    }

    /// Records the review's comparison in the recent list.
    fn remember(&mut self, review: &Entity<Review>, cx: &mut Context<Self>) {
        let r = review.read(cx);
        let (Some(info), Some(subject)) = (&r.info, &r.subject) else { return };
        let preset = if r.explicit.is_some() { Preset::Custom } else { r.cmp.preset };
        let state = r.tab_state();
        State::push_recent(
            &mut self.recents,
            Recent {
                repo: info.main_root.clone(),
                path: state.path,
                branch: state.branch,
                label: format!("{} › {}", info.name, subject.branch),
                preset,
                at: persist::now(),
            },
        );
    }

    // ---- repositories ------------------------------------------------------------------

    /// Adds the repository of `info` to the sidebar if it isn't there, and takes the
    /// fresh info either way.
    fn adopt_repo(&mut self, info: RepoInfo, cx: &mut Context<Self>) {
        if let Some(r) = self.repos.iter_mut().find(|r| r.main_root() == info.main_root || r.path == info.root) {
            r.name = info.name.clone().into();
            if r.info.is_none() {
                r.info = Some(info);
                self.refresh_repos(cx);
            }
            return;
        }
        let color = REPO_COLORS
            .iter()
            .copied()
            .find(|c| !self.repos.iter().any(|r| r.color == *c))
            .unwrap_or(REPO_COLORS[self.repos.len() % REPO_COLORS.len()]);
        self.repos.push(RepoEntry {
            path: info.root.clone(),
            name: info.name.clone().into(),
            color,
            collapsed: false,
            info: Some(info),
            dirty: HashMap::new(),
            error: None,
        });
        self.refresh_repos(cx);
    }

    pub fn repo_color(&self, main_root: &Path) -> u32 {
        self.repos.iter().find(|r| r.main_root() == main_root).map_or(0x5aa9ff, |r| r.color)
    }

    /// Re-reads every repository (branches, worktrees, uncommitted counts) off the UI thread.
    pub fn refresh_repos(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self.repos.iter().map(|r| r.path.clone()).collect();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    paths
                        .into_iter()
                        .map(|p| {
                            let info = RepoInfo::load(&p);
                            let dirty: HashMap<PathBuf, usize> = match &info {
                                Ok(i) => i
                                    .worktrees
                                    .iter()
                                    .filter(|w| !w.prunable)
                                    .map(|w| (w.path.clone(), repo::status(&w.path).map_or(0, |s| s.len())))
                                    .collect(),
                                Err(_) => HashMap::new(),
                            };
                            (p, info, dirty)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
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
                this.repos.retain(|r| seen.insert(r.main_root().to_owned()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn prompt_add_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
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

    /// Drops a repository from the sidebar (tabs on it stay open).
    pub fn remove_repo(&mut self, repo: usize, cx: &mut Context<Self>) {
        if repo < self.repos.len() {
            self.repos.remove(repo);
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

    pub fn set_one_file(&mut self, on: bool, cx: &mut Context<Self>) {
        self.one_file = on;
        for t in self.tabs.clone() {
            t.update(cx, |r, cx| r.set_one_file(on, cx));
        }
        self.save(cx);
        cx.notify();
    }

    pub fn set_split(&mut self, on: bool, cx: &mut Context<Self>) {
        self.split = on;
        for t in self.tabs.clone() {
            t.update(cx, |r, cx| r.set_split(on, cx));
        }
        self.save(cx);
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        self.save(cx);
        cx.notify();
    }

    // ---- switcher ----------------------------------------------------------------------

    pub fn open_switcher(&mut self, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        let sub = cx.subscribe_in(&switcher, window, |this, _, ev: &SwitcherEvent, window, cx| {
            this.switcher = None;
            match ev {
                SwitcherEvent::Feature(f, new_tab) => this.open_feature(f, *new_tab, window, cx),
                SwitcherEvent::Recent(rc, new_tab) => {
                    let spec = TabSpec {
                        path: rc.path.clone(),
                        branch: rc.branch.clone(),
                        comparison: (rc.preset != Preset::Custom).then(|| dv_core::compare::Comparison::new(rc.preset)),
                        ..TabSpec::default()
                    };
                    this.open(spec, None, *new_tab, true, window, cx);
                }
                SwitcherEvent::Dismissed => this.focus_active(window, cx),
            }
            cx.notify();
        });
        self._subscriptions.push(sub);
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
            tabs: self.tabs.iter().map(|t| t.read(cx).tab_state()).collect(),
            active: self.active,
            sidebar: self.sidebar_open,
            one_file: self.one_file,
            split: self.split,
            recents: self.recents.clone(),
            window: self.window,
        }
    }

    pub fn save(&self, cx: &gpui::App) {
        if let Err(e) = self.state(cx).save(&self.state_path) {
            eprintln!("dv: can't save {}: {e}", self.state_path.display());
        }
    }

    // ---- rendering ---------------------------------------------------------------------

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<gpui::AnyElement> = self.tabs.iter().enumerate().map(|(i, t)| {
            let r = t.read(cx);
            let on = i == self.active;
            let color = match (&r.info, &r.title_repo) {
                (Some(info), _) => self.repo_color(&info.main_root),
                (None, Some(repo)) => self.repo_color(repo),
                _ => 0x8a8a94,
            };
            let project = if r.project.is_empty() { SharedString::from(r.spec_name()) } else { r.project.clone() };
            div()
                .id(crate::diff_pane::eid("tab", i))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(30.))
                .min_w(px(60.))
                .max_w(px(250.))
                .px(px(12.))
                .rounded(px(7.))
                .border_1()
                .border_color(if on { c(CHIP_BORDER) } else { ca(0) })
                .bg(if on { c(WINDOW_BG) } else { ca(0) })
                .text_size(px(12.5))
                .whitespace_nowrap()
                .overflow_hidden()
                .cursor_pointer()
                .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff0d))))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(i, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.activate(i, window, cx)))
                .child(div().size(px(8.)).flex_none().rounded(px(4.)).bg(c(color)))
                .child(div().flex_none().text_color(c(FG_DIM)).child(project))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(if on { 0xffffff } else { FG_MUTED }))
                        .child(r.branch.clone()),
                )
                .into_any_element()
        }).collect();
        let fetch_state = self.active_review().map(|r| r.read(cx)).filter(|r| r.info.as_ref().is_some_and(|i| i.remote.is_some())).map(|r| r.fetch.clone());
        let fetch = fetch_state.map(|f| self.render_fetch_button(&f, cx));
        div()
            .id("title-bar")
            .h(px(TITLE_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(86.))
            .pr(px(12.))
            .bg(c(TITLE_BG))
            .border_b_1()
            .border_color(c(BORDER))
            .on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count == 1 {
                    window.start_window_move();
                }
            })
            .on_double_click(|_, window, _| window.titlebar_double_click())
            .child(
                icon_button("toggle-sidebar", app_icon("panel-left"), "Toggle workspace sidebar (⌘0)")
                    .when(self.sidebar_open, |d| d.bg(ca(0xffffff14)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_sidebar(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .ml(px(8.))
                    .min_w_0()
                    .overflow_hidden()
                    .children(tabs)
                    .child(
                        icon_button("new-tab", Icon::new(IconName::Plus), "New tab (⌘T)")
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_switcher(true, window, cx))),
                    ),
            )
            .child(div().flex_1())
            .children(fetch)
            .when(!self.tabs.is_empty(), |d| {
                let seg = |id: &'static str, icon: &str, on: bool| {
                    div()
                        .id(id)
                        .w(px(30.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .bg(if on { c(SEGMENT_ON) } else { ca(0) })
                        .text_color(c(if on { 0xffffff } else { FG_MUTED }))
                        .cursor_pointer()
                        .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff0f))))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(app_icon(icon).size(px(15.)))
                };
                d.child(
                    div()
                        .flex()
                        .gap(px(2.))
                        .p(px(2.))
                        .ml(px(6.))
                        .rounded(px(7.))
                        .bg(c(0x222225))
                        .border_1()
                        .border_color(c(BORDER))
                        .child(
                            seg("layout-scroll", "layout-scroll", !self.one_file)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_one_file(false, cx))),
                        )
                        .child(
                            seg("layout-file", "layout-file", self.one_file)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_one_file(true, cx))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(2.))
                        .p(px(2.))
                        .ml(px(6.))
                        .rounded(px(7.))
                        .bg(c(0x222225))
                        .border_1()
                        .border_color(c(BORDER))
                        .child(
                            seg("view-unified", "view-unified", !self.split)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_split(false, cx))),
                        )
                        .child(
                            seg("view-split", "view-split", self.split)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_split(true, cx))),
                        ),
                )
            })
            .when(!self.tabs.is_empty(), |d| {
                d.child(
                    icon_button("go-to-file", Icon::new(IconName::Search), "Go to file (⌘P)")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if let Some(r) = this.active_review().cloned() {
                                r.update(cx, |r, cx| r.open_palette(false, window, cx));
                            }
                        })),
                )
            })
    }

    fn render_fetch_button(&self, fetch: &FetchState, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (label, note): (&str, String) = match fetch {
            FetchState::Running => ("Fetching", String::new()),
            FetchState::Failed(_) => ("Fetch", "failed".to_owned()),
            FetchState::Idle(Some(t)) => ("Fetch", crate::compare_bar::ago(*t)),
            FetchState::Idle(None) => ("Fetch", String::new()),
        };
        let failed = matches!(fetch, FetchState::Failed(_));
        div()
            .id("fetch")
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(6.))
            .border_1()
            .border_color(c(CHIP_BORDER))
            .bg(c(0x333338))
            .text_size(px(12.5))
            .cursor_pointer()
            .hover(|s| s.bg(c(0x3a3a40)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(app_icon("download").size(px(14.)).text_color(c(FG_MUTED)))
            .child(label)
            .when(!note.is_empty(), |d| d.child(div().text_color(c(if failed { FG_DEL } else { FG_DIM })).child(note)))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(r) = this.active_review().cloned() {
                    r.update(cx, |r, cx| r.fetch(cx));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .text_size(px(13.))
            .text_color(c(FG_FAINT))
            .child(
                div()
                    .id("empty-add")
                    .h(px(30.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(c(CHIP_BORDER))
                    .bg(c(BUTTON_BG))
                    .text_color(c(FG))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(0x333338)))
                    .child(Icon::new(IconName::Plus).size(px(14.)))
                    .child("Add repository…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.prompt_add_repo(window, cx))),
            )
            .when(!self.repos.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(crate::review::kbd("⌘K"))
                        .child("Open a branch or worktree"),
                )
            })
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.active_review() {
            Some(r) => div().flex_1().min_h_0().flex().child(r.clone()),
            None => div().flex_1().min_h_0().flex().child(self.sidebar.clone()).child(self.render_empty(cx)),
        };
        div()
            .id("workspace")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(WINDOW_BG))
            .text_color(c(FG))
            .font_family(UI_FONT)
            .text_size(px(13.))
            .key_context(WORKSPACE)
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_switcher(true, window, cx)))
            .on_action(cx.listener(|this, _: &OpenSwitcher, window, cx| this.open_switcher(false, window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_tab(this.active, window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(true, window, cx)))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| this.step_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &AddRepository, window, cx| this.prompt_add_repo(window, cx)))
            .on_action(cx.listener(|this, _: &LayoutOneFile, _, cx| this.set_one_file(true, cx)))
            .on_action(cx.listener(|this, _: &LayoutScroll, _, cx| this.set_one_file(false, cx)))
            .on_action(cx.listener(|this, _: &ViewUnified, _, cx| this.set_split(false, cx)))
            .on_action(cx.listener(|this, _: &ViewSplit, _, cx| this.set_split(true, cx)))
            .child(self.render_title_bar(cx))
            .child(body)
            .when_some(self.switcher.clone(), |d, s| d.child(s))
    }
}

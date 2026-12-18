//! A review: one comparison of one feature (a worktree, or a branch without one), shown
//! in a tab.

use crate::actions::*;
use crate::assets::icon;
use crate::diff_pane;
use crate::palette::{Palette, PaletteEvent};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::compare::{Comparison, Loc, Preset, Subject};
use dv_core::repo::{self, RepoInfo};
use dv_core::search::{SearchOptions, SearchResult, search};
use dv_core::tree::{FileTree, TreeRow};
use dv_core::doc::{Layout as DocLayout, NO_ROW};
use crate::commits_view::{CommitsState, Panel, Selection};
use dv_core::{DiffDocument, DiffSpec, Match, Repo, RowKind, Target};
use crate::persist::{Explicit, TabState, TabTitle};
use crate::workspace::FeatureKey;
use gpui::{
    AnyView, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, SharedString, Styled, Subscription, Window, div, point, prelude::FluentBuilder, px,
};
use gpui_component::Icon;
use gpui_component::input::{InputEvent, InputState};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What a tab opens: where, and optionally which branch and comparison.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabSpec {
    /// A directory in the worktree to review (or to read a branch from).
    pub path: PathBuf,
    /// Review this branch instead of the worktree's checked-out one.
    pub branch: Option<String>,
    /// Start with this comparison (if its preset is available).
    pub comparison: Option<Comparison>,
    /// Explicit refs instead of a preset.
    pub explicit: Option<DiffSpec>,
    /// Label to show until the repository is read.
    pub title: Option<TabTitle>,
    /// The diff the tab showed last time (see [`TabState::last`]).
    pub last: Option<DiffSpec>,
}

impl TabSpec {
    pub fn from_state(t: &TabState) -> TabSpec {
        TabSpec {
            path: t.path.clone(),
            branch: t.branch.clone(),
            comparison: t.comparison,
            explicit: t.explicit.as_ref().map(Explicit::spec),
            title: t.title.clone(),
            last: t.last.as_ref().map(Explicit::spec),
        }
    }
}

pub enum ReviewEvent {
    /// The repository was read: project, branch and comparison are known. `first`: the
    /// tab's first read (opening it adds its repository to the workspace).
    Loaded { first: bool },
    ComparisonChanged,
    Fetched,
    /// One-file or split mode changed (the title bar shows them).
    LayoutChanged,
    /// The comparison's diff was loaded (or failed to).
    DiffLoaded,
}

pub enum LoadState {
    Loading,
    Ready,
    Failed(SharedString),
}

#[derive(Clone)]
pub enum FetchState {
    /// When the remote was last fetched, if known.
    Idle(Option<SystemTime>),
    Running,
    Failed(SharedString),
}

pub struct Review {
    /// The directory the review was opened in.
    pub repo: Repo,
    branch_override: Option<String>,
    /// The diff the tab showed last session, loaded first on start.
    last_spec: Option<DiffSpec>,
    /// The diff being loaded or shown (the comparison's, not a single commit's).
    pub loaded_spec: Option<DiffSpec>,
    /// Repository of the saved title, until the repository is read.
    pub title_repo: Option<PathBuf>,
    /// Comparison asked for when the tab was opened, applied once the repository is read.
    initial: Option<Comparison>,
    /// File (and line) to show once the diff is loaded.
    pending_target: Option<(String, Option<u32>)>,
    started: bool,
    sidebar: AnyView,
    /// One file at a time instead of all files in one scroll.
    pub one_file: bool,
    /// Old and new side by side.
    pub split: bool,
    /// The file shown in one-file mode.
    pub view_file: usize,
    pub ruler: crate::ruler::Ruler,
    /// A short message in the status bar (e.g. the editor failed to start).
    pub notice: Option<SharedString>,
    pub project: SharedString,
    pub branch: SharedString,
    pub info: Option<RepoInfo>,
    pub subject: Option<Subject>,
    pub cmp: Comparison,
    /// Refs given on the command line, used instead of a preset.
    pub explicit: Option<DiffSpec>,
    /// Uncommitted files in the worktree.
    pub dirty: usize,
    /// Short sha of the merge base of the current comparison.
    pub merge_base: Option<SharedString>,
    pub fetch: FetchState,
    pub compare_open: bool,
    pub state: LoadState,
    pub doc: Option<DiffDocument>,
    /// Files or commits in the side panel.
    pub panel: Panel,
    pub commits: CommitsState,
    /// What the user picked in the commits panel, and what the diff shows (they differ
    /// while a commit loads).
    pub selection: Selection,
    pub shown: Selection,
    /// The whole comparison's document (and scroll) while a commit is shown.
    pub stash: Option<(DiffDocument, f32)>,
    pub select_generation: u64,
    /// Search in the Commits tab: the selected commit or all of them.
    pub commit_scope: crate::commit_search::CommitScope,
    pub all_hits: Option<crate::commit_search::AllHits>,
    pub hits_generation: u64,
    /// Every commit's patch (oldest first), for the comparison of that generation.
    pub patches: Option<(u64, std::sync::Arc<Vec<std::sync::Arc<dv_core::model::Diff>>>)>,
    /// Match to show once the commit being loaded is shown.
    pub pending_match: Option<Match>,
    /// Bumped whenever another document is shown (file indices change meaning).
    pub doc_serial: u64,
    /// New-side text of files, for showing more context.
    pub file_texts: HashMap<usize, crate::context::FileText>,
    /// Context asked for before the file's text was read: (file, gap, count).
    pub pending_reveals: Vec<(usize, usize, Option<u32>)>,
    /// Files with nothing hidden after their last hunk.
    pub trailing_done: HashSet<usize>,
    /// Rows with the "more lines below" strip (sorted).
    pub trailing: Vec<u32>,
    /// Positions of the diff rows.
    pub layout: Layout,
    pub tree: Option<FileTree>,
    pub tree_rows: Vec<TreeRow>,
    pub tree_layout: Layout,
    pub collapsed_dirs: HashSet<String>,
    pub search_input: Entity<InputState>,
    pub query: String,
    pub search_opts: SearchOptions,
    pub search: SearchResult,
    pub search_error: bool,
    pub current_match: Option<usize>,
    /// Side panel rows while searching: a header per file, then its matches.
    pub results_layout: Layout,
    /// Row of each file header in the results list.
    pub result_headers: Vec<u32>,
    pub diff_scroll: ScrollHandle,
    pub side_scroll: ScrollHandle,
    pub diff_focus: FocusHandle,
    pub palette: Option<Entity<Palette>>,
    pub(crate) generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl Review {
    /// A review of `spec`; reading starts now when `load`, else on [`Review::ensure_loaded`].
    pub fn new(spec: TabSpec, load: bool, sidebar: AnyView, window: &mut Window, cx: &mut Context<Self>) -> Review {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search diff").clean_on_escape());
        let subs = vec![cx.subscribe_in(&search_input, window, Self::on_search_input)];
        let diff_focus = cx.focus_handle();
        let explicit = spec.explicit.clone();
        let title = spec.title.clone();
        let mut review = Review {
            title_repo: title.as_ref().map(|t| t.repo.clone()),
            last_spec: spec.last.clone(),
            loaded_spec: None,
            repo: Repo::new(spec.path.clone()),
            branch_override: spec.branch.clone(),
            initial: spec.comparison,
            pending_target: None,
            started: false,
            sidebar,
            one_file: false,
            split: false,
            panel: Panel::Files,
            commits: CommitsState::Loading,
            selection: Selection::All,
            shown: Selection::All,
            stash: None,
            select_generation: 0,
            commit_scope: Default::default(),
            all_hits: None,
            hits_generation: 0,
            patches: None,
            pending_match: None,
            doc_serial: 0,
            file_texts: HashMap::new(),
            pending_reveals: Vec::new(),
            trailing_done: HashSet::new(),
            trailing: Vec::new(),
            view_file: 0,
            ruler: crate::ruler::Ruler::default(),
            notice: None,
            project: title.as_ref().map(|t| SharedString::from(t.project.clone())).unwrap_or_default(),
            branch: title.as_ref().map(|t| SharedString::from(t.branch.clone())).unwrap_or_default(),
            info: None,
            subject: None,
            cmp: Comparison::new(Preset::Uncommitted),
            explicit,
            dirty: 0,
            merge_base: None,
            fetch: FetchState::Idle(None),
            compare_open: false,
            state: LoadState::Loading,
            doc: None,
            layout: Layout::default(),
            tree: None,
            tree_rows: Vec::new(),
            tree_layout: Layout::default(),
            collapsed_dirs: HashSet::new(),
            search_input,
            query: String::new(),
            search_opts: SearchOptions::default(),
            search: SearchResult::default(),
            search_error: false,
            current_match: None,
            results_layout: Layout::default(),
            result_headers: Vec::new(),
            diff_scroll: ScrollHandle::new(),
            side_scroll: ScrollHandle::new(),
            diff_focus,
            palette: None,
            generation: 0,
            _subscriptions: subs,
        };
        if load {
            review.ensure_loaded(cx);
        }
        review
    }

    #[cfg(feature = "dev-tools")]
    pub fn started(&self) -> bool {
        self.started
    }

    /// Starts reading the repository if that hasn't happened yet.
    pub fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if !self.started {
            self.started = true;
            // Start on the diff it showed last (or the refs it was given) while the
            // repository is read; `load_repo` reloads only if the comparison differs.
            if let Some(spec) = self.explicit.clone().or_else(|| self.last_spec.clone()) {
                self.load_doc(spec, cx);
            }
            self.load_repo(true, cx);
        }
    }

    /// Re-targets an open tab: a new comparison and/or a file to show.
    pub fn apply(&mut self, spec: &TabSpec, cx: &mut Context<Self>) {
        if let Some(e) = &spec.explicit {
            self.explicit = Some(e.clone());
            if self.subject.is_some() {
                self.reload(cx);
            }
        } else if let Some(cmp) = spec.comparison {
            if self.subject.as_ref().is_some_and(|s| s.is_available(cmp.preset)) {
                self.set_comparison(cmp, cx);
            } else {
                self.initial = Some(cmp);
            }
        }
    }

    /// Shows `path` (and `line`, new side) once the diff is loaded.
    pub fn show_file(&mut self, path: String, line: Option<u32>, cx: &mut Context<Self>) {
        self.pending_target = Some((path, line));
        if self.doc.is_some() {
            self.apply_pending_target(cx);
        }
    }

    fn apply_pending_target(&mut self, cx: &mut Context<Self>) {
        let Some((path, line)) = self.pending_target.take() else { return };
        let Some(doc) = &self.doc else { return };
        let Some(file) = doc.diff.files.iter().position(|f| f.path() == path || f.old_path.as_deref() == Some(&path)) else {
            return;
        };
        let target_line = line.and_then(|n| {
            let r = doc.diff.files[file].line_range();
            (r.start..r.end).find(|&li| doc.diff.lines[li as usize].new_no == n)
        });
        match target_line {
            Some(li) => {
                let row = self.doc.as_mut().map(|d| d.reveal_line(li)).unwrap_or(0);
                self.rows_changed();
                self.reveal_row(row as usize);
                cx.notify();
            }
            None => self.go_to_file(file, cx),
        }
    }

    pub fn spec_path(&self) -> &Path {
        self.repo.path()
    }

    pub fn branch_override(&self) -> Option<&str> {
        self.branch_override.as_deref()
    }

    /// Directory name, for a tab whose repository isn't read yet.
    pub fn spec_name(&self) -> String {
        self.repo.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The worktree or branch this tab reviews, once the repository is read.
    pub fn feature_key(&self) -> Option<FeatureKey> {
        let info = self.info.as_ref()?;
        let subject = self.subject.as_ref()?;
        Some(if subject.checked_out {
            let branch = match &info.head {
                dv_core::Head::Detached(sha) => format!("HEAD@{}", &sha[..sha.len().min(7)]),
                _ => subject.branch.clone(),
            };
            FeatureKey { repo: info.main_root.clone(), worktree: Some(info.root.clone()), branch }
        } else {
            FeatureKey { repo: info.main_root.clone(), worktree: None, branch: subject.branch.clone() }
        })
    }

    pub fn tab_state(&self) -> TabState {
        TabState {
            path: self.info.as_ref().map(|i| i.root.clone()).unwrap_or_else(|| self.repo.path().to_owned()),
            branch: self.branch_override.clone(),
            comparison: if self.subject.is_some() { Some(self.cmp) } else { self.initial },
            explicit: self.explicit.as_ref().map(Explicit::from_spec),
            last: match self.state {
                LoadState::Ready => self.loaded_spec.as_ref(),
                _ => self.last_spec.as_ref(),
            }
            .map(Explicit::from_spec),
            title: match (&self.info, &self.subject) {
                (Some(info), Some(subject)) => Some(TabTitle {
                    repo: info.main_root.clone(),
                    project: info.name.clone(),
                    branch: subject.branch.clone(),
                }),
                _ => self.title_repo.clone().map(|repo| TabTitle {
                    repo,
                    project: self.project.to_string(),
                    branch: self.branch.to_string(),
                }),
            },
        }
    }

    /// Reads the repository (branches, remotes, base, dirty files) in the background,
    /// then loads the diff. `first` picks the starting preset.
    pub fn load_repo(&mut self, first: bool, cx: &mut Context<Self>) {
        let path = self.repo.path().to_owned();
        let branch = self.branch_override.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let info = RepoInfo::load(&path)?;
                    let subject = match &branch {
                        Some(b) => Subject::for_branch(&info, b)?,
                        None => Subject::detect(&info)?,
                    };
                    let dirty = repo::status(&info.root).map(|s| s.len()).unwrap_or(0);
                    let fetched = repo::fetched_at(&Repo::new(&info.root));
                    Ok::<_, dv_core::GitError>((info, subject, dirty, fetched))
                })
                .await;
            this.update(cx, |this, cx| {
                match loaded {
                    Ok((info, subject, dirty, fetched)) => {
                        this.project = info.name.clone().into();
                        this.branch = subject.branch.clone().into();
                        this.dirty = dirty;
                        if let FetchState::Idle(_) = this.fetch {
                            this.fetch = FetchState::Idle(fetched);
                        }
                        if first {
                            this.cmp = match this.initial.take() {
                                Some(c) if subject.is_available(c.preset) => c,
                                _ => Comparison::new(subject.default_preset()),
                            };
                        }
                        this.info = Some(info);
                        this.subject = Some(subject);
                        if first && this.loaded_spec.is_some() && this.loaded_spec == this.spec() {
                            // Already loading (or showing) this diff; the dirty count is new.
                            this.commit_rows_changed();
                        } else {
                            this.reload(cx);
                        }
                        cx.emit(ReviewEvent::Loaded { first });
                    }
                    Err(e) => {
                        let msg = match e {
                            dv_core::GitError::Failed { stderr, .. } => stderr,
                            other => other.to_string(),
                        };
                        this.state = LoadState::Failed(msg.into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The diff the current comparison asks for.
    pub fn spec(&self) -> Option<DiffSpec> {
        if let Some(e) = &self.explicit {
            return Some(e.clone());
        }
        Some(self.cmp.spec(&self.subject.as_ref()?.ref_context()))
    }

    /// Loads the diff for the current comparison on a background thread.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(spec) = self.spec() {
            self.load_doc(spec, cx);
        }
    }

    /// Loads `spec`'s diff on a background thread, then the commits in its range.
    pub fn load_doc(&mut self, spec: DiffSpec, cx: &mut Context<Self>) {
        self.loaded_spec = Some(spec.clone());
        self.generation += 1;
        let generation = self.generation;
        self.state = LoadState::Loading;
        self.selection = Selection::All;
        self.shown = Selection::All;
        self.stash = None;
        self.select_generation += 1;
        self.all_hits = None;
        self.patches = None;
        self.commits = CommitsState::Loading;
        let commits_spec = spec.clone();
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let mb = match (&spec.target, spec.merge_base) {
                        (Target::Rev(t), true) => repo::merge_base(&repo, &spec.base, t).ok().flatten(),
                        (Target::WorkingTree, true) => repo::merge_base(&repo, &spec.base, "HEAD").ok().flatten(),
                        _ => None,
                    };
                    DiffDocument::load(&repo, &spec).map(|(doc, t)| (doc, mb, t))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match loaded {
                    Ok((doc, mb, _timings)) => {
                        #[cfg(feature = "bench")]
                        crate::bench_hook::loaded(_timings, doc.rows.len());
                        this.merge_base = mb.map(|s| s[..s.len().min(7)].to_owned().into());
                        if this.shown == Selection::All {
                            this.set_doc(doc);
                        } else {
                            // A commit was picked and loaded first: keep this for "All changes".
                            this.stash = Some((doc, 0.));
                        }
                        this.load_commits(&commits_spec, cx);
                        this.apply_pending_target(cx);
                    }
                    Err(_) if this.subject.is_none() => {
                        // Last session's diff, started before the repository was read: the
                        // comparison may resolve differently now, so let `load_repo` decide.
                        this.loaded_spec = None;
                        return;
                    }
                    Err(e) => {
                        let msg = match e {
                            dv_core::doc::LoadError::Git(dv_core::GitError::Failed { stderr, .. }) => stderr,
                            other => other.to_string(),
                        };
                        this.state = LoadState::Failed(msg.into());
                        this.doc = None;
                        this.commits = CommitsState::Failed("".into());
                    }
                }
                cx.emit(ReviewEvent::DiffLoaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn set_doc(&mut self, mut doc: DiffDocument) {
        doc.set_layout(if self.split { DocLayout::Split } else { DocLayout::Unified });
        let tree = FileTree::build(&doc.diff);
        self.tree_rows = tree.rows(&doc.diff, &self.collapsed_dirs);
        self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
        self.tree = Some(tree);
        self.view_file = doc.order.first().map_or(0, |&f| f as usize);
        self.doc_serial += 1;
        self.file_texts.clear();
        self.pending_reveals.clear();
        self.trailing_done.clear();
        self.doc = Some(doc);
        self.rows_changed();
        self.state = LoadState::Ready;
        self.diff_scroll.set_offset(point(px(0.), px(0.)));
        self.rerun_search();
    }


    // ---- comparison ------------------------------------------------------------------

    pub fn set_comparison(&mut self, cmp: Comparison, cx: &mut Context<Self>) {
        if cmp != self.cmp || self.explicit.is_some() {
            self.cmp = cmp;
            self.explicit = None;
            self.reload(cx);
            cx.emit(ReviewEvent::ComparisonChanged);
        }
        cx.notify();
    }

    pub fn pick_preset(&mut self, preset: Preset, cx: &mut Context<Self>) {
        if self.subject.as_ref().is_some_and(|s| s.is_available(preset)) {
            let cmp = self.cmp.with_preset(preset);
            self.set_comparison(cmp, cx);
        }
    }

    pub fn toggle_loc(&mut self, base: bool, cx: &mut Context<Self>) {
        let Some(subject) = &self.subject else { return };
        let ctx = subject.ref_context();
        let cmp = if base { self.cmp.toggle_base_loc(&ctx) } else { self.cmp.toggle_target_loc(&ctx) };
        self.set_comparison(cmp, cx);
    }

    pub fn set_loc(&mut self, base: bool, loc: Loc, cx: &mut Context<Self>) {
        let Some(subject) = &self.subject else { return };
        let ctx = subject.ref_context();
        let cmp = if base { self.cmp.set_base_loc(&ctx, loc) } else { self.cmp.set_target_loc(&ctx, loc) };
        self.set_comparison(cmp, cx);
    }

    pub fn set_merge_base(&mut self, merge_base: bool, cx: &mut Context<Self>) {
        let cmp = Comparison { merge_base, ..self.cmp };
        self.set_comparison(cmp, cx);
    }

    pub fn swap(&mut self, cx: &mut Context<Self>) {
        if self.cmp.can_swap() {
            let cmp = Comparison { swapped: !self.cmp.swapped, ..self.cmp };
            self.set_comparison(cmp, cx);
        }
    }

    pub fn toggle_wip(&mut self, cx: &mut Context<Self>) {
        let cmp = Comparison { include_wip: !self.cmp.include_wip, ..self.cmp };
        self.set_comparison(cmp, cx);
    }

    pub fn toggle_compare(&mut self, cx: &mut Context<Self>) {
        self.compare_open = !self.compare_open;
        cx.notify();
    }

    /// `git fetch` of the remote, then a fresh look at the refs and the diff.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(remote) = self.info.as_ref().and_then(|i| i.remote.clone()) else { return };
        if matches!(self.fetch, FetchState::Running) {
            return;
        }
        self.fetch = FetchState::Running;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { repo::fetch(&repo, &remote) }).await;
            this.update(cx, |this, cx| {
                this.fetch = match done {
                    // The real time arrives with the reload below (FETCH_HEAD).
                    Ok(()) => FetchState::Idle(Some(SystemTime::now())),
                    Err(dv_core::GitError::Failed { stderr, .. }) => {
                        FetchState::Failed(stderr.lines().last().unwrap_or("").to_owned().into())
                    }
                    Err(e) => FetchState::Failed(e.to_string().into()),
                };
                this.load_repo(false, cx);
                cx.emit(ReviewEvent::Fetched);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Call after folding changed the document's rows.
    pub fn rows_changed(&mut self) {
        if let Some(doc) = &self.doc {
            self.trailing = crate::context::trailing_rows(doc, &self.trailing_done);
            self.layout = diff_pane::layout(doc, self.one_file.then_some(self.view_file), &self.trailing);
        }
    }

    /// All files in one scroll, or one file at a time (starting with the current one).
    pub fn set_one_file(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.one_file {
            return;
        }
        let file = self.current_file();
        self.one_file = on;
        if let Some(f) = file {
            self.view_file = f;
        }
        self.rows_changed();
        if let Some(f) = file {
            self.go_to_file(f, cx);
        }
        cx.emit(ReviewEvent::LayoutChanged);
        cx.notify();
    }

    /// Side by side or unified, keeping the line at the top of the viewport in place.
    pub fn set_split(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.split {
            return;
        }
        self.split = on;
        let scroll = self.scroll_y();
        let top = self.top_row();
        let only = self.one_file.then_some(self.view_file);
        let Some(doc) = self.doc.as_mut() else {
            cx.emit(ReviewEvent::LayoutChanged);
            return;
        };
        // The first line row at or below the top, and where it sits relative to the viewport.
        let anchor = doc.rows[top..]
            .iter()
            .position(|r| r.kind == RowKind::Line)
            .and_then(|k| Some((doc.rows[top + k].line()?, self.layout.top(top + k) - scroll)));
        doc.set_layout(if on { DocLayout::Split } else { DocLayout::Unified });
        self.trailing = crate::context::trailing_rows(doc, &self.trailing_done);
        self.layout = diff_pane::layout(doc, only, &self.trailing);
        let y = match anchor.and_then(|(line, offset)| Some(self.layout.top(doc.line_row(line)? as usize) - offset)) {
            Some(y) => y,
            None => scroll,
        };
        self.set_scroll_y(y);
        cx.emit(ReviewEvent::LayoutChanged);
        cx.notify();
    }

    /// In one-file mode, shows the file `row` belongs to.
    fn show_file_of_row(&mut self, row: usize) {
        if !self.one_file {
            return;
        }
        let Some(file) = self.doc.as_ref().and_then(|d| d.rows.get(row)).map(|r| r.file as usize) else { return };
        if file != self.view_file {
            self.view_file = file;
            self.rows_changed();
            self.set_scroll_y(0.);
        }
    }

    pub fn refresh_tree(&mut self) {
        if let (Some(tree), Some(doc)) = (&self.tree, &self.doc) {
            self.tree_rows = tree.rows(&doc.diff, &self.collapsed_dirs);
            self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
        }
    }

    // ---- scrolling -------------------------------------------------------------------

    pub fn scroll_y(&self) -> f32 {
        f32::from(-self.diff_scroll.offset().y).max(0.)
    }

    pub fn viewport_height(&self) -> f32 {
        f32::from(self.diff_scroll.bounds().size.height).max(1.)
    }

    pub fn set_scroll_y(&mut self, y: f32) {
        let max = (self.layout.total() + diff_pane::BOTTOM_PAD - self.viewport_height()).max(0.);
        self.diff_scroll.set_offset(point(px(0.), px(-y.clamp(0., max))));
    }

    /// Row at the top of the viewport, below the sticky file header.
    pub fn top_row(&self) -> usize {
        self.layout.row_at(self.scroll_y() + diff_pane::H_FILE)
    }

    /// Scrolls so `row` sits at the top, under the sticky header unless it is a file header.
    pub fn scroll_to_row(&mut self, row: usize) {
        self.show_file_of_row(row);
        let Some(doc) = &self.doc else { return };
        let under_header = if doc.rows[row].kind == RowKind::FileHeader { 0. } else { diff_pane::H_FILE };
        self.set_scroll_y(self.layout.top(row) - under_header);
    }

    /// Scrolls `row` into view, centered if it was off screen.
    pub fn reveal_row(&mut self, row: usize) {
        self.show_file_of_row(row);
        let top = self.layout.top(row);
        let y = self.scroll_y();
        let h = self.viewport_height();
        if top < y + diff_pane::H_FILE || top + self.layout.height(row) > y + h {
            self.set_scroll_y(top - h / 2.);
        }
    }

    pub fn current_file(&self) -> Option<usize> {
        let doc = self.doc.as_ref()?;
        if self.one_file {
            return (!doc.rows.is_empty()).then_some(self.view_file);
        }
        (!doc.rows.is_empty()).then(|| doc.file_at_row(self.top_row()))
    }

    pub fn go_to_file(&mut self, file: usize, cx: &mut Context<Self>) {
        if let Some(doc) = &self.doc {
            let row = doc.file_rows[file] as usize;
            self.scroll_to_row(row);
            cx.notify();
        }
    }

    fn step_file(&mut self, forward: bool, cx: &mut Context<Self>) {
        let (Some(doc), Some(file)) = (&self.doc, self.current_file()) else { return };
        let pos = doc.position[file] as i64;
        // Going back from inside a file first returns to its own header.
        let own_header = doc.file_rows[file] as usize;
        let target = if !forward && self.layout.top(own_header) < self.scroll_y() - 0.5 {
            pos
        } else {
            pos + if forward { 1 } else { -1 }
        };
        if let Some(&f) = usize::try_from(target).ok().and_then(|t| doc.order.get(t)) {
            self.go_to_file(f as usize, cx);
        }
    }

    fn step_hunk(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        let cur = if self.one_file {
            // The top row can belong to another file (zero height) at the very top.
            self.top_row().max(doc.file_rows[self.view_file] as usize)
        } else {
            self.top_row()
        };
        let is_hunk = |r: usize| doc.rows[r].kind == RowKind::HunkHeader;
        let found = if forward {
            (cur + 1..doc.rows.len()).find(|&r| is_hunk(r))
        } else {
            (0..cur).rev().find(|&r| is_hunk(r))
        };
        let before = (self.scroll_y(), self.view_file);
        if let Some(r) = found {
            self.scroll_to_row(r);
        }
        // Nowhere left to scroll (end of a file or of the diff): the next file instead.
        if (self.scroll_y(), self.view_file) == before && self.one_file {
            self.step_file(forward, cx);
        }
        cx.notify();
    }

    // ---- editor ----------------------------------------------------------------------

    /// The file on disk for `file`, when the reviewed side is this worktree's checkout.
    pub fn editor_path(&self, file: usize) -> Option<PathBuf> {
        let info = self.info.as_ref()?;
        let subject = self.subject.as_ref()?;
        let target_is_checkout = match self.spec()?.target {
            Target::WorkingTree => true,
            Target::Rev(r) => subject.checked_out && (r == subject.branch || r == "HEAD"),
        };
        let f = self.doc.as_ref()?.diff.files.get(file)?;
        // A single commit's lines needn't match the file on disk.
        let on_disk = !matches!(self.shown, Selection::Commit(_));
        (on_disk && target_is_checkout && f.new_path.is_some()).then(|| info.root.join(f.path()))
    }

    /// New-side line at the top of the viewport within `file` (or its first hunk).
    pub fn current_line(&self, file: usize) -> Option<u32> {
        let doc = self.doc.as_ref()?;
        let from = self.top_row().max(doc.file_rows[file] as usize);
        let in_view = doc.rows[from..]
            .iter()
            .take_while(|r| r.file as usize == file)
            .filter(|r| r.kind == RowKind::Line)
            .filter_map(|r| match doc.layout() {
                DocLayout::Unified => Some(r.index),
                DocLayout::Split => (r.right != NO_ROW).then_some(r.right),
            })
            .map(|l| doc.diff.lines[l as usize].new_no)
            .find(|&n| n > 0);
        in_view.or_else(|| doc.diff.files[file].hunks.first().map(|h| h.new_start))
    }

    pub fn open_in_editor(&mut self, file: usize, line: Option<u32>, cx: &mut Context<Self>) {
        let Some(path) = self.editor_path(file) else { return };
        let line = line.or_else(|| self.doc.as_ref()?.diff.files[file].hunks.first().map(|h| h.new_start)).unwrap_or(1);
        let settings = crate::persist::Settings::load(&crate::persist::dir().join("settings.json"));
        if let Err(e) = crate::editor::open(settings.editor.as_deref(), &path, line) {
            self.notice = Some(format!("Editor: {e}").into());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
                this.update(cx, |this, cx| {
                    this.notice = None;
                    cx.notify();
                })
                .ok();
            })
            .detach();
            cx.notify();
        }
    }

    // ---- search ----------------------------------------------------------------------

    fn on_search_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                if q != self.query {
                    self.query = q;
                    self.rerun_search();
                    self.rerun_commit_search(cx);
                    if let Some(ix) = self.current_match {
                        self.reveal_match(ix);
                    }
                    cx.notify();
                }
            }
            InputEvent::PressEnter { shift, .. } => self.step_match(!*shift, window, cx),
            _ => {}
        }
    }

    /// Sets the search field's text and searches.
    #[cfg(any(feature = "dev-tools", feature = "bench"))]
    pub fn set_query_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |s, cx| s.set_value(text, window, cx));
        if self.query != text {
            self.query = text.to_owned();
            self.rerun_search();
            self.rerun_commit_search(cx);
            if let Some(ix) = self.current_match {
                self.reveal_match(ix);
            }
        }
        cx.notify();
    }

    pub fn rerun_search(&mut self) {
        self.current_match = None;
        self.side_scroll.set_offset(point(px(0.), px(0.)));
        let Some(doc) = &self.doc else { return };
        match search(doc, &self.query, self.search_opts) {
            Ok(r) => {
                self.search = r;
                self.search_error = false;
            }
            Err(_) => {
                self.search = SearchResult::default();
                self.search_error = true;
            }
        }
        self.result_headers = self.search.files.iter().enumerate().map(|(s, f)| f.start + s as u32).collect();
        self.results_layout = crate::side_panel::results_layout(&self.search);
        if !self.search.matches.is_empty() {
            // Continue from where the reader is.
            let top = self.top_row();
            let (file, line) = match doc.rows.get(top) {
                Some(r) if let Some(l) = r.line() => (r.file, doc.search_anchor(l)),
                Some(r) => (r.file, doc.diff.files[r.file as usize].line_range().start),
                None => (0, 0),
            };
            let ix = self.search.first_at_or_after(&doc.position, file, line);
            self.current_match = Some(if ix < self.search.matches.len() { ix } else { 0 });
        }
    }

    pub fn current(&self) -> Option<Match> {
        self.current_match.and_then(|i| self.search.matches.get(i).copied())
    }

    pub fn step_match(&mut self, forward: bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.searching_all_commits() {
            return self.step_hit(forward, cx);
        }
        let n = self.search.matches.len();
        if n == 0 {
            return;
        }
        let ix = match self.current_match {
            None => 0,
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
        };
        self.select_match(ix, cx);
    }

    pub fn select_match(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.current_match = Some(ix);
        self.reveal_match(ix);
        self.reveal_result(ix);
        cx.notify();
    }

    /// Scrolls the results list so match `ix` is visible.
    fn reveal_result(&mut self, ix: usize) {
        let slot = self.search.files.partition_point(|f| (f.start + f.count) as usize <= ix);
        let row = ix + slot + 1;
        if row >= self.results_layout.len() {
            return;
        }
        let top = self.results_layout.top(row);
        let y = f32::from(-self.side_scroll.offset().y);
        let h = f32::from(self.side_scroll.bounds().size.height).max(1.);
        if top < y || top + self.results_layout.height(row) > y + h {
            self.side_scroll.set_offset(point(px(0.), px(-(top - h / 2.).max(0.))));
        }
    }

    fn reveal_match(&mut self, ix: usize) {
        let Some(m) = self.search.matches.get(ix).copied() else { return };
        let Some(doc) = self.doc.as_mut() else { return };
        let hidden = doc.line_row(m.line).is_none();
        let row = doc.reveal_line(m.line) as usize;
        if hidden {
            self.rows_changed();
        }
        self.reveal_row(row);
    }

    pub fn toggle_search_opt(&mut self, f: impl FnOnce(&mut SearchOptions), cx: &mut Context<Self>) {
        f(&mut self.search_opts);
        self.rerun_search();
        self.rerun_commit_search(cx);
        cx.notify();
    }

    // ---- folding ---------------------------------------------------------------------

    pub fn toggle_fold(&mut self, file: usize, cx: &mut Context<Self>) {
        let scroll_y = self.scroll_y();
        let Some(doc) = self.doc.as_mut() else { return };
        // Keep the file's header where it was on screen.
        let header_screen_y = self.layout.top(doc.file_rows[file] as usize) - scroll_y;
        let folded = doc.is_folded(file);
        doc.set_folded(file, !folded);
        let header_row = doc.file_rows[file] as usize;
        self.rows_changed();
        let new_top = self.layout.top(header_row);
        self.set_scroll_y(new_top - header_screen_y.max(0.));
        cx.notify();
    }

    pub fn toggle_card(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else { return };
        let open = doc.is_card_open(file);
        doc.set_card_open(file, !open);
        self.rows_changed();
        cx.notify();
    }

    pub fn set_all_folded(&mut self, folded: bool, cx: &mut Context<Self>) {
        let file = self.current_file();
        let Some(doc) = self.doc.as_mut() else { return };
        doc.set_all_folded(folded);
        self.rows_changed();
        if let Some(f) = file {
            self.go_to_file(f, cx);
        }
        cx.notify();
    }

    pub fn toggle_dir(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.collapsed_dirs.remove(path) {
            self.collapsed_dirs.insert(path.to_owned());
        }
        self.refresh_tree();
        cx.notify();
    }

    pub fn set_all_dirs_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.collapsed_dirs = match (&self.tree, collapsed) {
            (Some(t), true) => t.dir_paths().into_iter().collect(),
            _ => HashSet::new(),
        };
        self.refresh_tree();
        cx.notify();
    }

    // ---- palette ---------------------------------------------------------------------

    pub fn open_palette(&mut self, commands: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        let files = Palette::file_entries(doc);
        let palette = cx.new(|cx| Palette::new(files, commands, window, cx));
        let sub = cx.subscribe_in(&palette, window, |this, _, ev: &PaletteEvent, window, cx| {
            this.palette = None;
            // Focus first, so actions a command dispatches start from the diff.
            window.focus(&this.diff_focus, cx);
            match ev {
                PaletteEvent::File(f) => this.go_to_file(*f, cx),
                PaletteEvent::OpenInEditor(f) => this.open_in_editor(*f, None, cx),
                PaletteEvent::Command(c) => c.run(this, window, cx),
                PaletteEvent::Dismissed => {}
            }
            window.focus(&this.diff_focus, cx);
            cx.notify();
        });
        self._subscriptions.push(sub);
        let input = palette.read(cx).input.clone();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.palette = Some(palette);
        cx.notify();
    }

    // ---- actions ---------------------------------------------------------------------

    fn register_actions(&self, el: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        el.on_action(cx.listener(|this, _: &GoToFile, window, cx| this.open_palette(false, window, cx)))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| this.open_palette(true, window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search_input.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.select_all(window, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &FocusDiff, window, cx| window.focus(&this.diff_focus, cx)))
            .on_action(cx.listener(|this, _: &PrevCommit, _, cx| this.step_commit(false, cx)))
            .on_action(cx.listener(|this, _: &NextCommit, _, cx| this.step_commit(true, cx)))
            .on_action(cx.listener(|this, _: &OpenInEditor, _, cx| {
                if let Some(f) = this.current_file() {
                    let line = this.current_line(f);
                    this.open_in_editor(f, line, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CompareOptions, _, cx| this.toggle_compare(cx)))
            .on_action(cx.listener(|this, _: &Fetch, _, cx| this.fetch(cx)))
            .on_action(cx.listener(|this, _: &SwapSides, _, cx| this.swap(cx)))
            .on_action(cx.listener(|this, _: &PresetUncommitted, _, cx| this.pick_preset(Preset::Uncommitted, cx)))
            .on_action(cx.listener(|this, _: &PresetLocalBase, _, cx| this.pick_preset(Preset::LocalBase, cx)))
            .on_action(cx.listener(|this, _: &PresetRemoteBase, _, cx| this.pick_preset(Preset::RemoteBase, cx)))
            .on_action(cx.listener(|this, _: &PresetUpstream, _, cx| this.pick_preset(Preset::Upstream, cx)))
            .on_action(cx.listener(|this, _: &PresetRemotePr, _, cx| this.pick_preset(Preset::RemotePr, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| {
                if this.compare_open {
                    this.toggle_compare(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextHunk, _, cx| this.step_hunk(true, cx)))
            .on_action(cx.listener(|this, _: &PrevHunk, _, cx| this.step_hunk(false, cx)))
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.step_file(true, cx)))
            .on_action(cx.listener(|this, _: &PrevFile, _, cx| this.step_file(false, cx)))
            .on_action(cx.listener(|this, _: &NextMatch, window, cx| this.step_match(true, window, cx)))
            .on_action(cx.listener(|this, _: &PrevMatch, window, cx| this.step_match(false, window, cx)))
            .on_action(cx.listener(|this, _: &CollapseAllFiles, _, cx| this.set_all_folded(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFiles, _, cx| this.set_all_folded(false, cx)))
            .on_action(cx.listener(|this, _: &CollapseAllFolders, _, cx| this.set_all_dirs_collapsed(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFolders, _, cx| this.set_all_dirs_collapsed(false, cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll_by(diff_pane::H_LINE * 3., cx)))
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll_by(-diff_pane::H_LINE * 3., cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_by(this.viewport_height() - 80., cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_by(80. - this.viewport_height(), cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroll_by(f32::MIN / 4., cx)))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll_by(f32::MAX / 4., cx)))
    }

    fn scroll_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        self.set_scroll_y(self.scroll_y() + dy);
        cx.notify();
    }

    // ---- chrome ----------------------------------------------------------------------

    fn render_status_bar(&self) -> impl IntoElement {
        let mut left = format!("{} · {}", self.project, self.branch);
        if let Some(mb) = &self.merge_base {
            left.push_str(&format!("  ·  merge-base {mb}"));
        }
        let pos = match (&self.doc, self.current_file()) {
            (Some(doc), Some(f)) => {
                format!("File {} of {}", dv_core::doc::fmt_thousands(doc.position[f] as u64 + 1), dv_core::doc::fmt_thousands(doc.order.len() as u64))
            }
            _ => String::new(),
        };
        const HINTS: &[(&str, &str)] = &[
            ("⌘P", "Go to file"),
            ("⇧⌘P", "Commands"),
            ("⇧⌘F", "Search"),
            ("⌘L", "Compare"),
            ("J K", "Next/prev hunk"),
            ("⇧J ⇧K", "Next/prev file"),
        ];
        div()
            .h(px(STATUS_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(12.))
            .bg(c(BAR_BG))
            .border_t_1()
            .border_color(c(BORDER))
            .text_size(px(11.5))
            .text_color(c(FG_DIM))
            .whitespace_nowrap()
            .child(div().child(left))
            .child(div().min_w(px(120.)).child(pos))
            .when_some(self.notice.clone(), |d, n| d.child(div().text_color(c(FG_DEL)).child(n)))
            .child(div().flex_1())
            .children(HINTS.iter().map(|(k, label)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(kbd(k))
                    .child(div().child(*label))
            }))
    }
}

pub fn kbd(k: &str) -> impl IntoElement {
    div()
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(c(CHIP_BORDER))
        .bg(c(BUTTON_BG))
        .text_size(px(10.5))
        .text_color(c(FG_MUTED))
        .child(k.to_owned())
}

/// A 28 px square toolbar button.
pub fn icon_button(id: &'static str, icon: Icon, tooltip: &'static str) -> gpui::Stateful<gpui::Div> {
    let _ = tooltip;
    div()
        .id(id)
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_color(c(FG_MUTED))
        .hover(|s| s.bg(ca(0xffffff14)))
        .cursor_pointer()
        .child(icon.size(px(16.)))
}

/// An icon from the app's bundled set.
pub fn app_icon(name: &str) -> Icon {
    Icon::empty().path(icon(name))
}

impl EventEmitter<ReviewEvent> for Review {}

impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.sidebar.clone())
            .child(self.render_side_panel(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .children(self.render_commit_header(cx))
                    .child(self.render_diff_pane(window, cx)),
            );
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(WINDOW_BG))
            .text_color(c(FG))
            .font_family(UI_FONT)
            .text_size(px(13.))
            .key_context(REVIEW);
        self.register_actions(root, cx)
            .child(self.render_compare_bar(cx))
            .child(body)
            .child(self.render_status_bar())
            .when(self.compare_open, |el| el.child(self.render_compare_popover(cx)))
            .when_some(self.palette.clone(), |el, p| el.child(p))
    }
}

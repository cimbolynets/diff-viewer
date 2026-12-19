//! A review: one comparison of one feature (a worktree, or a branch without one), shown
//! in a tab.

use crate::actions::*;
use crate::assets::icon;
use crate::diff_pane;
use crate::file_tab::FileRef;
use crate::palette::{Mode, Palette, PaletteEvent, Source};
use crate::glass::Glass;
use crate::theme::*;
use crate::ui::TipExt;
use crate::vlist::Layout;
use dv_core::compare::{Comparison, Loc, Preset, Subject};
use dv_core::repo::{self, RepoInfo};
use dv_core::search::{SearchOptions, SearchResult, search};
use dv_core::tree::{FileTree, TreeRow};
use dv_core::doc::{Layout as DocLayout, NO_ROW};
use dv_core::highlight::Work;

/// Lines highlighted while a document loads, so that its first screen shows in color.
pub const FIRST_SCREEN_LINES: u32 = 150;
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

/// What a context menu was opened on (paths are relative to the repository).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    /// A changed file, and the line of the new file under the pointer.
    File { path: String, file: usize, line: Option<u32> },
    /// A folder in the file tree.
    Dir { path: String },
    /// A commit in the list.
    Commit(usize),
}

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
    /// Show this file instead of a comparison.
    pub file: Option<FileRef>,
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
            file: t.file.clone(),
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
    /// The tab's Close button (in the error panel).
    CloseRequested,
    /// Show a whole file in a tab of its own, at a line.
    OpenFile { file: FileRef, line: Option<u32> },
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
    pub patches: Option<(u64, crate::commit_search::Patches)>,
    /// The patches being read for the search, with the comparison generation they are of.
    pub patches_loading: Option<(u64, crate::commit_search::PatchRead)>,
    /// Match to show once the commit being loaded is shown.
    pub pending_match: Option<Match>,
    /// Bumped whenever another document is shown (file indices change meaning).
    pub doc_serial: u64,
    /// Bumped whenever highlighting restarts: an older job stops taking work.
    hl_job: u64,
    /// Highlight the rest of the document once its first frame is drawn ([`Review::highlight`]).
    pub hl_after_frame: bool,
    /// New-side text of files, for showing more context.
    pub file_texts: HashMap<usize, crate::context::FileText>,
    /// Context asked for before the file's text was read: (file, gap, count).
    pub pending_reveals: Vec<(usize, usize, Option<u32>)>,
    /// Files with nothing hidden after their last hunk.
    pub trailing_done: HashSet<usize>,
    /// Files whose strip turned out to hide nothing while on screen: drawn empty until it
    /// is off screen, then dropped (so what is on screen doesn't move).
    pub trailing_idle: HashSet<usize>,
    /// Rows with the "more lines below" strip (sorted).
    pub trailing: Vec<u32>,
    /// Positions of the diff rows.
    pub layout: Layout,
    pub tree: Option<FileTree>,
    pub tree_rows: Vec<TreeRow>,
    pub tree_layout: Layout,
    pub collapsed_dirs: HashSet<String>,
    pub search_input: Entity<InputState>,
    /// Content search or the file filter.
    pub search_mode: crate::file_filter::SearchMode,
    pub filter_input: Entity<InputState>,
    pub filter_text: String,
    pub filter: dv_core::filter::PathFilter,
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
    /// An animated scroll of the diff in progress.
    pub glide: Option<crate::vlist::Glide>,
    /// Trackpad input for the diff and the side list, shown in step with frames.
    pub wheel_input: crate::smooth::Smooth,
    pub side_wheel_input: crate::smooth::Smooth,
    /// Word wrap and sizes the layouts were last made for (from settings).
    laid_out_for: Option<(bool, crate::theme::Metrics)>,
    /// The ⌘F bar.
    pub find: Option<crate::find::Find>,
    /// Picking a base or target ref.
    pub ref_picker: Option<crate::ref_picker::RefPicker>,
    /// Settings that shape scrolling and the layout (copied from the global on change).
    pub wrap: bool,
    pub smooth: bool,
    /// How far each file's long lines are scrolled sideways (when they don't wrap).
    pub scroll_x: HashMap<usize, f32>,
    /// Where in a horizontal scrollbar's thumb its drag took it.
    pub hgrab: f32,
    /// Selected text in the diff, and whether a drag is extending it.
    pub text_sel: Option<crate::selection::TextSelection>,
    pub selecting: bool,
    /// Where the pointer was during the selecting drag (window coordinates).
    pub sel_pointer: gpui::Point<gpui::Pixels>,
    /// File paths in the headers drawn this frame (to find the character under the pointer).
    pub header_text: std::cell::RefCell<Vec<crate::selection::HeaderText>>,
    /// What a context menu acts on: set by the right-click that opens it.
    pub menu_target: Option<MenuTarget>,
    /// Width of the diff's scroll area at the last render, and the width the rows were
    /// last wrapped for.
    pub area_w: f32,
    pub wrapped_w: f32,
    /// Widest line of each file in columns (`u32::MAX`: not measured yet).
    pub file_cols: Vec<u32>,
    /// Every line's width in columns, measured once per diff (see `diff_pane::line_columns`).
    pub line_cols: Vec<u32>,
    pub side_scroll: ScrollHandle,
    pub diff_focus: FocusHandle,
    pub palette: Option<Entity<Palette>>,
    /// The file last gone to, the scroll position that left the view at, and where its
    /// header was then: the current file while the view stays there (a short file at the
    /// end can't scroll its header to the top).
    nav_file: Option<(usize, f32, f32)>,
    /// Changes whenever the search's or the find bar's matches do.
    pub results_serial: u64,
    /// The app was in the background since this tab was last read: read it again when shown.
    pub stale: bool,
    /// A refresh came while a commit was shown: "All changes" reads again when shown.
    pub refresh_all: bool,
    /// Where the comparison's new side is read from (for unchanged lines): the commit its
    /// target named when the diff was read (a branch can move on), or `None` for the working
    /// tree; unset until a diff came in.
    pub new_side: Option<Option<String>>,
    /// What the old side of the whole comparison is read from: the merge base, or the base.
    pub old_side: Option<String>,
    /// The whole file this tab shows, instead of a comparison.
    pub file: Option<FileRef>,
    /// The tab a file was opened from: shown again when this one closes.
    pub opener: Option<gpui::WeakEntity<Review>>,
    /// The filter was cleared without a window: the input still shows the old text.
    filter_input_stale: bool,
    pub(crate) generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl Review {
    /// A review of `spec`; reading starts now when `load`, else on [`Review::ensure_loaded`].
    pub fn new(spec: TabSpec, load: bool, sidebar: AnyView, window: &mut Window, cx: &mut Context<Self>) -> Review {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search diff").clean_on_escape());
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files  *.ts  !test"));
        let subs = vec![
            cx.subscribe_in(&search_input, window, Self::on_search_input),
            cx.subscribe_in(&filter_input, window, Self::on_filter_input),
            cx.observe_global::<crate::persist::Settings>(|this, cx| this.settings_changed(cx)),
        ];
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
            patches_loading: None,
            pending_match: None,
            doc_serial: 0,
            hl_job: 0,
            hl_after_frame: false,
            file_texts: HashMap::new(),
            pending_reveals: Vec::new(),
            trailing_done: HashSet::new(),
            trailing_idle: HashSet::new(),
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
            search_mode: crate::file_filter::SearchMode::Content,
            filter_input,
            filter_text: String::new(),
            filter: dv_core::filter::PathFilter::default(),
            query: String::new(),
            search_opts: SearchOptions::default(),
            search: SearchResult::default(),
            search_error: false,
            current_match: None,
            results_layout: Layout::default(),
            result_headers: Vec::new(),
            diff_scroll: ScrollHandle::new(),
            glide: None,
            wheel_input: Default::default(),
            side_wheel_input: Default::default(),
            laid_out_for: None,
            find: None,
            ref_picker: None,
            wrap: crate::settings::settings(cx).word_wrap,
            smooth: crate::settings::settings(cx).smooth_scroll,
            scroll_x: HashMap::new(),
            hgrab: 0.,
            text_sel: None,
            selecting: false,
            sel_pointer: point(px(0.), px(0.)),
            header_text: Default::default(),
            menu_target: None,
            area_w: 0.,
            wrapped_w: 0.,
            file_cols: Vec::new(),
            line_cols: Vec::new(),
            side_scroll: ScrollHandle::new(),
            diff_focus,
            palette: None,
            nav_file: None,
            results_serial: 0,
            stale: false,
            refresh_all: false,
            new_side: None,
            old_side: None,
            file: spec.file.clone(),
            opener: None,
            filter_input_stale: false,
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
            if self.file.is_some() {
                self.commits = CommitsState::Failed("".into());
                self.load_file(cx);
                return self.load_repo(true, cx);
            }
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
            // A preset replaces explicit refs (also those of a tab not read yet).
            self.explicit = None;
            if self.subject.as_ref().is_some_and(|s| s.is_available(cmp.preset)) {
                self.set_comparison(cmp, cx);
            } else {
                self.initial = Some(cmp);
            }
        }
    }

    /// Shows `path` (and `line`, new side) once the diff is loaded (the one being loaded,
    /// if a comparison is on its way).
    pub fn show_file(&mut self, path: String, line: Option<u32>, cx: &mut Context<Self>) {
        self.pending_target = Some((path, line));
        self.apply_pending_target(cx);
    }

    /// Goes to the pending target once the comparison is settled and its diff shown (and
    /// laid out: render tries again). A file the filter hides clears the filter.
    pub fn apply_pending_target(&mut self, cx: &mut Context<Self>) {
        let settled = self.subject.is_some() || self.file.is_some();
        if self.pending_target.is_none() || self.doc.is_none() || !settled || !matches!(self.state, LoadState::Ready) {
            return;
        }
        if self.diff_scroll.bounds().size.height <= px(0.) {
            cx.notify();
            return;
        }
        let Some((path, line)) = self.pending_target.take() else { return };
        let Some(doc) = &self.doc else { return };
        let Some(file) = doc.diff.files.iter().position(|f| f.path() == path || f.old_path.as_deref() == Some(&path)) else {
            return;
        };
        if !doc.is_shown(file) {
            self.filter_text.clear();
            self.filter = dv_core::filter::PathFilter::default();
            self.filter_input_stale = true;
            self.apply_filter();
            self.rerun_commit_search(cx);
        }
        let Some(doc) = &self.doc else { return };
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

    /// The worktree the tab reads, or the directory it was given until that is known.
    pub fn root(&self) -> PathBuf {
        self.info.as_ref().map_or_else(|| self.repo.path().to_owned(), |i| i.root.clone())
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
            path: self.root(),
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
            file: self.file.clone(),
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
                        if this.file.is_some() {
                            if !first {
                                this.load_file(cx);
                            }
                        } else if this.loaded_spec.is_some() && this.loaded_spec == this.spec() {
                            if first {
                                // Already loading (or showing) this diff; the dirty count is new.
                                this.commit_rows_changed();
                                this.apply_pending_target(cx);
                            } else {
                                // The same comparison: its refs or files may have moved on.
                                this.refresh_diff(cx);
                            }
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
                        // A file may have been read all the same.
                        if this.file.is_none() || this.doc.is_none() {
                            this.state = LoadState::Failed(msg.into());
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the repository and the comparison again, keeping the reader's place (once it
    /// has been read: the first read is on its way otherwise).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.stale = false;
        if self.started && self.subject.is_some() {
            self.load_repo(false, cx);
        }
    }

    /// Reads the shown diff again (the repository may have changed meanwhile). One that
    /// changed replaces it where the reader is ([`Review::replace_doc`]); an unchanged one
    /// changes nothing. A commit's diff doesn't change.
    pub fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, LoadState::Ready) || self.doc.is_none() {
            return;
        }
        let spec = match self.shown {
            Selection::All => self.loaded_spec.clone(),
            Selection::Wip => Some(DiffSpec::working_tree("HEAD", false)),
            Selection::Commit(_) => {
                self.refresh_all = true;
                None
            }
        };
        let Some(spec) = spec else { return };
        let (generation, serial, shown) = (self.generation, self.doc_serial, self.shown);
        let repo = self.repo.clone();
        let read = spec.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let new_side = match &read.target {
                        Target::Rev(t) => Some(repo::resolve(&repo, t).ok().flatten().unwrap_or_else(|| t.clone())),
                        Target::WorkingTree => None,
                    };
                    let mb = merge_base(&repo, &read);
                    DiffDocument::load(&repo, &read).map(|(mut doc, _)| {
                        doc.highlight_head(FIRST_SCREEN_LINES);
                        (doc, mb, new_side)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                // Something else was shown meanwhile, or it failed: keep what is shown.
                if this.generation != generation || this.doc_serial != serial || this.shown != shown {
                    return;
                }
                let Ok((doc, mb, new_side)) = loaded else { return };
                if shown == Selection::All {
                    this.set_merge_base_found(&spec, mb);
                }
                if this.doc.as_ref().is_some_and(|d| d.same_patch(&doc)) {
                    return;
                }
                this.replace_doc(doc);
                if shown == Selection::All {
                    this.new_side = Some(new_side);
                    // The range may have new commits too.
                    this.load_commits(&spec, cx);
                } else {
                    this.commit_rows_changed();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Shows `doc`, a newer read of the shown comparison, where the reader is: the same
    /// line at the same place on screen (found by file and line number), the same files
    /// folded and cards open, the same file alone (one-file mode) and in the find bar.
    /// Revealed context and the selection go: the files may have changed.
    pub fn replace_doc(&mut self, doc: DiffDocument) {
        self.settle_scroll();
        let Some(old) = self.doc.as_ref() else { return self.set_doc(doc) };
        let path = |d: &DiffDocument, f: usize| d.diff.files[f].path().to_owned();
        let folds: Vec<(String, bool, bool)> = (0..old.diff.files.len()).map(|f| (path(old, f), old.is_folded(f), old.is_card_open(f))).collect();
        let view_file = (self.view_file < old.diff.files.len()).then(|| path(old, self.view_file));
        let find_file = self.find.as_ref().filter(|f| f.file < old.diff.files.len()).map(|f| path(old, f.file));
        // The row under the sticky header, and how far down it the view starts.
        let top = self.top_row();
        let anchor = old.rows.get(top).map(|r| {
            let line = r.line().map(|l| {
                let l = &old.diff.lines[l as usize];
                let old_side = l.kind == dv_core::model::LineKind::Removed;
                (old_side, if old_side { l.old_no } else { l.new_no })
            });
            let into = self.nav_y() + self.head_h() - self.layout.top(top);
            (path(old, r.file as usize), r.kind == RowKind::FileHeader, line, into)
        });
        self.set_doc(doc);
        let Some(doc) = self.doc.as_mut() else { return };
        let index: HashMap<String, usize> = (0..doc.diff.files.len()).map(|f| (doc.diff.files[f].path().to_owned(), f)).collect();
        for (p, folded, card_open) in folds {
            if let Some(&f) = index.get(&p) {
                doc.set_folded(f, folded);
                doc.set_card_open(f, card_open);
            }
        }
        if let Some(&f) = view_file.and_then(|p| index.get(&p)).filter(|&&f| doc.is_shown(f)) {
            self.view_file = f;
        }
        if let (Some(find), Some(&f)) = (self.find.as_mut(), find_file.and_then(|p| index.get(&p))) {
            find.file = f;
        }
        let row = anchor.and_then(|(p, header, line, into)| {
            let f = *index.get(&p).filter(|&&f| doc.is_shown(f))?;
            let near = line.filter(|_| !header).and_then(|(old_side, no)| {
                // The line with that number, or the next one the diff shows.
                doc.diff.files[f].line_range().find_map(|li| {
                    let l = &doc.diff.lines[li as usize];
                    let (kind, n) = if old_side { (dv_core::model::LineKind::Added, l.old_no) } else { (dv_core::model::LineKind::Removed, l.new_no) };
                    (l.kind != kind && l.kind != dv_core::model::LineKind::NoNewline && n >= no).then(|| doc.line_row(li)).flatten()
                })
            });
            Some((near.unwrap_or(doc.file_rows[f]) as usize, into))
        });
        self.run_find();
        self.rows_changed();
        if let Some((row, into)) = row {
            self.set_scroll_y(self.layout.top(row) + into.min(self.layout.height(row)) - self.head_h());
        }
    }

    /// Tries again after a failed read: the repository if it was never read, else the diff.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.state = LoadState::Loading;
        if self.file.is_some() {
            self.load_file(cx);
        }
        if self.subject.is_none() {
            self.load_repo(true, cx);
        } else {
            self.reload(cx);
        }
        cx.notify();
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
        self.refresh_all = false;
        // A search of the previous range's commits may still be running: drop its results.
        self.hits_generation += 1;
        self.all_hits = None;
        self.patches = None;
        self.patches_loading = None;
        self.commits = CommitsState::Loading;
        let commits_spec = spec.clone();
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let mb = merge_base(&repo, &spec);
                    let new_side = match &spec.target {
                        Target::Rev(t) => Some(repo::resolve(&repo, t).ok().flatten().unwrap_or_else(|| t.clone())),
                        Target::WorkingTree => None,
                    };
                    DiffDocument::load(&repo, &spec).map(|(mut doc, t)| {
                        doc.highlight_head(FIRST_SCREEN_LINES);
                        (doc, mb, new_side, t)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match loaded {
                    Ok((doc, mb, new_side, _timings)) => {
                        this.new_side = Some(new_side);
                        #[cfg(feature = "bench")]
                        crate::bench_hook::loaded(_timings, doc.rows.len());
                        this.set_merge_base_found(&commits_spec, mb);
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

    fn set_merge_base_found(&mut self, spec: &DiffSpec, found: Option<String>) {
        self.merge_base = found.as_ref().map(|s| s[..s.len().min(7)].to_owned().into());
        self.old_side = Some(found.unwrap_or_else(|| spec.base.clone()));
    }

    pub(crate) fn set_doc(&mut self, mut doc: DiffDocument) {
        doc.set_layout(if self.split { DocLayout::Split } else { DocLayout::Unified });
        let keep = crate::file_filter::apply(&self.filter, &mut doc);
        let tree = FileTree::build_with(&doc.diff, |f| keep[f]);
        self.tree_rows = tree.rows(&doc.diff, &self.collapsed_dirs);
        self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
        self.tree = Some(tree);
        self.view_file = doc.order.first().map_or(0, |&f| f as usize);
        self.nav_file = None;
        self.doc_serial += 1;
        self.line_cols.clear();
        self.file_texts.clear();
        self.pending_reveals.clear();
        self.trailing_done.clear();
        self.trailing_idle.clear();
        self.doc = Some(doc);
        self.rows_changed();
        self.state = LoadState::Ready;
        self.glide = None;
        self.scroll_x.clear();
        self.text_sel = None;
        self.selecting = false;
        self.diff_scroll.set_offset(point(px(0.), px(0.)));
        self.rerun_search();
        // A new diff: find in its first file.
        if let Some(f) = self.find.as_mut() {
            f.file = self.view_file;
        }
        self.run_find();
        // The first screen came highlighted; the rest waits for it to be drawn.
        self.hl_job += 1;
        self.hl_after_frame = true;
    }

    /// Highlights what the document still shows plain, in the background: a few hundred
    /// lines from the current file first, then the rest in larger batches, always
    /// continuing from wherever the view is. Restarted when lines are added (a snapshot of
    /// the diff is what the job reads).
    pub(crate) fn highlight(&mut self, cx: &mut Context<Self>) {
        const FIRST: u32 = 400;
        const BATCH: u32 = 8_000;
        self.hl_job += 1;
        let Some(doc) = self.doc.as_ref().filter(|d| d.highlight_pending()) else { return };
        let (job, serial) = (self.hl_job, self.doc_serial);
        let diff = std::sync::Arc::new(doc.diff.clone());
        let lines = diff.lines.len() as u32;
        cx.spawn(async move |this, cx| {
            let mut max = FIRST;
            loop {
                let batch = this
                    .update(cx, |this, _| {
                        let doc = this.doc.as_ref().filter(|_| this.hl_job == job && this.doc_serial == serial)?;
                        let batch = doc.highlight_batch(this.current_file().unwrap_or(0), max);
                        let fits = batch.iter().all(|w| !matches!(w, Work::Lines { lines: l, .. } if l.end > lines));
                        (fits && !batch.is_empty()).then_some(batch)
                    })
                    .ok()
                    .flatten();
                let Some(batch) = batch else { break };
                max = BATCH;
                let d = diff.clone();
                let (batch, spans) = cx
                    .background_executor()
                    .spawn(async move {
                        let spans = dv_core::highlight::highlight_work(&d, &batch);
                        (batch, spans)
                    })
                    .await;
                let applied = this.update(cx, |this, cx| {
                    // A newer job's lines are the same lines: keep what was done.
                    let Some(doc) = this.doc.as_mut().filter(|_| this.doc_serial == serial) else { return false };
                    doc.apply_highlights(&batch, spans);
                    cx.notify();
                    true
                });
                if !applied.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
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

    /// Whether the sides have local and remote spellings: a preset's refs, not explicit
    /// refs or the working tree.
    pub fn has_locs(&self) -> bool {
        self.explicit.is_none() && self.cmp.preset != Preset::Uncommitted
    }

    pub fn toggle_loc(&mut self, base: bool, cx: &mut Context<Self>) {
        let Some(subject) = self.subject.as_ref().filter(|_| self.has_locs()) else { return };
        let ctx = subject.ref_context();
        let cmp = if base { self.cmp.toggle_base_loc(&ctx) } else { self.cmp.toggle_target_loc(&ctx) };
        self.set_comparison(cmp, cx);
    }

    pub fn set_loc(&mut self, base: bool, loc: Loc, cx: &mut Context<Self>) {
        let Some(subject) = self.subject.as_ref().filter(|_| self.has_locs()) else { return };
        let ctx = subject.ref_context();
        let cmp = if base { self.cmp.set_base_loc(&ctx, loc) } else { self.cmp.set_target_loc(&ctx, loc) };
        self.set_comparison(cmp, cx);
    }

    pub fn set_merge_base(&mut self, merge_base: bool, cx: &mut Context<Self>) {
        if let Some(e) = &self.explicit {
            let spec = DiffSpec { merge_base, ..e.clone() };
            return self.set_explicit(spec, cx);
        }
        let cmp = Comparison { merge_base, ..self.cmp };
        self.set_comparison(cmp, cx);
    }

    /// Whether base and target can trade places: a preset that allows it, or explicit refs
    /// (not the working tree).
    pub fn can_swap(&self) -> bool {
        match &self.explicit {
            Some(e) => matches!(e.target, Target::Rev(_)),
            None => self.cmp.can_swap(),
        }
    }

    pub fn swap(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &self.explicit {
            if let Target::Rev(t) = &e.target {
                let spec = DiffSpec { base: t.clone(), target: Target::Rev(e.base.clone()), ..e.clone() };
                self.set_explicit(spec, cx);
            }
            return;
        }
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
        let cols = self.wrap_cols(false).zip(self.wrap_cols(true));
        self.wrapped_w = if cols.is_some() { self.area_w } else { 0. };
        self.file_cols.clear();
        if let Some(doc) = &self.doc {
            self.trailing = if self.file.is_some() { Vec::new() } else { crate::context::trailing_rows(doc, &self.trailing_done) };
            if cols.is_some() {
                diff_pane::line_columns(doc, &mut self.line_cols);
            }
            let wrap = cols.map(|(full, split)| diff_pane::Wrap { split, full, line_cols: &self.line_cols });
            self.layout = diff_pane::layout(doc, self.one_file.then_some(self.view_file), &self.trailing, wrap, self.file.is_some());
        }
        self.remap_selection();
    }

    /// [`Review::rows_changed`] when only row heights changed (rows keep their indices):
    /// what is on screen, and where a glide is going, stay put.
    pub fn heights_changed(&mut self) {
        if self.layout.is_empty() {
            return self.rows_changed();
        }
        let anchor = |l: &Layout, y: f32| {
            let r = l.row_at(y);
            (r, y - l.top(r))
        };
        let cur = self.scroll_y();
        let (row, off) = anchor(&self.layout, cur);
        let target = self.glide.as_ref().map(|g| anchor(&self.layout, g.to));
        let glide = self.glide.take();
        self.rows_changed();
        let y = (self.layout.top(row) + off).clamp(0., self.max_scroll());
        self.diff_scroll.set_offset(point(px(0.), px(-y)));
        if let (Some(mut g), Some((row, off))) = (glide, target) {
            g.from += y - cur;
            g.last = y;
            g.to = (self.layout.top(row) + off).clamp(0., self.max_scroll());
            self.glide = Some(g);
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
        self.relayout(|doc| doc.set_layout(if on { DocLayout::Split } else { DocLayout::Unified }));
        cx.emit(ReviewEvent::LayoutChanged);
        cx.notify();
    }

    /// Rebuilds the diff's rows and their heights after `change`, keeping the line at the top
    /// of the viewport in place.
    pub fn relayout(&mut self, change: impl FnOnce(&mut DiffDocument)) {
        self.settle_scroll();
        let scroll = self.scroll_y();
        let top = self.top_row();
        let Some(doc) = self.doc.as_mut() else { return };
        // The first line row at or below the top, and where it sits relative to the viewport.
        let anchor = doc.rows.get(top..).unwrap_or_default()
            .iter()
            .position(|r| r.kind == RowKind::Line)
            .and_then(|k| Some((doc.rows[top + k].line()?, self.layout.top(top + k) - scroll)));
        change(doc);
        self.rows_changed();
        let Some(doc) = self.doc.as_ref() else { return };
        let y = match anchor.and_then(|(line, offset)| Some(self.layout.top(doc.line_row(line)? as usize) - offset)) {
            Some(y) => y,
            None => scroll,
        };
        self.set_scroll_y(y);
    }

    /// Font sizes or wrapping changed: every list's row heights follow.
    fn settings_changed(&mut self, cx: &mut Context<Self>) {
        let s = crate::settings::settings(cx);
        (self.wrap, self.smooth) = (s.word_wrap, s.smooth_scroll);
        if !self.smooth {
            self.settle_scroll();
        }
        // Colours and scrolling only need drawing again; wrapping and sizes a new layout.
        let key = (s.word_wrap, crate::theme::metrics());
        if self.laid_out_for != Some(key) {
            self.laid_out_for = Some(key);
            self.relayout(|_| {});
            self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
            self.results_layout = crate::side_panel::results_layout(&self.search);
            self.commit_rows_changed();
            if let Some(h) = self.all_hits.as_mut() {
                h.relayout();
            }
        }
        cx.notify();
    }

    /// In one-file mode, shows the file `row` belongs to; whether that changed the file.
    fn show_file_of_row(&mut self, row: usize) -> bool {
        if !self.one_file {
            return false;
        }
        let Some(file) = self.doc.as_ref().and_then(|d| d.rows.get(row)).map(|r| r.file as usize) else { return false };
        if file == self.view_file {
            return false;
        }
        self.view_file = file;
        self.rows_changed();
        self.set_scroll_y(0.);
        true
    }

    pub fn refresh_tree(&mut self) {
        if let (Some(tree), Some(doc)) = (&self.tree, &self.doc) {
            self.tree_rows = tree.rows(&doc.diff, &self.collapsed_dirs);
            self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
        }
    }

    // ---- scrolling -------------------------------------------------------------------

    pub fn scroll_y(&self) -> f32 {
        crate::vlist::scroll_top(
            f32::from(self.diff_scroll.offset().y),
            self.layout.total() + diff_pane::BOTTOM_PAD,
            f32::from(self.diff_scroll.bounds().size.height),
        )
    }

    pub fn viewport_height(&self) -> f32 {
        f32::from(self.diff_scroll.bounds().size.height).max(1.)
    }

    fn max_scroll(&self) -> f32 {
        (self.content_height() - self.viewport_height()).max(0.)
    }

    /// Height of everything the diff scrolls through.
    pub fn content_height(&self) -> f32 {
        self.layout.total() + diff_pane::BOTTOM_PAD
    }

    /// Scrolls to `y` now (ending any animated scroll).
    pub fn set_scroll_y(&mut self, y: f32) {
        self.glide = None;
        self.diff_scroll.set_offset(point(px(0.), px(-y.clamp(0., self.max_scroll()))));
    }

    /// Scrolls to `y` smoothly; another call while it runs retargets it.
    pub fn glide_to(&mut self, y: f32) {
        let to = y.clamp(0., self.max_scroll());
        if !self.smooth {
            return self.set_scroll_y(to);
        }
        let from = self.scroll_y();
        self.glide = crate::vlist::Glide::new(from, to, std::time::Instant::now());
        if self.glide.is_none() {
            self.set_scroll_y(to);
        }
    }

    /// Where the diff is scrolled to, or is gliding to: what navigation starts from.
    pub fn nav_y(&self) -> f32 {
        self.glide.as_ref().map_or_else(|| self.scroll_y(), |g| g.to)
    }

    /// Ends an animated scroll at its destination (before changing the layout).
    pub fn settle_scroll(&mut self) {
        if let Some(g) = self.glide.take() {
            self.set_scroll_y(g.to);
        }
    }

    /// Row at the top of the viewport (or where it is gliding to), below the sticky file
    /// header.
    pub fn top_row(&self) -> usize {
        self.layout.row_at(self.nav_y() + self.head_h())
    }

    /// Scrolls so `row` sits at the top, under the sticky header unless it is a file header.
    pub fn scroll_to_row(&mut self, row: usize) {
        let other_file = self.show_file_of_row(row);
        let Some(doc) = &self.doc else { return };
        let under_header = if doc.rows[row].kind == RowKind::FileHeader { 0. } else { self.head_h() };
        let y = self.layout.top(row) - under_header;
        if other_file { self.set_scroll_y(y) } else { self.glide_to(y) }
    }

    /// Scrolls `row` into view, centered if it was off screen.
    pub fn reveal_row(&mut self, row: usize) {
        let other_file = self.show_file_of_row(row);
        let top = self.layout.top(row);
        let y = self.nav_y();
        let h = self.viewport_height();
        if top < y + self.head_h() || top + self.layout.height(row) > y + h {
            if other_file { self.set_scroll_y(top - h / 2.) } else { self.glide_to(top - h / 2.) }
        }
    }

    /// The file at the top of the view, whose header is pinned there (or the file last
    /// gone to, while the view is where that left it).
    pub fn current_file(&self) -> Option<usize> {
        let doc = self.doc.as_ref()?;
        if doc.rows.is_empty() {
            return None;
        }
        if self.one_file {
            return Some(self.view_file);
        }
        if let Some((file, y, header)) = self.nav_file
            && doc.is_shown(file)
            && (self.nav_y() - y).abs() < 0.5
            && (self.layout.top(doc.file_rows[file] as usize) - header).abs() < 0.5
        {
            return Some(file);
        }
        Some(doc.file_at_row(self.layout.row_at(self.nav_y())))
    }

    /// The file being read: the one with the most of the view (the topmost of equals); in
    /// one-file mode, the file shown.
    pub fn file_in_view(&self) -> Option<usize> {
        let doc = self.doc.as_ref()?;
        if doc.rows.is_empty() {
            return None;
        }
        if self.one_file {
            return Some(self.view_file);
        }
        let (top, bottom) = (self.nav_y() + self.head_h(), self.nav_y() + self.viewport_height());
        let mut shares: Vec<(usize, f32)> = Vec::new();
        for row in self.layout.visible(top, (bottom - top).max(1.), 0) {
            let seen = (self.layout.top(row) + self.layout.height(row)).min(bottom) - self.layout.top(row).max(top);
            let file = doc.rows[row].file as usize;
            match shares.last_mut() {
                Some((f, h)) if *f == file => *h += seen.max(0.),
                _ => shares.push((file, seen.max(0.))),
            }
        }
        // `max_by` keeps the last of equals: look from the bottom up.
        shares.iter().rev().max_by(|a, b| a.1.total_cmp(&b.1)).map(|&(f, _)| f).or_else(|| self.current_file())
    }

    /// Whether `row` is on screen, below the sticky header.
    pub fn row_on_screen(&self, row: usize) -> bool {
        let (top, bottom) = (self.nav_y() + self.head_h(), self.nav_y() + self.viewport_height());
        self.layout.top(row) < bottom && self.layout.top(row) + self.layout.height(row) > top
    }

    /// Scrolls `file`'s header to the top (as far as it goes); a file the filter hides
    /// stays hidden.
    pub fn go_to_file(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref().filter(|d| d.is_shown(file)) else { return };
        let row = doc.file_rows[file] as usize;
        self.scroll_to_row(row);
        self.nav_file = Some((file, self.nav_y(), self.layout.top(row)));
        cx.notify();
    }

    fn step_file(&mut self, forward: bool, cx: &mut Context<Self>) {
        let (Some(doc), Some(file)) = (&self.doc, self.current_file()) else { return };
        let pos = doc.position[file] as i64;
        // Going back from inside a file first returns to its own header.
        let own_header = doc.file_rows[file] as usize;
        let target = if !forward && self.layout.top(own_header) < self.nav_y() - 0.5 {
            pos
        } else {
            pos + if forward { 1 } else { -1 }
        };
        if let Some(&f) = usize::try_from(target).ok().and_then(|t| doc.order.get(t)) {
            self.go_to_file(f as usize, cx);
        }
    }

    fn step_hunk(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref().filter(|d| !d.rows.is_empty()) else { return };
        let cur = if self.one_file {
            if !doc.is_shown(self.view_file) {
                return;
            }
            // Other files' rows have no height: the row at the top can be any of them.
            let span = diff_pane::file_span(doc, self.view_file);
            self.top_row().clamp(span.start, span.end - 1)
        } else {
            self.top_row()
        };
        let is_hunk = |r: usize| doc.rows[r].kind == RowKind::HunkHeader;
        let found = if forward {
            (cur + 1..doc.rows.len()).find(|&r| is_hunk(r))
        } else {
            (0..cur).rev().find(|&r| is_hunk(r))
        };
        let before = (self.nav_y(), self.view_file);
        if let Some(r) = found {
            self.scroll_to_row(r);
        }
        // Nowhere left to scroll (end of a file or of the diff): the next file instead.
        if (self.nav_y(), self.view_file) == before && self.one_file {
            self.step_file(forward, cx);
        }
        cx.notify();
    }

    // ---- editor ----------------------------------------------------------------------

    /// The file on disk for `file`, when the reviewed side is this worktree's checkout.
    pub fn editor_path(&self, file: usize) -> Option<PathBuf> {
        let f = self.doc.as_ref()?.diff.files.get(file)?;
        f.new_path.as_ref().and_then(|p| Some(self.checkout()?.join(p)))
    }

    /// The worktree, when what is shown is its checkout.
    fn checkout(&self) -> Option<&Path> {
        let info = self.info.as_ref()?;
        let subject = self.subject.as_ref()?;
        let target = match &self.file {
            Some(f) => f.version.rev.clone().map_or(Target::WorkingTree, Target::Rev),
            None => self.spec()?.target,
        };
        let target_is_checkout = match target {
            Target::WorkingTree => true,
            Target::Rev(r) => subject.checked_out && (r == subject.branch || r == "HEAD"),
        };
        // A single commit's lines needn't match the file on disk.
        let on_disk = !matches!(self.shown, Selection::Commit(_));
        (on_disk && target_is_checkout).then_some(info.root.as_path())
    }

    /// New-side line at the top of the viewport within `file` (or its first hunk).
    pub fn current_line(&self, file: usize) -> Option<u32> {
        let doc = self.doc.as_ref()?;
        let from = self.top_row().max(doc.file_rows[file] as usize);
        let in_view = doc.rows[from..]
            .iter()
            .take_while(|r| r.file as usize == file)
            .filter(|r| r.kind == RowKind::Line)
            // The new side of a split row, else the row's one line (no new side: removed).
            .map(|r| if r.right != NO_ROW { r.right } else { r.index })
            .map(|l| doc.diff.lines[l as usize].new_no)
            .find(|&n| n > 0);
        in_view.or_else(|| doc.diff.files[file].hunks.first().map(|h| h.new_start))
    }

    pub fn open_in_editor(&mut self, file: usize, line: Option<u32>, cx: &mut Context<Self>) {
        let Some(f) = self.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let line = line.or_else(|| f.hunks.first().map(|h| h.new_start));
        if let Some(path) = f.new_path.clone() {
            self.edit(&path, line, cx);
        }
    }

    /// Opens the file at `rel` in the editor, if what is shown is what is on disk.
    fn edit(&mut self, rel: &str, line: Option<u32>, cx: &mut Context<Self>) {
        let Some(path) = self.checkout().map(|root| root.join(rel)) else { return };
        let settings = crate::persist::Settings::load(&crate::persist::dir().join("settings.json"));
        if let Err(e) = crate::editor::open(&settings, &path, line.unwrap_or(1)) {
            self.say(format!("Editor: {e}").into(), cx);
        }
    }

    /// Shows `notice` for a few seconds.
    pub fn say(&mut self, notice: SharedString, cx: &mut Context<Self>) {
        self.notice = Some(notice);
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

    // ---- search ----------------------------------------------------------------------

    fn on_search_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                if q != self.query {
                    self.query = q;
                    self.rerun_search();
                    self.rerun_commit_search(cx);
                    cx.notify();
                }
            }
            InputEvent::PressEnter { shift, .. } => self.step_match(!*shift, window, cx),
            _ => {}
        }
    }

    /// Ends the search: an empty field, and no results or highlights.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Setting the field's value emits no change: the search follows here.
        self.search_input.update(cx, |s, cx| s.set_value("", window, cx));
        if !self.query.is_empty() {
            self.query.clear();
            self.rerun_search();
            self.rerun_commit_search(cx);
        }
        cx.notify();
    }

    /// Sets the search field's text and searches.
    #[cfg(any(feature = "dev-tools", feature = "bench"))]
    pub fn set_query_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |s, cx| s.set_value(text, window, cx));
        if self.query != text {
            self.query = text.to_owned();
            self.rerun_search();
            self.rerun_commit_search(cx);
        }
        cx.notify();
    }

    /// Searches again: every match is highlighted, none is current (Enter goes to the
    /// first) and the diff stays where it is.
    pub fn rerun_search(&mut self) {
        self.results_serial += 1;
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
        self.select_match(step(self.current_match, forward, n), cx);
    }

    /// n/N, ⌘G: the find bar's matches while it has a query, else the side panel's.
    pub fn step_any_match(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding() { self.step_find(forward, window, cx) } else { self.step_match(forward, window, cx) }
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
        if let Some(m) = self.search.matches.get(ix).copied() {
            self.reveal_line_match(m);
        }
    }

    /// Scrolls match `m` into view, revealing its line if it is folded away.
    pub fn reveal_line_match(&mut self, m: Match) {
        let Some(doc) = self.doc.as_mut() else { return };
        let hidden = doc.line_row(m.line).is_none();
        let row = doc.reveal_line(m.line) as usize;
        if hidden {
            self.rows_changed();
        }
        self.reveal_row(row);
        self.reveal_x(m.line, m.start, m.end);
    }

    pub fn toggle_search_opt(&mut self, f: impl FnOnce(&mut SearchOptions), cx: &mut Context<Self>) {
        f(&mut self.search_opts);
        self.rerun_search();
        self.rerun_commit_search(cx);
        cx.notify();
    }

    // ---- folding ---------------------------------------------------------------------

    pub fn toggle_fold(&mut self, file: usize, cx: &mut Context<Self>) {
        self.settle_scroll();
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

    /// Closes the palette and the ref picker: something else takes the keys, and left open
    /// they could only be closed with the mouse.
    pub fn close_overlays(&mut self, cx: &mut Context<Self>) {
        let open = self.palette.take().is_some() | self.ref_picker.take().is_some();
        if open {
            cx.notify();
        }
    }

    pub fn open_palette(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_some() {
            self.close_overlays(cx);
        }
        let Some(doc) = &self.doc else { return };
        let version = self.version(false);
        let source = Source {
            repo: self.repo.clone(),
            rev: version.as_ref().map(|v| self.read_rev(v)),
            // In a file's own tab no file is a changed one.
            changed: if self.file.is_some() { Vec::new() } else { Palette::file_entries(doc) },
            comparison: self.file.is_none(),
        };
        // Its files are this diff's: another one may have replaced it meanwhile.
        let serial = self.doc_serial;
        let palette = cx.new(|cx| Palette::new(source, mode, window, cx));
        let sub = cx.subscribe_in(&palette, window, move |this, _, ev: &PaletteEvent, window, cx| {
            this.palette = None;
            // Focus first, so actions a command dispatches start from the diff (and a
            // command can focus something else).
            window.focus(&this.diff_focus, cx);
            let same_diff = this.doc_serial == serial;
            match ev {
                PaletteEvent::File(f) if same_diff => this.go_to_file(*f, cx),
                PaletteEvent::OpenInEditor(path) => this.edit(path, None, cx),
                PaletteEvent::Other(path) => {
                    if let Some(version) = version.clone() {
                        cx.emit(ReviewEvent::OpenFile { file: FileRef { path: path.clone(), version }, line: None });
                    }
                }
                PaletteEvent::Command(c) => c.run(this, window, cx),
                _ => {}
            }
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
        let el = el
            .on_action(cx.listener(|this, _: &GoToFile, window, cx| this.open_palette(Mode::Files, window, cx)))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| this.open_palette(Mode::Commands, window, cx)))
            .on_action(cx.listener(|this, _: &FocusDiff, window, cx| window.focus(&this.diff_focus, cx)))
            .on_action(cx.listener(|this, _: &OpenInEditor, _, cx| {
                if let Some(f) = this.current_file() {
                    let line = this.current_line(f);
                    this.open_in_editor(f, line, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Fetch, _, cx| this.fetch(cx)))
            // Esc in the diff closes what is open, nearest first; the search last.
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                if this.find.is_some() {
                    this.close_find(window, cx);
                } else if this.compare_open {
                    this.toggle_compare(cx);
                } else if this.clear_selection() {
                    cx.notify();
                } else if !this.query.is_empty() {
                    this.clear_search(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectAllInFile, _, cx| this.select_file(cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| this.copy_path(true, cx)))
            .on_action(cx.listener(|this, _: &CopyRelativePath, _, cx| this.copy_path(false, cx)))
            .on_action(cx.listener(|this, _: &FindInFile, window, cx| this.open_find(window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.step_any_match(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindPrev, window, cx| this.step_any_match(false, window, cx)))
            .on_action(cx.listener(|this, _: &NextMatch, window, cx| this.step_any_match(true, window, cx)))
            .on_action(cx.listener(|this, _: &PrevMatch, window, cx| this.step_any_match(false, window, cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll_by(metrics().line_h * 3., cx)))
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll_by(-metrics().line_h * 3., cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_by(this.viewport_height() - 80., cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_by(80. - this.viewport_height(), cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroll_by(f32::MIN / 4., cx)))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll_by(f32::MAX / 4., cx)));
        if self.file.is_some() {
            return el;
        }
        el.on_action(cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)))
            .on_action(cx.listener(|this, _: &FilterFiles, window, cx| {
                this.set_search_mode(crate::file_filter::SearchMode::Files, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PrevCommit, _, cx| this.step_commit(false, cx)))
            .on_action(cx.listener(|this, _: &NextCommit, _, cx| this.step_commit(true, cx)))
            .on_action(cx.listener(|this, _: &CompareOptions, _, cx| this.toggle_compare(cx)))
            .on_action(cx.listener(|this, _: &SwapSides, _, cx| this.swap(cx)))
            .on_action(cx.listener(|this, _: &PresetUncommitted, _, cx| this.pick_preset(Preset::Uncommitted, cx)))
            .on_action(cx.listener(|this, _: &PresetLocalBase, _, cx| this.pick_preset(Preset::LocalBase, cx)))
            .on_action(cx.listener(|this, _: &PresetRemoteBase, _, cx| this.pick_preset(Preset::RemoteBase, cx)))
            .on_action(cx.listener(|this, _: &PresetUpstream, _, cx| this.pick_preset(Preset::Upstream, cx)))
            .on_action(cx.listener(|this, _: &PresetRemotePr, _, cx| this.pick_preset(Preset::RemotePr, cx)))
            .on_action(cx.listener(|this, _: &NextHunk, _, cx| this.step_hunk(true, cx)))
            .on_action(cx.listener(|this, _: &PrevHunk, _, cx| this.step_hunk(false, cx)))
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.step_file(true, cx)))
            .on_action(cx.listener(|this, _: &PrevFile, _, cx| this.step_file(false, cx)))
            .on_action(cx.listener(|this, _: &CollapseAllFiles, _, cx| this.set_all_folded(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFiles, _, cx| this.set_all_folded(false, cx)))
            .on_action(cx.listener(|this, _: &CollapseAllFolders, _, cx| this.set_all_dirs_collapsed(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFolders, _, cx| this.set_all_dirs_collapsed(false, cx)))
    }

    pub fn scroll_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        self.glide_to(self.nav_y() + dy);
        cx.notify();
    }

    // ---- chrome ----------------------------------------------------------------------

    fn render_status_bar(&self) -> impl IntoElement {
        let mut left = format!("{} · {}", self.project, self.branch);
        if let Some(mb) = &self.merge_base {
            left.push_str(&format!("  ·  merge-base {mb}"));
        }
        let thousands = |n: usize| dv_core::doc::fmt_thousands(n as u64);
        let pos = match (&self.doc, self.current_file()) {
            (Some(doc), _) if self.file.is_some() => match doc.diff.lines.len() {
                1 => "1 line".to_owned(),
                n => format!("{} lines", thousands(n)),
            },
            (Some(doc), Some(f)) => format!("File {} of {}", thousands(doc.position[f] as usize + 1), thousands(doc.order.len())),
            _ => String::new(),
        };
        /// Keys, what they do, and whether only a comparison has them.
        const HINTS: &[(&str, &str, bool)] = &[
            ("⌘P", "Go to file", false),
            ("⇧⌘P", "Commands", false),
            ("⇧⌘F", "Search", true),
            ("⌘L", "Compare", true),
            ("J K", "Next/prev hunk", true),
            ("⇧J ⇧K", "Next/prev file", true),
        ];
        crate::glass::strip(div()
            .h(px(STATUS_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(12.))
            .text_size(tx(11.5))
            .text_color(c(FG_DIM))
            .whitespace_nowrap()
            .child(div().child(left))
            .child(div().min_w(px(120.)).child(pos))
            .child(div().flex_1())
            .children(HINTS.iter().filter(|h| !h.2 || self.file.is_none()).map(|(k, label, _)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(kbd(k))
                    .child(div().child(*label))
            })))
    }
}

pub fn kbd(k: &str) -> impl IntoElement {
    div()
        .px(px(4.))
        .glass_key()
        .text_size(tx(10.5))
        .text_color(c(FG_MUTED))
        .child(k.to_owned())
}

/// A 28 px square toolbar button.
pub fn icon_button(id: &'static str, icon: Icon, tooltip: &'static str, keys: Option<&'static str>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .tip_keys(tooltip, keys)
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_color(c(FG_MUTED))
        .hover(|s| s.bg(ca(HOVER_STRONG)))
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
        self.apply_pending_target(cx);
        if self.pending_target.is_some() && self.doc.is_some() && self.diff_scroll.bounds().size.height <= px(0.) {
            // The diff has no size before its first frame: go there right after this one
            // (asking for another frame while drawing one does nothing).
            cx.defer_in(window, |this, _, cx| this.apply_pending_target(cx));
        }
        if std::mem::take(&mut self.filter_input_stale) {
            let text = self.filter_text.clone();
            self.filter_input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        // Trackpad input, in step with frames, before anything reads where things are.
        crate::smooth::apply(&mut self.side_wheel_input, &self.side_scroll, window);
        if let Some(p) = &mut self.ref_picker {
            crate::smooth::apply(&mut p.wheel_input, &p.scroll, window);
        }
        let d = self.wheel_input.step(std::time::Instant::now());
        if d != 0. {
            let y = self.scroll_y() + d;
            self.set_scroll_y(y);
        }
        if self.wheel_input.active() {
            window.request_animation_frame();
        }
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.sidebar.clone())
            .when(crate::ui::panels(cx).side_open && self.file.is_none(), |d| d.child(self.render_side_panel(window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .children(self.file.is_none().then(|| self.render_commit_header(cx)).flatten())
                    .child(self.render_diff_pane(window, cx)),
            );
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_color(c(FG))
            .font_family(UI_FONT)
            .text_size(tx(13.))
            .key_context(REVIEW)
            .on_drag_move(cx.listener(|_, ev: &gpui::DragMoveEvent<crate::ui::Resize>, window, cx| {
                let edge = ev.drag(cx).0;
                let p = crate::ui::panels(cx);
                let left = match edge {
                    crate::ui::Edge::Sidebar => 0.,
                    crate::ui::Edge::SidePanel if p.sidebar_open => p.sidebar_w,
                    crate::ui::Edge::SidePanel => 0.,
                };
                let next = crate::ui::resized(p, edge, f32::from(ev.event.position.x), left, f32::from(window.viewport_size().width));
                if next != p {
                    cx.set_global(next);
                    cx.notify();
                }
            }));
        let bar = match self.file.clone() {
            Some(f) => self.render_file_bar(&f, cx).into_any_element(),
            None => self.render_compare_bar(cx).into_any_element(),
        };
        self.register_actions(root, cx)
            .child(bar)
            .child(body)
            .child(self.render_status_bar())
            .when_some(self.notice.clone(), |el, n| {
                el.child(
                    div().absolute().bottom(px(STATUS_BAR_H + 14.)).left_0().right_0().flex().justify_center().child(crate::ui::toast(
                        n,
                        cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                            this.notice = None;
                            cx.notify();
                        }),
                    )),
                )
            })
            .when(self.compare_open, |el| el.child(self.render_compare_popover(cx)))
            .when_some(self.palette.clone(), |el, p| el.child(p))
    }
}

/// The merge base `spec` compares from, if it does.
fn merge_base(repo: &Repo, spec: &DiffSpec) -> Option<String> {
    let target = match &spec.target {
        Target::Rev(t) => t,
        Target::WorkingTree => "HEAD",
    };
    spec.merge_base.then(|| repo::merge_base(repo, &spec.base, target).ok().flatten()).flatten()
}

/// The match after (`forward`) or before `current` of `n`, round the end; with none
/// current, the first or the last.
pub fn step(current: Option<usize>, forward: bool, n: usize) -> usize {
    match current {
        None if forward => 0,
        None => n - 1,
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
    }
}

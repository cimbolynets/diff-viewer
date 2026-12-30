//! ⌘P: go to a file, the changed ones first. With a `>` prefix (⇧⌘P): run a command; with a `:`
//! (⌃G): go to a line.

use crate::actions::*;
use crate::diff_pane::{counts, eid};
use crate::review::{Review, kbd};
use crate::glass;
use crate::popup;
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::compare::Preset;
use dv_core::model::FileStatus;
use dv_core::{DiffDocument, Repo};
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, EventEmitter, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, StyledText, Styled, Subscription, TextRun,
    Window, div, font, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use std::collections::HashMap;

/// Of its list.
const HEIGHT: f32 = 352.;
/// Results listed of a kind.
const MAX_RESULTS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Files,
    Commands,
    Line,
}

impl Mode {
    fn prefix(self) -> &'static str {
        match self {
            Mode::Files => "",
            Mode::Commands => ">",
            Mode::Line => ":",
        }
    }

    /// What `text` asks for, and the query in it.
    fn of(text: &str) -> (Mode, &str) {
        let of = |mode: Mode| Some((mode, text.strip_prefix(mode.prefix())?.trim()));
        of(Mode::Commands).or_else(|| of(Mode::Line)).unwrap_or((Mode::Files, text.trim()))
    }
}

/// What a palette looks through.
pub struct Source {
    pub repo: Repo,
    /// The version its files are of (the working tree: `Some(None)`), if known.
    pub rev: Option<Option<String>>,
    pub changed: Vec<FileEntry>,
    /// Opened over a comparison, not a file.
    pub comparison: bool,
    /// The keys are about a comment.
    pub comment: bool,
    /// Of the worktree: a path can be written with it.
    pub root: Option<std::path::PathBuf>,
    /// The file that a line is of.
    pub current: Option<(usize, String)>,
}

pub struct FileEntry {
    pub file: usize,
    pub path: String,
    pub status: FileStatus,
    pub additions: u32,
    pub deletions: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    CollapseAllFiles,
    ExpandAllFiles,
    CollapseAllFolders,
    ExpandAllFolders,
    Search,
    SearchRepository,
    GoToDefinition,
    FindReferences,
    FindInFile,
    FilterFiles,
    GoToFile,
    BrowseFiles,
    Revision,
    GoToLine,
    NextComment,
    Reply,
    ToggleResolved,
    NextUnseen,
    SeeAll,
    FoldFile,
    MarkViewed,
    SinceViewed,
    Preview,
    NextUnviewed,
    ClearViewed,
    ToggleWrap,
    CopyPath,
    CopyRelativePath,
    CompareOptions,
    Fetch,
    Swap,
    Preset(Preset),
    /// A window-level action, handled by the workspace.
    Window(WindowCommand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCommand {
    Switcher,
    NewTab,
    CloseTab,
    ReopenTab,
    Keys,
    ToggleSidebar,
    AddRepository,
    Back,
    Forward,
    OpenInEditor,
    LayoutOneFile,
    LayoutScroll,
    ViewUnified,
    ViewSplit,
    ToggleSidePanel,
    ShowFiles,
    ShowCommits,
    ShowComments,
    Settings,
}

impl Command {
    pub const ALL: &[Command] = &[
        Command::CollapseAllFiles,
        Command::ExpandAllFiles,
        Command::CollapseAllFolders,
        Command::ExpandAllFolders,
        Command::FoldFile,
        Command::MarkViewed,
        Command::SinceViewed,
        Command::Preview,
        Command::NextUnviewed,
        Command::ClearViewed,
        Command::NextUnseen,
        Command::SeeAll,
        Command::Fetch,
        Command::CompareOptions,
        Command::Swap,
        Command::Preset(Preset::Uncommitted),
        Command::Preset(Preset::LocalBase),
        Command::Preset(Preset::RemoteBase),
        Command::Preset(Preset::Upstream),
        Command::Preset(Preset::RemotePr),
        Command::Window(WindowCommand::LayoutOneFile),
        Command::Window(WindowCommand::LayoutScroll),
        Command::Window(WindowCommand::ViewUnified),
        Command::Window(WindowCommand::ViewSplit),
        Command::ToggleWrap,
        Command::Window(WindowCommand::OpenInEditor),
        Command::Window(WindowCommand::Switcher),
        Command::Window(WindowCommand::NewTab),
        Command::Window(WindowCommand::CloseTab),
        Command::Window(WindowCommand::ReopenTab),
        Command::Window(WindowCommand::ToggleSidebar),
        Command::Window(WindowCommand::ToggleSidePanel),
        Command::Window(WindowCommand::ShowFiles),
        Command::Window(WindowCommand::ShowCommits),
        Command::Window(WindowCommand::ShowComments),
        Command::Window(WindowCommand::Settings),
        Command::Window(WindowCommand::Keys),
        Command::Window(WindowCommand::AddRepository),
        Command::Search,
        Command::SearchRepository,
        Command::GoToDefinition,
        Command::FindReferences,
        Command::Window(WindowCommand::Back),
        Command::Window(WindowCommand::Forward),
        Command::FindInFile,
        Command::FilterFiles,
        Command::GoToFile,
        Command::BrowseFiles,
        Command::Revision,
        Command::GoToLine,
        Command::NextComment,
        Command::Reply,
        Command::ToggleResolved,
        Command::CopyPath,
        Command::CopyRelativePath,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Command::CompareOptions => "Compare options",
            Command::Fetch => "Fetch",
            Command::Swap => "Swap base and target",
            Command::Preset(Preset::Uncommitted) => "Preset: Uncommitted",
            Command::Preset(Preset::LocalBase) => "Preset: Local base",
            Command::Preset(Preset::RemoteBase) => "Preset: Remote base",
            Command::Preset(Preset::Upstream) => "Preset: Upstream",
            Command::Preset(Preset::RemotePr) => "Preset: Remote PR",
            Command::Preset(Preset::Custom) => "Preset: Custom",
            Command::CollapseAllFiles => "Collapse all files",
            Command::ExpandAllFiles => "Expand all files",
            Command::CollapseAllFolders => "Collapse all folders",
            Command::ExpandAllFolders => "Expand all folders",
            Command::Search => "Search all files",
            Command::SearchRepository => "Search repository",
            Command::GoToDefinition => "Go to definition",
            Command::FindReferences => "Find references",
            Command::FindInFile => "Find in file",
            Command::FilterFiles => "Filter files",
            Command::GoToFile => "Go to file",
            Command::BrowseFiles => "Browse files",
            Command::Revision => "Go to revision",
            Command::GoToLine => "Go to line",
            Command::NextComment => "Next comment",
            Command::Reply => "Reply to comment",
            Command::ToggleResolved => "Resolve or reopen comment",
            Command::FoldFile => "Fold file",
            Command::MarkViewed => "Mark file viewed",
            Command::SinceViewed => "Toggle new since viewed",
            Command::Preview => "Toggle Markdown preview",
            Command::NextUnviewed => "Next file not viewed",
            Command::ClearViewed => "Clear viewed marks",
            Command::NextUnseen => "Next new message",
            Command::SeeAll => "Mark all messages seen",
            Command::ToggleWrap => "Toggle word wrap",
            Command::CopyPath => "Copy path of current file",
            Command::CopyRelativePath => "Copy relative path of current file",
            Command::Window(w) => match w {
                WindowCommand::Switcher => "Switch branch or worktree",
                WindowCommand::NewTab => "New tab",
                WindowCommand::CloseTab => "Close tab",
                WindowCommand::ReopenTab => "Reopen closed tab",
                WindowCommand::Keys => "Keys",
                WindowCommand::ToggleSidebar => "Toggle workspace sidebar",
                WindowCommand::ToggleSidePanel => "Toggle files panel",
                WindowCommand::ShowFiles => "Show files",
                WindowCommand::ShowCommits => "Show commits",
                WindowCommand::ShowComments => "Show comments",
                WindowCommand::Settings => "Settings",
                WindowCommand::AddRepository => "Add repository…",
                WindowCommand::Back => "Back",
                WindowCommand::Forward => "Forward",
                WindowCommand::OpenInEditor => "Open in editor",
                WindowCommand::LayoutOneFile => "Layout: one file at a time",
                WindowCommand::LayoutScroll => "Layout: all files in one scroll",
                WindowCommand::ViewUnified => "Unified view",
                WindowCommand::ViewSplit => "Split view",
            },
        }
    }

    /// Whether it acts on a comparison, so not in a file's own tab.
    fn needs_comparison(self) -> bool {
        use Command::*;
        use WindowCommand as W;
        matches!(
            self,
            CollapseAllFiles
                | ExpandAllFiles
                | ExpandAllFolders
                | FoldFile
                | MarkViewed
                | SinceViewed
                | NextUnviewed
                | ClearViewed
                | NextComment
                | NextUnseen
                | SeeAll
                | Search
                | FilterFiles
                | CompareOptions
                | Swap
                | Preset(_)
        ) || matches!(self, Window(W::ShowCommits | W::ShowComments | W::LayoutOneFile | W::LayoutScroll | W::ViewUnified | W::ViewSplit))
    }

    /// Whether it acts on the file in view.
    fn needs_file(self) -> bool {
        use Command::*;
        matches!(
            self,
            FoldFile | MarkViewed | SinceViewed | Preview | GoToDefinition | FindReferences | FindInFile | GoToLine | CopyPath | CopyRelativePath | Window(WindowCommand::OpenInEditor)
        )
    }

    pub fn key(self) -> &'static str {
        match self {
            Command::CollapseAllFiles => "⌥⌘[",
            Command::ExpandAllFiles => "⌥⌘]",
            Command::Search => "⇧⌘F",
            Command::SearchRepository => "⇧R",
            Command::GoToDefinition => "D",
            Command::FindReferences => "R",
            Command::Window(WindowCommand::Back) => "⌘[",
            Command::Window(WindowCommand::Forward) => "⌘]",
            Command::FindInFile => "⌘F",
            Command::GoToFile => "⌘P",
            Command::BrowseFiles => "⇧⌘E",
            Command::Revision => "⌘L",
            Command::GoToLine => "⌃G",
            Command::NextComment => "M",
            Command::Reply => "C",
            Command::ToggleResolved => "⇧C",
            Command::FoldFile => "F",
            Command::MarkViewed => "V",
            Command::SinceViewed => "⌥V",
            Command::Preview => "P",
            Command::NextUnviewed => "⇧V",
            Command::NextUnseen => "U",
            Command::ToggleWrap => "⌥Z",
            Command::CopyPath => "⌥⌘C",
            Command::CopyRelativePath => "⌥⇧⌘C",
            Command::CompareOptions => "⌘L",
            Command::Fetch => "⌘R",
            Command::Preset(p) => crate::compare_bar::preset_key(p),
            Command::Window(WindowCommand::Switcher) => "⌘K",
            Command::Window(WindowCommand::NewTab) => "⌘T",
            Command::Window(WindowCommand::CloseTab) => "⌘W",
            Command::Window(WindowCommand::ReopenTab) => "⇧⌘T",
            Command::Window(WindowCommand::Keys) => "?",
            Command::Window(WindowCommand::ViewUnified | WindowCommand::ViewSplit) => "S",
            Command::Window(WindowCommand::ToggleSidebar) => "⌥⌘B",
            Command::Window(WindowCommand::ToggleSidePanel) => "⌘B",
            Command::Window(WindowCommand::ShowFiles) => "⌃1",
            Command::Window(WindowCommand::ShowCommits) => "⌃2",
            Command::Window(WindowCommand::ShowComments) => "⌃3",
            Command::Window(WindowCommand::Settings) => "⌘,",
            Command::Window(WindowCommand::AddRepository) => "⌘O",
            Command::Window(WindowCommand::OpenInEditor) => "⌘E",
            _ => "",
        }
    }

    pub fn run(self, review: &mut Review, window: &mut Window, cx: &mut Context<Review>) {
        match self {
            Command::CollapseAllFiles => review.set_all_folded(true, cx),
            Command::ExpandAllFiles => review.set_all_folded(false, cx),
            Command::CollapseAllFolders if review.file.is_some() => review.fold_explorer(cx),
            Command::CollapseAllFolders => review.set_all_dirs_collapsed(true, cx),
            Command::ExpandAllFolders => review.set_all_dirs_collapsed(false, cx),
            Command::Search => window.dispatch_action(Box::new(FocusSearch), cx),
            Command::SearchRepository => window.dispatch_action(Box::new(SearchRepository), cx),
            Command::GoToDefinition => window.dispatch_action(Box::new(GoToDefinition), cx),
            Command::FindReferences => window.dispatch_action(Box::new(FindReferences), cx),
            Command::FindInFile => window.dispatch_action(Box::new(FindInFile), cx),
            Command::FilterFiles => review.open_filter(window, cx),
            Command::GoToFile => window.dispatch_action(Box::new(GoToFile), cx),
            Command::BrowseFiles => window.dispatch_action(Box::new(BrowseFiles), cx),
            Command::Revision => window.dispatch_action(Box::new(CompareOptions), cx),
            Command::GoToLine => window.dispatch_action(Box::new(GoToLine), cx),
            Command::NextComment => review.next_comment(true, cx),
            Command::Reply => review.reply_to_held(window, cx),
            Command::ToggleResolved => review.toggle_resolved(window, cx),
            Command::FoldFile => review.fold_current(cx),
            Command::MarkViewed => review.mark_current_viewed(cx),
            Command::SinceViewed => review.toggle_current_since_viewed(cx),
            Command::Preview => review.toggle_current_preview(cx),
            Command::NextUnviewed => review.next_unviewed(cx),
            Command::ClearViewed => review.clear_viewed(cx),
            Command::NextUnseen => review.next_unseen(true, cx),
            Command::SeeAll => review.see_all(cx),
            Command::ToggleWrap => window.dispatch_action(Box::new(ToggleWrap), cx),
            Command::CopyPath => review.copy_path(true, cx),
            Command::CopyRelativePath => review.copy_path(false, cx),
            Command::CompareOptions => review.toggle_compare(window, cx),
            Command::Fetch => review.fetch(cx),
            Command::Swap => review.swap(cx),
            Command::Preset(p) => review.pick_preset(p, cx),
            Command::Window(w) => {
                let action: Box<dyn gpui::Action> = match w {
                    WindowCommand::Switcher => Box::new(OpenSwitcher),
                    WindowCommand::NewTab => Box::new(NewTab),
                    WindowCommand::CloseTab => Box::new(CloseTab),
                    WindowCommand::ReopenTab => Box::new(ReopenTab),
                    WindowCommand::Keys => Box::new(ShowKeys),
                    WindowCommand::ToggleSidebar => Box::new(ToggleSidebar),
                    WindowCommand::ToggleSidePanel => Box::new(ToggleSidePanel),
                    WindowCommand::ShowFiles => Box::new(ShowFiles),
                    WindowCommand::ShowCommits => Box::new(ShowCommits),
                    WindowCommand::ShowComments => Box::new(ShowComments),
                    WindowCommand::Settings => Box::new(OpenSettings),
                    WindowCommand::AddRepository => Box::new(AddRepository),
                    WindowCommand::Back => Box::new(GoBack),
                    WindowCommand::Forward => Box::new(GoForward),
                    WindowCommand::OpenInEditor => Box::new(OpenInEditor),
                    WindowCommand::LayoutOneFile => Box::new(LayoutOneFile),
                    WindowCommand::LayoutScroll => Box::new(LayoutScroll),
                    WindowCommand::ViewUnified => Box::new(ViewUnified),
                    WindowCommand::ViewSplit => Box::new(ViewSplit),
                };
                window.dispatch_action(action, cx);
            }
        }
    }
}

pub enum PaletteEvent {
    /// A changed file.
    File(usize, Option<u32>),
    /// Another file of the version.
    Other(String, Option<u32>),
    /// A file, whole in a tab that stays; of the changed ones, which.
    NewTab(String, Option<usize>, Option<u32>),
    OpenInEditor(String, Option<u32>),
    /// Of the file that was current when it opened.
    Line(usize, u32),
    Command(Command),
    Dismissed,
}

/// `hits`: char indices of the matched query characters.
enum Item {
    /// What those after it are, and how many there are in all.
    Heading(&'static str, usize),
    File { entry: usize, hits: Vec<usize> },
    Other { path: usize, hits: Vec<usize> },
    Command { cmd: Command, hits: Vec<usize> },
    Line(u32),
}

/// How what is selected is opened.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Here,
    NewTab,
    Editor,
}

pub struct Palette {
    pub input: Entity<InputState>,
    source: Source,
    /// Status of each changed file, by path.
    status: HashMap<String, FileStatus>,
    /// The version's other files, once read; asked for when first needed.
    others: Vec<String>,
    others_asked: bool,
    others_read: bool,
    items: Vec<Item>,
    mode: Mode,
    /// The line asked for with a file's name.
    line: Option<u32>,
    /// The one whose path was typed, of the items.
    exact: Option<usize>,
    selected: usize,
    done: bool,
    scroll: ScrollHandle,
    wheel_input: crate::smooth::Smooth,
    _sub: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    /// Changed files in display order.
    pub fn file_entries(doc: &DiffDocument) -> Vec<FileEntry> {
        doc.order
            .iter()
            .map(|&f| {
                let d = &doc.diff.files[f as usize];
                FileEntry { file: f as usize, path: d.path().to_owned(), status: d.status, additions: d.counts().0, deletions: d.counts().1 }
            })
            .collect()
    }

    pub fn new(source: Source, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Palette {
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Go to file");
            if mode != Mode::Files {
                s.set_value(mode.prefix(), window, cx);
            }
            s
        });
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                this.refilter(&q, cx);
                cx.notify();
            }
            InputEvent::PressEnter { secondary, .. } => this.confirm(if *secondary { How::NewTab } else { How::Here }, cx),
            _ => {}
        });
        let mut p = Palette {
            input,
            status: source.changed.iter().map(|f| (f.path.clone(), f.status)).collect(),
            source,
            others: Vec::new(),
            others_asked: false,
            others_read: false,
            items: Vec::new(),
            mode,
            line: None,
            exact: None,
            selected: 0,
            done: false,
            scroll: ScrollHandle::new(),
            wheel_input: Default::default(),
            _sub: sub,
        };
        p.refilter(mode.prefix(), cx);
        p
    }

    /// Lists what matches `text`, from the top.
    pub fn refilter(&mut self, text: &str, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.fill(text);
        self.select_first();
        self.load(cx);
    }

    /// The file whose path was typed, else the first of the list.
    fn first(&self) -> usize {
        self.exact.or_else(|| self.items.iter().position(|i| !matches!(i, Item::Heading(..)))).unwrap_or(0)
    }

    fn select_first(&mut self) {
        self.selected = self.first();
        if self.exact.is_some() {
            self.reveal_selected();
        }
    }

    /// Lists the version's files, the first time they are looked through.
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(rev) = self.source.rev.clone() else { return };
        if self.mode != Mode::Files || std::mem::replace(&mut self.others_asked, true) {
            return;
        }
        let repo = self.source.repo.clone();
        cx.spawn(async move |this, cx| {
            let listed = cx.background_executor().spawn(async move { repo.list_files(rev.as_deref()) }).await;
            crate::pause("palette-files").await;
            this.update(cx, |this, cx| {
                this.others_read = true;
                this.others = listed.unwrap_or_default().into_iter().filter(|p| !this.status.contains_key(p)).collect();
                this.loaded(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Lists again, with what was read since; what was gone on to stays selected.
    fn loaded(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let gone_on = self.selected != self.first();
        self.fill(&text);
        if gone_on {
            self.selected = self.selected.min(self.items.len().saturating_sub(1));
            self.settle_selection(1);
        } else {
            self.select_first();
        }
        cx.notify();
    }

    fn fill(&mut self, text: &str) {
        let (mode, query) = Mode::of(text);
        let letters = |query: &str| query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect::<Vec<char>>();
        let q = letters(query);
        self.mode = mode;
        (self.line, self.exact) = (None, None);
        if mode == Mode::Files {
            // `a.ts:73`, unless that is all in a name.
            let (path, line) = crate::mentions::split(query);
            let path = crate::mentions::inside(path, self.source.root.as_deref());
            self.items = self.files(&letters(path));
            if !self.items.is_empty() {
                self.line = line;
                self.exact = self.items.iter().position(|i| match i {
                    Item::File { entry, .. } => self.source.changed[*entry].path == path,
                    Item::Other { path: other, .. } => self.others[*other] == path,
                    _ => false,
                });
                return;
            }
        }
        self.items = match mode {
            Mode::Commands => self.commands(&q),
            Mode::Files => self.files(&q),
            Mode::Line => query.parse().ok().filter(|&n| n > 0 && self.source.current.is_some()).map(Item::Line).into_iter().collect(),
        };
    }

    fn commands(&self, q: &[char]) -> Vec<Item> {
        let Source { comparison, comment, current, .. } = &self.source;
        let fits = |c: &Command| if *comparison { *c != Command::Revision } else { !c.needs_comparison() };
        let all = Command::ALL.iter().copied().filter(|c| fits(c) && (current.is_some() || !c.needs_file()) && (*comment || !matches!(c, Command::Reply | Command::ToggleResolved)));
        let found = matching(all, q, |cmd, buf| {
            buf.extend(cmd.label().chars());
            fuzzy_from(q, buf, 0)
        });
        section("Commands", found.len(), found.into_iter().map(|(cmd, hits)| Item::Command { cmd, hits }))
    }

    fn files(&self, q: &[char]) -> Vec<Item> {
        let path_score = |path: &str, buf: &mut Vec<char>| {
            if !has_letters(path, q) {
                return None;
            }
            buf.extend(path.chars());
            fuzzy_path(q, buf)
        };
        let changed = matching(0..self.source.changed.len(), q, |&i, buf| path_score(&self.source.changed[i].path, buf));
        let others = matching(0..self.others.len(), q, |&i, buf| path_score(&self.others[i], buf));
        let mut items = section("Changed", changed.len(), changed.into_iter().map(|(entry, hits)| Item::File { entry, hits }));
        let what = if self.source.comparison { "Other files" } else { "Files" };
        items.extend(section(what, others.len(), others.into_iter().map(|(path, hits)| Item::Other { path, hits })));
        items
    }

    fn confirm(&mut self, how: How, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        let path = match self.items.get(self.selected) {
            Some(Item::File { entry, .. }) => Some(&self.source.changed[*entry].path),
            Some(Item::Other { path, .. }) => Some(&self.others[*path]),
            _ => None,
        };
        let ev = match self.items.get(self.selected) {
            Some(item @ (Item::File { .. } | Item::Other { .. })) if how != How::Here => {
                let path = path.expect("a file's").clone();
                let changed = if let Item::File { entry, .. } = item { Some(self.source.changed[*entry].file) } else { None };
                if how == How::NewTab { PaletteEvent::NewTab(path, changed, self.line) } else { PaletteEvent::OpenInEditor(path, self.line) }
            }
            Some(Item::File { entry, .. }) => PaletteEvent::File(self.source.changed[*entry].file, self.line),
            Some(Item::Other { path, .. }) => PaletteEvent::Other(self.others[*path].clone(), self.line),
            Some(Item::Command { cmd, .. }) => PaletteEvent::Command(*cmd),
            Some(Item::Line(n)) => match &self.source.current {
                Some((file, _)) => PaletteEvent::Line(*file, *n),
                None => return,
            },
            Some(Item::Heading(..)) | None => return,
        };
        self.done = true;
        cx.emit(ev);
    }

    fn pick(&mut self, ix: usize, how: How, cx: &mut Context<Self>) {
        self.selected = ix;
        self.confirm(how, cx);
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.done {
            self.done = true;
            cx.emit(PaletteEvent::Dismissed);
        }
    }

    #[cfg(all(test, feature = "dev-tools"))]
    pub fn listed_commands(&self) -> Vec<&'static str> {
        self.items.iter().filter_map(|i| if let Item::Command { cmd, .. } = i { Some(cmd.label()) } else { None }).collect()
    }

    /// Moves the selection on past a heading.
    fn settle_selection(&mut self, delta: isize) {
        let n = self.items.len() as isize;
        while matches!(self.items.get(self.selected), Some(Item::Heading(..))) {
            self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n as isize) as usize;
        self.settle_selection(delta);
        self.reveal_selected();
        cx.notify();
    }

    fn reveal_selected(&mut self) {
        let layout = self.layout();
        // The heading over the first one of its kind comes into view with it.
        let first = self.selected.checked_sub(1).filter(|&i| matches!(self.items[i], Item::Heading(..))).unwrap_or(self.selected);
        popup::reveal(&self.scroll, &layout, first, self.selected);
    }

    fn layout(&self) -> Layout {
        Layout::new(self.items.iter().map(|i| if matches!(i, Item::Heading(..)) { ux(popup::LABEL_H) } else { ux(popup::ROW_H) }))
    }

    /// More files are on their way.
    fn is_loading(&self) -> bool {
        self.mode == Mode::Files && self.others_asked && !self.others_read
    }

    /// What the list says when it is empty.
    fn nothing(&self, text: &str) -> &'static str {
        match self.mode {
            Mode::Commands => "No command matches",
            Mode::Line => "Line number",
            _ if self.is_loading() => "",
            Mode::Files if self.others_asked && self.others.is_empty() && text.is_empty() => "",
            Mode::Files => "No file matches",
        }
    }

    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        if let Item::Heading(text, n) = self.items[ix] {
            return popup::label(text, n).into_any_element();
        }
        let row = popup::row(eid("palette", ix), ix == self.selected)
            .when(ix == self.selected, |d| d.debug_selector(|| "palette-selected".to_owned()))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.pick(ix, if ev.modifiers().secondary(cx) { How::NewTab } else { How::Here }, cx)));
        // Where in the file selected.
        let line = self.line.filter(|_| ix == self.selected).map(|n| popup::aside(format!("Line {n}")));
        match &self.items[ix] {
            Item::Heading(..) => row.into_any_element(),
            Item::Command { cmd, hits } => row
                .child(div().flex_1().child(highlighted(cmd.label(), hits, c(FG), c(FUZZY_HIT), false)))
                .when(!cmd.key().is_empty(), |d| d.child(kbd(cmd.key())))
                .into_any_element(),
            Item::File { entry, hits } => {
                let f = &self.source.changed[*entry];
                row.child(file_row(Some(f.status), &f.path, hits)).children(line).child(counts(f.additions as u64, f.deletions as u64)).into_any_element()
            }
            Item::Line(n) => {
                let name = self.source.current.as_ref().map_or("", |(_, p)| p.rsplit('/').next().unwrap_or(p));
                row.child(div().flex_1().child(format!("Line {n}"))).child(popup::aside(name.to_owned())).into_any_element()
            }
            Item::Other { path, hits } => row.child(file_row(None, &self.others[*path], hits)).children(line).into_any_element(),
        }
    }
}

/// A file's status when it changed, its kind's glyph (as in the tree), its name, and the directory
/// it is in.
fn file_row(status: Option<FileStatus>, path: &str, hits: &[usize]) -> impl IntoElement {
    let glyph = format!("palette-glyph:{path}");
    let cut = path.rfind('/').map_or(0, |i| i + 1);
    let cut_chars = path[..cut].chars().count();
    let name_hits: Vec<usize> = hits.iter().filter(|&&h| h >= cut_chars).map(|h| h - cut_chars).collect();
    let dir_hits: Vec<usize> = hits.iter().copied().filter(|&h| h < cut_chars).collect();
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .when_some(status, |d, s| d.child(div().w(px(12.)).flex_none().child(crate::file_mark::letter(s))))
        .child(div().flex_none().flex().debug_selector(move || glyph).child(crate::file_mark::glyph(path)))
        .child(div().flex_none().child(highlighted(&path[cut..], &name_hits, c(FG), c(FUZZY_HIT), true)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_size(tx(SECONDARY))
                .child(highlighted(path[..cut].trim_end_matches('/'), &dir_hits, c(FG_DIM), c(FG), true)),
        )
}

/// `items`, the first of `n`, under what they are; nothing when there are none.
fn section(what: &'static str, n: usize, items: impl Iterator<Item = Item>) -> Vec<Item> {
    if n == 0 {
        return Vec::new();
    }
    std::iter::once(Item::Heading(what, n)).chain(items.take(MAX_RESULTS)).collect()
}

/// Those of `all` that `score` (given a buffer to use) lets through, best first; all of them,
/// in order, for an empty query.
fn matching<T>(
    all: impl Iterator<Item = T>,
    q: &[char],
    mut score: impl FnMut(&T, &mut Vec<char>) -> Option<(f32, Vec<usize>)>,
) -> Vec<(T, Vec<usize>)> {
    if q.is_empty() {
        return all.map(|t| (t, Vec::new())).collect();
    }
    let mut buf = Vec::new();
    let mut found: Vec<(f32, T, Vec<usize>)> = all
        .filter_map(|t| {
            buf.clear();
            score(&t, &mut buf).map(|(s, hits)| (s, t, hits))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().map(|(_, t, hits)| (t, hits)).collect()
}

/// Whether `text` has the letters of `q` in order: most names don't, and this is cheap.
fn has_letters(text: &str, q: &[char]) -> bool {
    if !text.is_ascii() {
        return true;
    }
    let mut bytes = text.bytes();
    q.iter().all(|&c| bytes.any(|b| b.to_ascii_lowercase() as char == c))
}

/// Text with the chars at `hits` emphasized.
pub(crate) fn highlighted(text: &str, hits: &[usize], fg: Hsla, hit_fg: Hsla, bold: bool) -> StyledText {
    let base = font(ui_font());
    let mut strong = base.clone();
    if bold {
        strong.weight = FontWeight::BOLD;
    }
    let runs = hit_runs(text, hits)
        .into_iter()
        .map(|(len, hit)| TextRun {
            len,
            font: if hit { strong.clone() } else { base.clone() },
            color: if hit { hit_fg } else { fg },
            background_color: None,
            underline: None,
            strikethrough: None,
        })
        .collect();
    StyledText::new(SharedString::from(text.to_owned())).with_runs(runs)
}

/// `text` as runs of hit and other chars: (bytes, hit).
fn hit_runs(text: &str, hits: &[usize]) -> Vec<(usize, bool)> {
    let mut runs: Vec<(usize, bool)> = Vec::new();
    for (ci, ch) in text.chars().enumerate() {
        let hit = hits.contains(&ci);
        match runs.last_mut() {
            Some((len, h)) if *h == hit => *len += ch.len_utf8(),
            _ => runs.push((ch.len_utf8(), hit)),
        }
    }
    runs
}

/// Greedy fuzzy match of lowercase `q` in `s` from `start`; scores consecutive runs and
/// word starts. Returns the score and matched char indices.
pub(crate) fn fuzzy_from(q: &[char], s: &[char], start: usize) -> Option<(f32, Vec<usize>)> {
    let mut idx = Vec::with_capacity(q.len());
    let mut j = 0;
    let mut score = 0.;
    let mut prev: Option<usize> = None;
    for i in start..s.len() {
        if j == q.len() {
            break;
        }
        let ch = s[i];
        if ch.to_lowercase().next() == Some(q[j]) {
            idx.push(i);
            score += 1.;
            if prev.is_some_and(|p| p + 1 == i) {
                score += 3.;
            }
            let word_start = i == start || matches!(s[i - 1], '/' | '.' | '-' | '_' | ' ') || ch.is_uppercase();
            if word_start {
                score += 2.;
            }
            prev = Some(i);
            j += 1;
        }
    }
    (j == q.len()).then_some((score - s.len() as f32 * 0.01, idx))
}

/// Matches in the file name rank above matches spread over the path.
fn fuzzy_path(q: &[char], path: &[char]) -> Option<(f32, Vec<usize>)> {
    let cut = path.iter().rposition(|&c| c == '/').map_or(0, |i| i + 1);
    if let Some((s, idx)) = fuzzy_from(q, path, cut) {
        return Some((s + 10., idx));
    }
    fuzzy_from(q, path, 0)
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        let layout = self.layout();
        let nothing = self.items.is_empty().then(|| self.nothing(&self.input.read(cx).value()));
        let rows = popup::rows("palette-list", (&layout, if self.mode == Mode::Line { ux(popup::ROW_H) } else { HEIGHT }), &self.scroll, |v: &mut Self| Some(&mut v.wheel_input), cx, |ix, cx| self.render_item(ix, cx));
        let keys: &[_] = match self.mode {
            Mode::Commands => &[("↵", "Run")],
            Mode::Line => &[("↵", "Go")],
            Mode::Files => &[("↵", "Open"), ("⌘↵", "New tab"), ("⌥↵", "Editor"), (":", "Line"), (">", "Commands")],
        };
        let panel = glass::popover(popup::frame("palette", popup::WIDTH)
            .mt(px(popup::TOP))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirm, _, cx| this.confirm(How::Here, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirmNewTab, _, cx| this.confirm(How::NewTab, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirmEditor, _, cx| this.confirm(How::Editor, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.dismiss(cx)))
            .child(popup::search(&self.input, false, self.is_loading().then(|| popup::busy("palette-loading", "Loading files…"))))
            .child(rows.when_some(nothing, |d, text| d.child(popup::note(text).when(!text.is_empty(), |d| d.debug_selector(|| "palette-nothing".into())).absolute().top_0().left_0())))
            .child(popup::foot(keys)));
        crate::ui::dialog(crate::ui::backdrop("palette-backdrop", cx.listener(|this, _, _, cx| this.dismiss(cx))), panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_runs_split_on_hits_not_colours() {
        assert_eq!(hit_runs("abcd", &[1, 2]), vec![(1, false), (2, true), (1, false)]);
        assert_eq!(hit_runs("éx", &[0]), vec![(2, true), (1, false)]);
        assert_eq!(hit_runs("", &[]), vec![]);
    }

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn letters_are_looked_for_in_order_whatever_their_case() {
        assert!(has_letters("orderTotal", &chars("otl")));
        assert!(!has_letters("orderTotal", &chars("lt")));
        assert!(has_letters("Größe", &chars("ö")));
    }

    #[test]
    fn the_prefix_picks_the_mode() {
        assert_eq!(Mode::of(">fetch"), (Mode::Commands, "fetch"));
        assert_eq!(Mode::of(" a.ts"), (Mode::Files, "a.ts"));
    }

    #[test]
    fn file_name_matches_rank_first() {
        let q = chars("pay");
        let (in_name, idx) = fuzzy_path(&q, &chars("src/payments/Pay.tsx")).unwrap();
        assert_eq!(idx, vec![13, 14, 15]);
        let (in_dir, _) = fuzzy_path(&q, &chars("src/payments/index.ts")).unwrap();
        assert!(in_name > in_dir);
        assert!(fuzzy_path(&chars("xyz"), &chars("src/a.ts")).is_none());
    }

    #[test]
    fn word_starts_and_runs_score_higher() {
        let q = chars("cf");
        let (a, _) = fuzzy_from(&q, &chars("CheckoutForm"), 0).unwrap();
        let (b, _) = fuzzy_from(&q, &chars("ascfx"), 0).unwrap();
        // Two word starts beat one consecutive pair.
        assert!(a > b);
    }
}

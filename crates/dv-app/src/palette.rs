//! ⌘P: go to a file, the changed ones first. With a `>` prefix (⇧⌘P): run a command.

use crate::actions::*;
use crate::diff_pane::{counts, eid};
use crate::review::{Review, kbd};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::compare::Preset;
use dv_core::doc::fmt_thousands;
use dv_core::model::FileStatus;
use dv_core::{DiffDocument, Repo};
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, EventEmitter, FontWeight, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, StyledText, Styled,
    Subscription, TextRun, Window, div, font, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::collections::HashMap;

const ROW_H: f32 = 30.;
const HEADING_H: f32 = 28.;
/// Results listed of a kind.
const MAX_RESULTS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Files,
    Commands,
}

impl Mode {
    fn prefix(self) -> &'static str {
        match self {
            Mode::Files => "",
            Mode::Commands => ">",
        }
    }

    /// What `text` asks for, and the query in it.
    fn of(text: &str) -> (Mode, &str) {
        match text.strip_prefix(Mode::Commands.prefix()) {
            Some(q) => (Mode::Commands, q.trim()),
            None => (Mode::Files, text.trim()),
        }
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
        Command::Window(WindowCommand::OpenInEditor),
        Command::Window(WindowCommand::Switcher),
        Command::Window(WindowCommand::NewTab),
        Command::Window(WindowCommand::CloseTab),
        Command::Window(WindowCommand::ToggleSidebar),
        Command::Window(WindowCommand::ToggleSidePanel),
        Command::Window(WindowCommand::ShowFiles),
        Command::Window(WindowCommand::ShowCommits),
        Command::Window(WindowCommand::ShowComments),
        Command::Window(WindowCommand::Settings),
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
            Command::CopyPath => "Copy path of current file",
            Command::CopyRelativePath => "Copy relative path of current file",
            Command::Window(w) => match w {
                WindowCommand::Switcher => "Switch branch or worktree",
                WindowCommand::NewTab => "New tab",
                WindowCommand::CloseTab => "Close tab",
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
            CollapseAllFiles | ExpandAllFiles | CollapseAllFolders | ExpandAllFolders | Search | FilterFiles | CompareOptions | Swap | Preset(_)
        ) || matches!(self, Window(W::ToggleSidePanel | W::ShowFiles | W::ShowCommits | W::ShowComments))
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
            Command::CopyPath => "⌥⌘C",
            Command::CopyRelativePath => "⌥⇧⌘C",
            Command::CompareOptions => "⌘L",
            Command::Fetch => "⌥⌘F",
            Command::Preset(p) => crate::compare_bar::preset_key(p),
            Command::Window(WindowCommand::Switcher) => "⌘K",
            Command::Window(WindowCommand::NewTab) => "⌘T",
            Command::Window(WindowCommand::CloseTab) => "⌘W",
            Command::Window(WindowCommand::ToggleSidebar) => "⌘0",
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
            Command::CollapseAllFolders => review.set_all_dirs_collapsed(true, cx),
            Command::ExpandAllFolders => review.set_all_dirs_collapsed(false, cx),
            Command::Search => window.dispatch_action(Box::new(FocusSearch), cx),
            Command::SearchRepository => window.dispatch_action(Box::new(SearchRepository), cx),
            Command::GoToDefinition => window.dispatch_action(Box::new(GoToDefinition), cx),
            Command::FindReferences => window.dispatch_action(Box::new(FindReferences), cx),
            Command::FindInFile => window.dispatch_action(Box::new(FindInFile), cx),
            Command::FilterFiles => review.open_filter(window, cx),
            Command::GoToFile => window.dispatch_action(Box::new(GoToFile), cx),
            Command::CopyPath => review.copy_path(true, cx),
            Command::CopyRelativePath => review.copy_path(false, cx),
            Command::CompareOptions => review.toggle_compare(cx),
            Command::Fetch => review.fetch(cx),
            Command::Swap => review.swap(cx),
            Command::Preset(p) => review.pick_preset(p, cx),
            Command::Window(w) => {
                let action: Box<dyn gpui::Action> = match w {
                    WindowCommand::Switcher => Box::new(OpenSwitcher),
                    WindowCommand::NewTab => Box::new(NewTab),
                    WindowCommand::CloseTab => Box::new(CloseTab),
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
    File(usize),
    /// Another file of the version.
    Other(String),
    /// ⌘↵: open it in the editor.
    OpenInEditor(String),
    Command(Command),
    Dismissed,
}

/// `hits`: char indices of the matched query characters.
enum Item {
    Heading(String),
    File { entry: usize, hits: Vec<usize> },
    Other { path: usize, hits: Vec<usize> },
    Command { cmd: Command, hits: Vec<usize> },
}

pub struct Palette {
    pub input: Entity<InputState>,
    source: Source,
    /// Status of each changed file, by path.
    status: HashMap<String, FileStatus>,
    /// The version's other files, once read; asked for when first needed.
    others: Vec<String>,
    others_asked: bool,
    items: Vec<Item>,
    mode: Mode,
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
                FileEntry { file: f as usize, path: d.path().to_owned(), status: d.status, additions: d.additions, deletions: d.deletions }
            })
            .collect()
    }

    pub fn new(source: Source, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Palette {
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Go to file…");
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
            InputEvent::PressEnter { secondary, .. } => this.confirm(*secondary, cx),
            _ => {}
        });
        let mut p = Palette {
            input,
            status: source.changed.iter().map(|f| (f.path.clone(), f.status)).collect(),
            source,
            others: Vec::new(),
            others_asked: false,
            items: Vec::new(),
            mode,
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
        self.selected = 0;
        self.settle_selection(1);
        self.load(cx);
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
            this.update(cx, |this, cx| {
                this.others = listed.unwrap_or_default().into_iter().filter(|p| !this.status.contains_key(p)).collect();
                this.loaded(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Lists again, with what was read since; the selection stays.
    fn loaded(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        self.fill(&text);
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
        self.settle_selection(1);
        cx.notify();
    }

    fn fill(&mut self, text: &str) {
        let (mode, query) = Mode::of(text);
        let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
        self.mode = mode;
        self.items = match mode {
            Mode::Commands => self.commands(&q),
            Mode::Files => self.files(&q),
        };
    }

    fn commands(&self, q: &[char]) -> Vec<Item> {
        let all = Command::ALL.iter().copied().filter(|c| self.source.comparison || !c.needs_comparison());
        let found = matching(all, q, |cmd, buf| {
            buf.extend(cmd.label().chars());
            fuzzy_from(q, buf, 0)
        });
        section("COMMANDS".into(), found.into_iter().map(|(cmd, hits)| Item::Command { cmd, hits }))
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
        let title = |what: &str, n: usize| heading(what, n, q.is_empty());
        let mut items = section(title("CHANGED FILES", changed.len()), changed.into_iter().map(|(entry, hits)| Item::File { entry, hits }));
        let what = if self.source.comparison { "OTHER FILES" } else { "FILES" };
        items.extend(section(title(what, others.len()), others.into_iter().map(|(path, hits)| Item::Other { path, hits })));
        items
    }

    fn confirm(&mut self, secondary: bool, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        let ev = match self.items.get(self.selected) {
            Some(Item::File { entry, .. }) => match &self.source.changed[*entry] {
                f if secondary => PaletteEvent::OpenInEditor(f.path.clone()),
                f => PaletteEvent::File(f.file),
            },
            Some(Item::Other { path, .. }) if secondary => PaletteEvent::OpenInEditor(self.others[*path].clone()),
            Some(Item::Other { path, .. }) => PaletteEvent::Other(self.others[*path].clone()),
            Some(Item::Command { cmd, .. }) => PaletteEvent::Command(*cmd),
            Some(Item::Heading(_)) | None => return,
        };
        self.done = true;
        cx.emit(ev);
    }

    fn pick(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.confirm(false, cx);
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.done {
            self.done = true;
            cx.emit(PaletteEvent::Dismissed);
        }
    }

    /// Moves the selection on past a heading.
    fn settle_selection(&mut self, delta: isize) {
        let n = self.items.len() as isize;
        while matches!(self.items.get(self.selected), Some(Item::Heading(_))) {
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
        let layout = self.layout();
        // The heading over the first one of its kind comes into view with it.
        let first = self.selected.checked_sub(1).filter(|&i| matches!(self.items[i], Item::Heading(_))).unwrap_or(self.selected);
        let (top, bottom) = (layout.top(first), layout.top(self.selected) + layout.height(self.selected));
        let y = f32::from(-self.scroll.offset().y);
        let h = f32::from(self.scroll.bounds().size.height).max(ux(ROW_H));
        if top < y {
            self.scroll.set_offset(point(px(0.), px(-top)));
        } else if bottom > y + h {
            self.scroll.set_offset(point(px(0.), px(h - bottom)));
        }
        cx.notify();
    }

    fn layout(&self) -> Layout {
        Layout::new(self.items.iter().map(|i| if matches!(i, Item::Heading(_)) { ux(HEADING_H) } else { ux(ROW_H) }))
    }

    /// What the list says when it is empty.
    fn nothing(&self, text: &str) -> &'static str {
        match self.mode {
            Mode::Commands => "No command matches",
            Mode::Files if self.others_asked && self.others.is_empty() && text.is_empty() => "",
            Mode::Files => "No file matches",
        }
    }

    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        if let Item::Heading(text) = &self.items[ix] {
            return div()
                .size_full()
                .px(px(8.))
                .pb(px(5.))
                .flex()
                .items_end()
                .whitespace_nowrap()
                .text_size(tx(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(FG_DIM))
                .child(text.clone())
                .into_any_element();
        }
        let selected = ix == self.selected;
        let row = div()
            .id(eid("palette", ix))
            .size_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .glass_row(selected)
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_pointer()
            .text_size(tx(13.))
            .when(!selected, |d| d.hover(|s| s.bg(ca(HOVER))))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(ix, cx)));
        match &self.items[ix] {
            Item::Heading(_) => row.into_any_element(),
            Item::Command { cmd, hits } => row
                .child(div().flex_1().child(highlighted(cmd.label(), hits, c(FG), c(FUZZY_HIT), false)))
                .when(!cmd.key().is_empty(), |d| d.child(kbd(cmd.key())))
                .into_any_element(),
            Item::File { entry, hits } => {
                let f = &self.source.changed[*entry];
                row.child(file_row(Some(f.status), &f.path, hits)).child(counts(f.additions as u64, f.deletions as u64, 11.)).into_any_element()
            }
            Item::Other { path, hits } => row.child(file_row(None, &self.others[*path], hits)).into_any_element(),
        }
    }
}

/// A file's status when it changed, its name, and the directory it is in.
fn file_row(status: Option<FileStatus>, path: &str, hits: &[usize]) -> impl IntoElement {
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
        .child(div().w(px(12.)).flex_none().when_some(status, |d, s| d.child(crate::file_mark::letter(s))))
        .child(div().flex_none().child(highlighted(&path[cut..], &name_hits, c(FG), c(FUZZY_HIT), true)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_size(tx(11.5))
                .child(highlighted(path[..cut].trim_end_matches('/'), &dir_hits, c(FG_DIM), c(FG), true)),
        )
}

/// "CHANGED FILES · 12", or "· 3 MATCHES".
fn heading(what: &str, n: usize, all: bool) -> String {
    let matches = match n {
        _ if all => "",
        1 => " MATCH",
        _ => " MATCHES",
    };
    format!("{what} · {}{matches}", fmt_thousands(n as u64))
}

/// `items` under a heading; nothing when there are none.
fn section(heading: String, items: impl Iterator<Item = Item>) -> Vec<Item> {
    let mut out = vec![Item::Heading(heading)];
    out.extend(items.take(MAX_RESULTS));
    if out.len() == 1 { Vec::new() } else { out }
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
    let base = font(UI_FONT);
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
        let y = crate::vlist::scroll_top(f32::from(self.scroll.offset().y), layout.total(), f32::from(self.scroll.bounds().size.height));
        let h = f32::from(self.scroll.bounds().size.height).max(400.);
        let rows: Vec<AnyElement> = layout
            .visible(y, h, 4)
            .map(|ix| div().absolute().top(px(layout.top(ix))).left_0().right_0().h(px(layout.height(ix))).child(self.render_item(ix, cx)).into_any_element())
            .collect();
        let nothing = self.items.is_empty().then(|| self.nothing(&self.input.read(cx).value()));
        let hint = |k: &'static str, label: &'static str| div().flex().items_center().gap(px(5.)).child(kbd(k)).child(label);
        let panel = glass::popover(div()
            .id("palette")
            .occlude()
            .mt(px(24.))
            .w(px(640.))
            .h(px(440.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .key_context(PALETTE)
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirm, _, cx| this.confirm(false, cx)))
            .on_action(cx.listener(|this, _: &PaletteConfirmNewTab, _, cx| this.confirm(true, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.dismiss(cx)))
            .child(
                div()
                    .h(px(46.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .border_b_1()
                    .border_color(ca(HAIRLINE))
                    .child(Icon::new(IconName::Search).size(px(16.)).text_color(c(FG_DIM)))
                    .child(div().flex_1().child(Input::new(&self.input).appearance(false).text_size(tx(14.))))
                    .child(kbd("esc")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("palette-list")
                            .flex_1()
                            .min_h_0()
                            .px(px(6.))
                            .pt(px(4.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(crate::smooth::content(div(), cx, |v| Some(&mut v.wheel_input)).relative().w_full().h(px(layout.total())).children(rows))
                            .when_some(nothing, |d, text| {
                                d.child(
                                    div()
                                        .p(px(10.))
                                        .text_size(tx(12.5))
                                        .text_color(c(FG_FAINT))
                                        .child(text),
                                )
                            })
                    )
                    .child(crate::ui::scrollbar("palette-scrollbar", &self.scroll)),
            )
            .child(
                div()
                    .h(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .px(px(14.))
                    .border_t_1()
                    .border_color(ca(HAIRLINE))
                    .text_size(tx(11.5))
                    .text_color(c(FG_DIM))
                    .child(hint("↵", if self.mode == Mode::Commands { "Run" } else { "Open" }))
                    .child(hint("↑↓", "Move"))
                    .when(self.mode != Mode::Commands, |d| d.child(hint(">", "Commands"))),
            ));
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .id("palette-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(ca(SCRIM_SOFT))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.dismiss(cx))),
            )
            .child(panel)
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

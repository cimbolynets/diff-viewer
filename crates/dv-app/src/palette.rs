//! ⌘P: go to a changed file. With a `>` prefix (⇧⌘P): run a command.

use crate::actions::*;
use crate::diff_pane::{counts, eid};
use crate::review::{Review, kbd};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::DiffDocument;
use dv_core::compare::Preset;
use dv_core::model::FileStatus;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, EventEmitter, FontWeight, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, StyledText, Styled,
    Subscription, TextRun, Window, div, font, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement;
use gpui_component::{Icon, IconName};

const ROW_H: f32 = 30.;
const MAX_FILE_RESULTS: usize = 500;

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
    GoToFile,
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
    OpenInEditor,
    LayoutOneFile,
    LayoutScroll,
    ViewUnified,
    ViewSplit,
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
        Command::Window(WindowCommand::AddRepository),
        Command::Search,
        Command::GoToFile,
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
            Command::Search => "Search",
            Command::GoToFile => "Go to file",
            Command::Window(w) => match w {
                WindowCommand::Switcher => "Switch branch or worktree",
                WindowCommand::NewTab => "New tab",
                WindowCommand::CloseTab => "Close tab",
                WindowCommand::ToggleSidebar => "Toggle workspace sidebar",
                WindowCommand::AddRepository => "Add repository…",
                WindowCommand::OpenInEditor => "Open in editor",
                WindowCommand::LayoutOneFile => "Layout: one file at a time",
                WindowCommand::LayoutScroll => "Layout: all files in one scroll",
                WindowCommand::ViewUnified => "Unified view",
                WindowCommand::ViewSplit => "Split view",
            },
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Command::CollapseAllFiles => "⌥⌘[",
            Command::ExpandAllFiles => "⌥⌘]",
            Command::Search => "⇧⌘F",
            Command::GoToFile => "⌘P",
            Command::CompareOptions => "⌘L",
            Command::Fetch => "⌥⌘F",
            Command::Preset(p) => crate::compare_bar::preset_key(p),
            Command::Window(WindowCommand::Switcher) => "⌘K",
            Command::Window(WindowCommand::NewTab) => "⌘T",
            Command::Window(WindowCommand::CloseTab) => "⌘W",
            Command::Window(WindowCommand::ToggleSidebar) => "⌘0",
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
            Command::GoToFile => window.dispatch_action(Box::new(GoToFile), cx),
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
                    WindowCommand::AddRepository => Box::new(AddRepository),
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
    File(usize),
    /// ⌘↵ on a file: open it in the editor.
    OpenInEditor(usize),
    Command(Command),
    Dismissed,
}

enum Item {
    /// `hits`: char indices of the matched query characters in the path.
    File { entry: usize, hits: Vec<usize> },
    Command { cmd: Command, hits: Vec<usize> },
}

pub struct Palette {
    pub input: Entity<InputState>,
    files: Vec<FileEntry>,
    items: Vec<Item>,
    /// Files matched (may exceed the items shown).
    matched: usize,
    commands: bool,
    selected: usize,
    done: bool,
    scroll: ScrollHandle,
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

    pub fn new(files: Vec<FileEntry>, commands: bool, window: &mut Window, cx: &mut Context<Self>) -> Palette {
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Go to changed file…");
            if commands {
                s.set_value(">", window, cx);
            }
            s
        });
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                this.refilter(&q);
                cx.notify();
            }
            InputEvent::PressEnter { secondary, .. } => this.confirm(*secondary, cx),
            _ => {}
        });
        let mut p = Palette {
            input,
            files,
            items: Vec::new(),
            matched: 0,
            commands,
            selected: 0,
            done: false,
            scroll: ScrollHandle::new(),
            _sub: sub,
        };
        p.refilter(if commands { ">" } else { "" });
        p
    }

    pub fn refilter(&mut self, query: &str) {
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
        if let Some(rest) = query.strip_prefix('>') {
            self.commands = true;
            let q: Vec<char> = rest.trim().to_lowercase().chars().collect();
            let mut scored: Vec<(f32, Item)> = Command::ALL
                .iter()
                .filter_map(|&cmd| {
                    let label: Vec<char> = cmd.label().chars().collect();
                    let (score, hits) = if q.is_empty() { (0., Vec::new()) } else { fuzzy_from(&q, &label, 0)? };
                    Some((score, Item::Command { cmd, hits }))
                })
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            self.matched = scored.len();
            self.items = scored.into_iter().map(|(_, i)| i).collect();
            return;
        }
        self.commands = false;
        let q: Vec<char> = query.trim().to_lowercase().chars().collect();
        if q.is_empty() {
            self.matched = self.files.len();
            self.items = (0..self.files.len().min(MAX_FILE_RESULTS)).map(|entry| Item::File { entry, hits: Vec::new() }).collect();
            return;
        }
        let mut scored: Vec<(f32, usize, Vec<usize>)> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let path: Vec<char> = f.path.chars().collect();
                fuzzy_path(&q, &path).map(|(s, hits)| (s, i, hits))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        self.matched = scored.len();
        self.items = scored.into_iter().take(MAX_FILE_RESULTS).map(|(_, entry, hits)| Item::File { entry, hits }).collect();
    }

    fn confirm(&mut self, secondary: bool, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        let ev = match self.items.get(self.selected) {
            Some(Item::File { entry, .. }) if secondary => PaletteEvent::OpenInEditor(self.files[*entry].file),
            Some(Item::File { entry, .. }) => PaletteEvent::File(self.files[*entry].file),
            Some(Item::Command { cmd, .. }) => PaletteEvent::Command(*cmd),
            None => return,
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

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n as isize) as usize;
        let top = self.selected as f32 * ROW_H;
        let y = f32::from(-self.scroll.offset().y);
        let h = f32::from(self.scroll.bounds().size.height).max(ROW_H);
        if top < y {
            self.scroll.set_offset(point(px(0.), px(-top)));
        } else if top + ROW_H > y + h {
            self.scroll.set_offset(point(px(0.), px(-(top + ROW_H - h))));
        }
        cx.notify();
    }

    fn header(&self, query_empty: bool) -> String {
        if self.commands {
            "COMMANDS".into()
        } else if query_empty {
            format!("CHANGED FILES · {}", dv_core::doc::fmt_thousands(self.files.len() as u64))
        } else {
            format!("CHANGED FILES · {} {}", dv_core::doc::fmt_thousands(self.matched as u64), if self.matched == 1 { "MATCH" } else { "MATCHES" })
        }
    }

    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let selected = ix == self.selected;
        let row = div()
            .id(eid("palette", ix))
            .size_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .rounded(px(6.))
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_pointer()
            .when(selected, |d| d.bg(ca(SELECTION)))
            .when(!selected, |d| d.hover(|s| s.bg(ca(0xffffff0f))))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(ix, cx)));
        match &self.items[ix] {
            Item::Command { cmd, hits } => row
                .text_size(px(13.))
                .child(div().flex_1().child(highlighted(cmd.label(), hits, c(FG), c(0xffffff), false)))
                .when(!cmd.key().is_empty(), |d| d.child(kbd(cmd.key())))
                .into_any_element(),
            Item::File { entry, hits } => {
                let f = &self.files[*entry];
                let cut = f.path.rfind('/').map_or(0, |i| i + 1);
                let cut_chars = f.path[..cut].chars().count();
                let name_hits: Vec<usize> = hits.iter().filter(|&&h| h >= cut_chars).map(|h| h - cut_chars).collect();
                let dir_hits: Vec<usize> = hits.iter().copied().filter(|&h| h < cut_chars).collect();
                let dir = f.path[..cut].trim_end_matches('/');
                row.text_size(px(13.))
                    .child(
                        div()
                            .w(px(12.))
                            .flex_none()
                            .font_family(MONO_FONT)
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(status_color(f.status)))
                            .child(f.status.letter().to_string()),
                    )
                    .child(div().flex_none().child(highlighted(&f.path[cut..], &name_hits, c(FG), c(0xffffff), true)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .child(highlighted(dir, &dir_hits, c(FG_DIM), c(FG), true)),
                    )
                    .child(counts(f.additions as u64, f.deletions as u64, 11.))
                    .into_any_element()
            }
        }
    }
}

/// Text with the chars at `hits` emphasized.
pub(crate) fn highlighted(text: &str, hits: &[usize], fg: Hsla, hit_fg: Hsla, bold: bool) -> StyledText {
    let base = font(UI_FONT);
    let mut strong = base.clone();
    if bold {
        strong.weight = FontWeight::BOLD;
    }
    let mut runs: Vec<TextRun> = Vec::new();
    for (ci, ch) in text.chars().enumerate() {
        let hit = hits.contains(&ci);
        let len = ch.len_utf8();
        match runs.last_mut() {
            Some(r) if (r.color == hit_fg) == hit => r.len += len,
            _ => runs.push(TextRun {
                len,
                font: if hit { strong.clone() } else { base.clone() },
                color: if hit { hit_fg } else { fg },
                background_color: None,
                underline: None,
                strikethrough: None,
            }),
        }
    }
    StyledText::new(SharedString::from(text.to_owned())).with_runs(runs)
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = Layout::new(std::iter::repeat_n(ROW_H, self.items.len()));
        let y = f32::from(-self.scroll.offset().y).max(0.);
        let h = f32::from(self.scroll.bounds().size.height).max(400.);
        let rows: Vec<AnyElement> = layout
            .visible(y, h, 4)
            .map(|ix| div().absolute().top(px(layout.top(ix))).left_0().right_0().h(px(ROW_H)).child(self.render_item(ix, cx)).into_any_element())
            .collect();
        let empty = self.items.is_empty();
        let header = self.header(self.input.read(cx).value().trim().is_empty());
        let hint = |k: &'static str, label: &'static str| div().flex().items_center().gap(px(5.)).child(kbd(k)).child(label);
        let panel = div()
            .id("palette")
            .occlude()
            .mt(px(24.))
            .w(px(640.))
            .h(px(440.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(c(CHIP_BORDER))
            .bg(c(TITLE_BG))
            .shadow_lg()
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
                    .border_color(c(BORDER))
                    .child(Icon::new(IconName::Search).size(px(16.)).text_color(c(FG_DIM)))
                    .child(div().flex_1().child(Input::new(&self.input).appearance(false).text_size(px(14.))))
                    .child(kbd("esc")),
            )
            .child(
                div()
                    .px(px(14.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG_DIM))
                    .child(header),
            )
            .child(
                div()
                    .id("palette-list")
                    .flex_1()
                    .min_h_0()
                    .px(px(6.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().relative().w_full().h(px(layout.total())).children(rows))
                    .when(empty, |d| {
                        d.child(
                            div()
                                .p(px(10.))
                                .text_size(px(12.5))
                                .text_color(c(FG_FAINT))
                                .child(if self.commands { "No commands." } else { "No changed file matches." }),
                        )
                    })
                    .vertical_scrollbar(&self.scroll),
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
                    .border_color(c(BORDER))
                    .text_size(px(11.5))
                    .text_color(c(FG_DIM))
                    .child(hint("↵", if self.commands { "Run" } else { "Open" }))
                    .child(hint("↑↓", "Move"))
                    .when(!self.commands, |d| d.child(hint(">", "Commands"))),
            );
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
                    .bg(ca(0x00000033))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.dismiss(cx))),
            )
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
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

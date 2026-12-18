//! Commands and their key bindings.

use gpui::{App, KeyBinding, actions};

actions!(
    dv,
    [
        Quit,
        GoToFile,
        ShowCommands,
        FocusSearch,
        FocusDiff,
        NextHunk,
        PrevHunk,
        NextFile,
        PrevFile,
        NextMatch,
        PrevMatch,
        CollapseAllFiles,
        ExpandAllFiles,
        CollapseAllFolders,
        ExpandAllFolders,
        ScrollDown,
        ScrollUp,
        PageDown,
        PageUp,
        ScrollToTop,
        ScrollToBottom,
        Dismiss,
        PaletteUp,
        PaletteDown,
        PaletteConfirm,
        CompareOptions,
        Fetch,
        SwapSides,
        PresetUncommitted,
        PresetLocalBase,
        PresetRemoteBase,
        PresetUpstream,
        PresetRemotePr,
        PaletteConfirmNewTab,
        NewTab,
        OpenSwitcher,
        CloseTab,
        NextTab,
        PrevTab,
        ToggleSidebar,
        AddRepository,
        OpenInEditor,
        LayoutOneFile,
        LayoutScroll,
        ViewUnified,
        ViewSplit,
        PrevCommit,
        NextCommit,
    ]
);

/// Key context of the window (tabs, sidebar, switcher).
pub const WORKSPACE: &str = "Workspace";

/// Key context of the review window (global shortcuts).
pub const REVIEW: &str = "Review";
/// Key context of the diff pane (single-key navigation).
pub const DIFF: &str = "DiffPane";
/// Key context of the palette.
pub const PALETTE: &str = "Palette";

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-k", OpenSwitcher, Some(WORKSPACE)),
        KeyBinding::new("cmd-w", CloseTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-shift-]", NextTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-shift-[", PrevTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-0", ToggleSidebar, Some(WORKSPACE)),
        KeyBinding::new("cmd-o", AddRepository, Some(WORKSPACE)),
        KeyBinding::new("cmd-enter", PaletteConfirmNewTab, Some(PALETTE)),
        KeyBinding::new("cmd-p", GoToFile, Some(REVIEW)),
        KeyBinding::new("cmd-shift-p", ShowCommands, Some(REVIEW)),
        KeyBinding::new("cmd-shift-f", FocusSearch, Some(REVIEW)),
        KeyBinding::new("cmd-l", CompareOptions, Some(REVIEW)),
        KeyBinding::new("cmd-e", OpenInEditor, Some(REVIEW)),
        KeyBinding::new("alt-up", PrevCommit, Some(REVIEW)),
        KeyBinding::new("alt-down", NextCommit, Some(REVIEW)),
        KeyBinding::new("alt-cmd-f", Fetch, Some(REVIEW)),
        KeyBinding::new("cmd-1", PresetUncommitted, Some(REVIEW)),
        KeyBinding::new("cmd-2", PresetLocalBase, Some(REVIEW)),
        KeyBinding::new("cmd-3", PresetRemoteBase, Some(REVIEW)),
        KeyBinding::new("cmd-4", PresetUpstream, Some(REVIEW)),
        KeyBinding::new("cmd-5", PresetRemotePr, Some(REVIEW)),
        KeyBinding::new("escape", Dismiss, Some(DIFF)),
        KeyBinding::new("alt-cmd-[", CollapseAllFiles, Some(REVIEW)),
        KeyBinding::new("alt-cmd-]", ExpandAllFiles, Some(REVIEW)),
        KeyBinding::new("j", NextHunk, Some(DIFF)),
        KeyBinding::new("k", PrevHunk, Some(DIFF)),
        KeyBinding::new("shift-j", NextFile, Some(DIFF)),
        KeyBinding::new("shift-k", PrevFile, Some(DIFF)),
        KeyBinding::new("n", NextMatch, Some(DIFF)),
        KeyBinding::new("shift-n", PrevMatch, Some(DIFF)),
        KeyBinding::new("down", ScrollDown, Some(DIFF)),
        KeyBinding::new("up", ScrollUp, Some(DIFF)),
        KeyBinding::new("pagedown", PageDown, Some(DIFF)),
        KeyBinding::new("space", PageDown, Some(DIFF)),
        KeyBinding::new("pageup", PageUp, Some(DIFF)),
        KeyBinding::new("shift-space", PageUp, Some(DIFF)),
        KeyBinding::new("home", ScrollToTop, Some(DIFF)),
        KeyBinding::new("cmd-up", ScrollToTop, Some(DIFF)),
        KeyBinding::new("end", ScrollToBottom, Some(DIFF)),
        KeyBinding::new("cmd-down", ScrollToBottom, Some(DIFF)),
        KeyBinding::new("escape", Dismiss, Some(PALETTE)),
        KeyBinding::new("up", PaletteUp, Some(PALETTE)),
        KeyBinding::new("down", PaletteDown, Some(PALETTE)),
        KeyBinding::new("enter", PaletteConfirm, Some(PALETTE)),
    ]);
}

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
        ToggleSidePanel,
        ShowFiles,
        ShowCommits,
        ShowComments,
        FilterFiles,
        OpenSettings,
        FindInFile,
        FindNext,
        FindPrev,
        CopySelection,
        SelectAllInFile,
        CopyPath,
        CopyRelativePath,
        CommentOnLines,
        GoToDefinition,
        FindReferences,
        SearchRepository,
        GoBack,
        GoForward,
    ]
);

/// Key context of the window (tabs, sidebar, switcher).
pub const WORKSPACE: &str = "Workspace";

/// Key context of the review window (global shortcuts).
pub const REVIEW: &str = "Review";
/// Key context of the diff pane (single-key navigation).
pub const DIFF: &str = "DiffPane";
/// Keys that type: the diff pane's, but not while a field in it (the find bar) has focus.
const DIFF_KEYS: &str = "DiffPane && !Input";
/// Key context of the palette.
pub const PALETTE: &str = "Palette";
/// The open settings.
pub const SETTINGS: &str = "Settings";

pub fn bind(cx: &mut App) {
    cx.bind_keys(bindings());
}

fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-k", OpenSwitcher, Some(WORKSPACE)),
        KeyBinding::new("cmd-w", CloseTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-shift-]", NextTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-shift-[", PrevTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-[", GoBack, Some(WORKSPACE)),
        KeyBinding::new("cmd-]", GoForward, Some(WORKSPACE)),
        KeyBinding::new("cmd-0", ToggleSidebar, Some(WORKSPACE)),
        KeyBinding::new("cmd-b", ToggleSidePanel, Some(WORKSPACE)),
        KeyBinding::new("cmd-,", OpenSettings, Some(WORKSPACE)),
        KeyBinding::new("cmd-o", AddRepository, Some(WORKSPACE)),
        KeyBinding::new("cmd-enter", PaletteConfirmNewTab, Some(PALETTE)),
        KeyBinding::new("cmd-p", GoToFile, Some(REVIEW)),
        KeyBinding::new("cmd-shift-p", ShowCommands, Some(REVIEW)),
        KeyBinding::new("cmd-shift-f", FocusSearch, Some(REVIEW)),
        KeyBinding::new("cmd-f", FindInFile, Some(REVIEW)),
        KeyBinding::new("cmd-g", FindNext, Some(REVIEW)),
        KeyBinding::new("cmd-shift-g", FindPrev, Some(REVIEW)),
        KeyBinding::new("cmd-c", CopySelection, Some(REVIEW)),
        KeyBinding::new("cmd-a", SelectAllInFile, Some(DIFF)),
        KeyBinding::new("alt-cmd-c", CopyPath, Some(REVIEW)),
        KeyBinding::new("alt-shift-cmd-c", CopyRelativePath, Some(REVIEW)),
        KeyBinding::new("cmd-l", CompareOptions, Some(REVIEW)),
        KeyBinding::new("cmd-e", OpenInEditor, Some(REVIEW)),
        KeyBinding::new("alt-up", PrevCommit, Some(REVIEW)),
        KeyBinding::new("alt-down", NextCommit, Some(REVIEW)),
        KeyBinding::new("alt-cmd-f", Fetch, Some(REVIEW)),
        KeyBinding::new("ctrl-1", ShowFiles, Some(REVIEW)),
        KeyBinding::new("ctrl-2", ShowCommits, Some(REVIEW)),
        KeyBinding::new("ctrl-3", ShowComments, Some(REVIEW)),
        // The same keys where digits are typed with shift (Slovak).
        KeyBinding::new("ctrl-+", ShowFiles, Some(REVIEW)),
        KeyBinding::new("ctrl-ľ", ShowCommits, Some(REVIEW)),
        KeyBinding::new("ctrl-š", ShowComments, Some(REVIEW)),
        KeyBinding::new("cmd-1", PresetUncommitted, Some(REVIEW)),
        KeyBinding::new("cmd-2", PresetLocalBase, Some(REVIEW)),
        KeyBinding::new("cmd-3", PresetRemoteBase, Some(REVIEW)),
        KeyBinding::new("cmd-4", PresetUpstream, Some(REVIEW)),
        KeyBinding::new("cmd-5", PresetRemotePr, Some(REVIEW)),
        KeyBinding::new("escape", Dismiss, Some(DIFF)),
        KeyBinding::new("alt-cmd-[", CollapseAllFiles, Some(REVIEW)),
        KeyBinding::new("alt-cmd-]", ExpandAllFiles, Some(REVIEW)),
        KeyBinding::new("j", NextHunk, Some(DIFF_KEYS)),
        KeyBinding::new("k", PrevHunk, Some(DIFF_KEYS)),
        KeyBinding::new("shift-j", NextFile, Some(DIFF_KEYS)),
        KeyBinding::new("shift-k", PrevFile, Some(DIFF_KEYS)),
        KeyBinding::new("n", NextMatch, Some(DIFF_KEYS)),
        KeyBinding::new("shift-n", PrevMatch, Some(DIFF_KEYS)),
        KeyBinding::new("down", ScrollDown, Some(DIFF)),
        KeyBinding::new("up", ScrollUp, Some(DIFF)),
        KeyBinding::new("pagedown", PageDown, Some(DIFF)),
        KeyBinding::new("space", PageDown, Some(DIFF_KEYS)),
        KeyBinding::new("c", CommentOnLines, Some(DIFF_KEYS)),
        KeyBinding::new("shift-r", SearchRepository, Some(DIFF_KEYS)),
        KeyBinding::new("f12", GoToDefinition, Some(DIFF)),
        KeyBinding::new("shift-f12", FindReferences, Some(DIFF)),
        // While ⌘ points at a name.
        KeyBinding::new("cmd-r", FindReferences, Some(DIFF)),
        // Menus show the last one.
        KeyBinding::new("d", GoToDefinition, Some(DIFF_KEYS)),
        KeyBinding::new("r", FindReferences, Some(DIFF_KEYS)),
        KeyBinding::new("pageup", PageUp, Some(DIFF)),
        KeyBinding::new("shift-space", PageUp, Some(DIFF_KEYS)),
        KeyBinding::new("home", ScrollToTop, Some(DIFF)),
        KeyBinding::new("cmd-up", ScrollToTop, Some(DIFF)),
        KeyBinding::new("end", ScrollToBottom, Some(DIFF)),
        KeyBinding::new("cmd-down", ScrollToBottom, Some(DIFF)),
        KeyBinding::new("escape", Dismiss, Some(PALETTE)),
        KeyBinding::new("escape", Dismiss, Some(SETTINGS)),
        KeyBinding::new("up", PaletteUp, Some(PALETTE)),
        KeyBinding::new("down", PaletteDown, Some(PALETTE)),
        KeyBinding::new("enter", PaletteConfirm, Some(PALETTE)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::KeyContext;

    #[test]
    fn keys_that_type_still_type_in_a_field_inside_the_diff() {
        let stack = |names: &[&str]| names.iter().map(|n| KeyContext::parse(n).unwrap()).collect::<Vec<_>>();
        let diff = stack(&[WORKSPACE, REVIEW, DIFF]);
        let field = stack(&[WORKSPACE, REVIEW, DIFF, "Input"]);
        let mut typing_keys = 0;
        for b in bindings() {
            let [k] = b.keystrokes() else { continue };
            let m = k.modifiers();
            let types = !(m.platform || m.control || m.alt || m.function) && (k.key().chars().count() == 1 || k.key() == "space");
            let Some(p) = b.predicate().filter(|_| types) else { continue };
            typing_keys += 1;
            assert!(p.depth_of(&diff).is_some(), "{} works in the diff", k.key());
            assert!(p.depth_of(&field).is_none(), "{} types in a field inside the diff", k.key());
        }
        assert_eq!(typing_keys, 12, "c d r; shift-r; j k n space, plain and with shift");
    }
}

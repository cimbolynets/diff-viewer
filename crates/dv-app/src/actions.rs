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
        PaletteConfirmEditor,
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
        ToggleResolved,
        GoToDefinition,
        FindReferences,
        SearchRepository,
        GoBack,
        GoForward,
        ReopenTab,
        TextBigger,
        TextSmaller,
        TextReset,
        GoToLine,
        ToggleWrap,
        ToggleSplit,
        NextComment,
        PrevComment,
        FoldFile,
        FoldAllFiles,
        MarkViewed,
        SinceViewed,
        TogglePreview,
        NextUnviewed,
        NextUnseen,
        PrevUnseen,
        FetchOrReferences,
        ShowKeys,
        BrowseFiles,
    ]
);

/// ⌘1 is the first tab; ⌘9 the last one.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = dv, no_json)]
pub struct GoToTab(pub usize);

/// Key context of the window (tabs, sidebar, switcher).
pub const WORKSPACE: &str = "Workspace";
/// The same, with a keyboard that has the digits under shift.
pub const WORKSPACE_SHIFTED: &str = "Workspace ShiftedDigits";
/// What ⌘ and + is: the key of 1 there, else one of its own.
const PLUS_IS_ONE: &str = "Workspace && ShiftedDigits";
const PLUS_IS_PLUS: &str = "Workspace && !ShiftedDigits";
/// The window and a review in it, with a keyboard that has the digits under shift: there the
/// keys of [ and ] are ú and ä (/ and ( with shift), and [ ] need ⌥.
const SHIFTED: &str = "Workspace && ShiftedDigits";
const SHIFTED_REVIEW: &str = "ShiftedDigits > Review";
/// Keys that type, outside the diff too.
const WORKSPACE_KEYS: &str = "Workspace && !Input";
const REVIEW_KEYS: &str = "Review && !Input";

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

/// The key context of the window for the keyboard layout in use.
pub fn workspace_context(cx: &App) -> &'static str {
    if cx.keyboard_layout().id().contains("Slovak") { WORKSPACE_SHIFTED } else { WORKSPACE }
}

/// As keystrokes arrive: a character typed with shift comes without it (`cmd-}` for ⇧⌘]), but for
/// letters.
fn bindings() -> Vec<KeyBinding> {
    let mut keys = vec![
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-k", OpenSwitcher, Some(WORKSPACE)),
        KeyBinding::new("cmd-w", CloseTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-}", NextTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-{", PrevTab, Some(WORKSPACE)),
        KeyBinding::new("cmd-shift-t", ReopenTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl--", GoBack, Some(WORKSPACE)),
        KeyBinding::new("ctrl-_", GoForward, Some(WORKSPACE)),
        KeyBinding::new("cmd-[", GoBack, Some(WORKSPACE)),
        KeyBinding::new("cmd-]", GoForward, Some(WORKSPACE)),
        KeyBinding::new("alt-cmd-b", ToggleSidebar, Some(WORKSPACE)),
        KeyBinding::new("cmd-=", TextBigger, Some(WORKSPACE)),
        KeyBinding::new("cmd-+", TextBigger, Some(PLUS_IS_PLUS)),
        KeyBinding::new("cmd--", TextSmaller, Some(WORKSPACE)),
        KeyBinding::new("cmd-0", TextReset, Some(WORKSPACE)),
        KeyBinding::new("cmd-é", TextReset, Some(WORKSPACE)),
        KeyBinding::new("alt-z", ToggleWrap, Some(WORKSPACE_KEYS)),
        KeyBinding::new("?", ShowKeys, Some(WORKSPACE_KEYS)),
        KeyBinding::new("cmd-b", ToggleSidePanel, Some(WORKSPACE)),
        KeyBinding::new("cmd-,", OpenSettings, Some(WORKSPACE)),
        KeyBinding::new("cmd-o", AddRepository, Some(WORKSPACE)),
        KeyBinding::new("cmd-enter", PaletteConfirmNewTab, Some(PALETTE)),
        KeyBinding::new("alt-enter", PaletteConfirmEditor, Some(PALETTE)),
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
        KeyBinding::new("cmd-shift-e", BrowseFiles, Some(REVIEW)),
        KeyBinding::new("alt-up", PrevCommit, Some(REVIEW)),
        KeyBinding::new("alt-down", NextCommit, Some(REVIEW)),
        KeyBinding::new("cmd-r", FetchOrReferences, Some(REVIEW)),
        KeyBinding::new("ctrl-g", GoToLine, Some(REVIEW)),
        KeyBinding::new("f7", NextHunk, Some(REVIEW)),
        KeyBinding::new("shift-f7", PrevHunk, Some(REVIEW)),
        KeyBinding::new("ctrl-1", ShowFiles, Some(REVIEW)),
        KeyBinding::new("ctrl-2", ShowCommits, Some(REVIEW)),
        KeyBinding::new("ctrl-3", ShowComments, Some(REVIEW)),
        // The same keys where digits are typed with shift (Slovak).
        KeyBinding::new("ctrl-+", ShowFiles, Some(REVIEW)),
        KeyBinding::new("ctrl-ľ", ShowCommits, Some(REVIEW)),
        KeyBinding::new("ctrl-š", ShowComments, Some(REVIEW)),
        KeyBinding::new("alt-1", PresetUncommitted, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-2", PresetLocalBase, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-3", PresetRemoteBase, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-4", PresetUpstream, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-5", PresetRemotePr, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-+", PresetUncommitted, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-ľ", PresetLocalBase, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-š", PresetRemoteBase, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-č", PresetUpstream, Some(REVIEW_KEYS)),
        KeyBinding::new("alt-ť", PresetRemotePr, Some(REVIEW_KEYS)),
        KeyBinding::new("escape", Dismiss, Some(DIFF)),
        KeyBinding::new("cmd-ú", GoBack, Some(SHIFTED)),
        KeyBinding::new("cmd-ä", GoForward, Some(SHIFTED)),
        KeyBinding::new("cmd-/", PrevTab, Some(SHIFTED)),
        KeyBinding::new("cmd-(", NextTab, Some(SHIFTED)),
        KeyBinding::new("alt-cmd-ú", CollapseAllFiles, Some(SHIFTED_REVIEW)),
        KeyBinding::new("alt-cmd-ä", ExpandAllFiles, Some(SHIFTED_REVIEW)),
        KeyBinding::new("alt-cmd-[", CollapseAllFiles, Some(REVIEW)),
        KeyBinding::new("alt-cmd-]", ExpandAllFiles, Some(REVIEW)),
        KeyBinding::new("j", NextHunk, Some(DIFF_KEYS)),
        KeyBinding::new("k", PrevHunk, Some(DIFF_KEYS)),
        KeyBinding::new("shift-j", NextFile, Some(DIFF_KEYS)),
        KeyBinding::new("shift-k", PrevFile, Some(DIFF_KEYS)),
        KeyBinding::new("n", NextMatch, Some(DIFF_KEYS)),
        KeyBinding::new("shift-n", PrevMatch, Some(DIFF_KEYS)),
        KeyBinding::new("m", NextComment, Some(DIFF_KEYS)),
        KeyBinding::new("shift-m", PrevComment, Some(DIFF_KEYS)),
        KeyBinding::new("f", FoldFile, Some(DIFF_KEYS)),
        KeyBinding::new("v", MarkViewed, Some(DIFF_KEYS)),
        KeyBinding::new("shift-v", NextUnviewed, Some(DIFF_KEYS)),
        KeyBinding::new("alt-v", SinceViewed, Some(DIFF_KEYS)),
        KeyBinding::new("p", TogglePreview, Some(DIFF_KEYS)),
        KeyBinding::new("u", NextUnseen, Some(DIFF_KEYS)),
        KeyBinding::new("shift-u", PrevUnseen, Some(DIFF_KEYS)),
        KeyBinding::new("shift-f", FoldAllFiles, Some(DIFF_KEYS)),
        KeyBinding::new("s", ToggleSplit, Some(DIFF_KEYS)),
        KeyBinding::new("down", ScrollDown, Some(DIFF)),
        KeyBinding::new("up", ScrollUp, Some(DIFF)),
        KeyBinding::new("pagedown", PageDown, Some(DIFF)),
        KeyBinding::new("space", PageDown, Some(DIFF_KEYS)),
        KeyBinding::new("c", CommentOnLines, Some(DIFF_KEYS)),
        KeyBinding::new("shift-c", ToggleResolved, Some(DIFF_KEYS)),
        KeyBinding::new("shift-r", SearchRepository, Some(DIFF_KEYS)),
        KeyBinding::new("f12", GoToDefinition, Some(DIFF)),
        KeyBinding::new("shift-f12", FindReferences, Some(DIFF)),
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
    ];
    let tabs = ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9"];
    let shifted = ["cmd-+", "cmd-ľ", "cmd-š", "cmd-č", "cmd-ť", "cmd-ž", "cmd-ý", "cmd-á", "cmd-í"];
    for (i, (tab, shifted)) in tabs.into_iter().zip(shifted).enumerate() {
        keys.push(KeyBinding::new(tab, GoToTab(i), Some(WORKSPACE)));
        keys.push(KeyBinding::new(shifted, GoToTab(i), Some(PLUS_IS_ONE)));
    }
    keys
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
            // ⌥ types too: ⌥2 is @ on a Slovak keyboard.
            let types = !(m.platform || m.control || m.function) && (k.key().chars().count() == 1 || k.key() == "space");
            let Some(p) = b.predicate().filter(|_| types) else { continue };
            typing_keys += 1;
            assert!(p.depth_of(&diff).is_some(), "{} works in the diff", k.key());
            assert!(p.depth_of(&field).is_none(), "{} types in a field inside the diff", k.key());
        }
        assert_eq!(typing_keys, 36, "c d p r s ?; shift-c shift-r; f j k m n u v space, plain and with shift; alt-z alt-v; presets, twice");
    }

    /// The bindings of `k`, in the diff.
    fn bound(k: &gpui::Keystroke, workspace: &str) -> Vec<&'static str> {
        let stack: Vec<_> = [workspace, REVIEW, DIFF].iter().map(|n| KeyContext::parse(n).unwrap()).collect();
        let fits = |b: &KeyBinding| b.keystrokes().len() == 1 && k.should_match(&b.keystrokes()[0]) && b.predicate().is_none_or(|p| p.depth_of(&stack).is_some());
        bindings().iter().filter(|b| fits(b)).map(|b| b.action().name()).collect()
    }

    #[test]
    fn every_key_shown_is_bound() {
        let commands = crate::palette::Command::ALL.iter().map(|c| c.key()).filter(|k| !k.is_empty());
        for shown in crate::keys::all().chain(commands) {
            for k in crate::keys::keystrokes(shown) {
                assert!(!bound(&k, WORKSPACE).is_empty(), "{shown}: {k:?}");
            }
        }
    }

    #[test]
    fn shift_is_part_of_any_character_but_a_letter() {
        for b in bindings() {
            for k in b.keystrokes() {
                let one = k.key().chars().count() == 1;
                assert!(!(one && k.modifiers().shift) || k.key().chars().all(|c| c.is_ascii_lowercase()), "never arrives: {k:?}");
            }
        }
    }

    /// What ⌘, ⇧⌘ and ⌥⌘ with the keys of [ and ] arrive as (UCKeyTranslate, as GPUI reads it). On
    /// Slovak those keys are ú and ä (/ and ( with shift), and [ ] need ⌥; Ukrainian-PC has the
    /// U.S. ones with ⌘.
    #[test]
    fn bracket_keys_work_on_the_layouts_in_use() {
        let does = |k: &str, workspace: &str| bound(&gpui::Keystroke::parse_with_os(k, gpui::OperatingSystem::Mac).unwrap(), workspace);
        let actions = ["dv::GoBack", "dv::GoForward", "dv::PrevTab", "dv::NextTab", "dv::CollapseAllFiles", "dv::ExpandAllFiles"];
        let layouts = [
            (WORKSPACE, ["cmd-[", "cmd-]", "cmd-{", "cmd-}", "alt-cmd-[", "alt-cmd-]"]),
            (WORKSPACE_SHIFTED, ["cmd-ú", "cmd-ä", "cmd-/", "cmd-(", "alt-cmd-ú", "alt-cmd-ä"]),
        ];
        for (layout, keys) in layouts {
            for (k, action) in keys.iter().zip(actions) {
                assert_eq!(does(k, layout), [action], "{layout}: {k}");
            }
        }
        // ⌘/ is a key of its own where it isn't ⇧⌘ú.
        assert!(does("cmd-/", WORKSPACE).is_empty());
    }

    /// What macOS sends (UCKeyTranslate, as GPUI reads it) for the row of digits, and for + − ?.
    #[test]
    fn digits_and_signs_work_on_the_layouts_in_use() {
        let does = |k: &str, workspace: &str| bound(&gpui::Keystroke::parse_with_os(k, gpui::OperatingSystem::Mac).unwrap(), workspace);
        let digits = [(WORKSPACE, "1234567890"), (WORKSPACE_SHIFTED, "+ľščťžýáíé")];
        for (layout, row) in digits {
            let row: Vec<char> = row.chars().collect();
            for c in &row[..9] {
                assert_eq!(does(&format!("cmd-{c}"), layout), ["dv::GoToTab"], "⌘{c}");
            }
            assert_eq!(does(&format!("cmd-{}", row[9]), layout), ["dv::TextReset"]);
            let presets = ["dv::PresetUncommitted", "dv::PresetLocalBase", "dv::PresetRemoteBase", "dv::PresetUpstream", "dv::PresetRemotePr"];
            for (c, preset) in row.iter().zip(presets) {
                assert_eq!(does(&format!("alt-{c}"), layout), [preset], "⌥{c}");
            }
            for (c, panel) in row.iter().zip(["dv::ShowFiles", "dv::ShowCommits", "dv::ShowComments"]) {
                assert_eq!(does(&format!("ctrl-{c}"), layout), [panel], "⌃{c}");
            }
            for (k, action) in [("cmd-=", "dv::TextBigger"), ("cmd--", "dv::TextSmaller"), ("ctrl--", "dv::GoBack"), ("ctrl-_", "dv::GoForward"), ("?", "dv::ShowKeys")] {
                assert_eq!(does(k, layout), [action], "{k}");
            }
        }
        assert_eq!(does("cmd-+", WORKSPACE), ["dv::TextBigger"]);
    }
}

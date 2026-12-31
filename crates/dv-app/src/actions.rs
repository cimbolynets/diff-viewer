//! Commands and their key bindings.

use crate::system::Keys;
use gpui::{Action, App, KeyBinding, actions};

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
/// The same, with a keyboard that has letters on the keys of [ and ].
const WORKSPACE_LETTERS: &str = "Workspace LetterBrackets";
/// What ⌘ and + is: the key of 1 there, else one of its own.
const PLUS_IS_ONE: &str = "Workspace && ShiftedDigits";
const PLUS_IS_PLUS: &str = "Workspace && !ShiftedDigits";
/// A review in the window, with a keyboard that has the digits under shift.
pub const SHIFTED_REVIEW: &str = "ShiftedDigits > Review";
/// A review in the window, with a keyboard that has letters on the keys of [ and ].
pub const LETTERS_REVIEW: &str = "LetterBrackets > Review";
/// Keys that type, outside the diff too.
const WORKSPACE_KEYS: &str = "Workspace && !Input";
pub const REVIEW_KEYS: &str = "Review && !Input";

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
    cx.bind_keys(bindings(crate::system::keys()));
}

/// The key context of the window for the keyboard layout in use.
pub fn workspace_context(cx: &App) -> &'static str {
    let layout = cx.keyboard_layout();
    layout_context(&[layout.id(), layout.name()])
}

/// By what the layout is called.
fn layout_context(names: &[&str]) -> &'static str {
    let is = |layout| names.iter().any(|name| name.contains(layout));
    if is("Slovak") {
        WORKSPACE_SHIFTED
    } else if ["Ukrainian", "Russian", "Belarusian"].into_iter().any(is) {
        WORKSPACE_LETTERS
    } else {
        WORKSPACE
    }
}

/// Binds keys that are the same on every system, but for the key of commands: `cmd` here.
struct Binder(&'static str);

impl Binder {
    fn bind<A: Action>(&self, keys: &'static str, action: A, context: Option<&str>) -> KeyBinding {
        // As long as the app runs, as the binding.
        let keys = if self.0 == "cmd" { keys } else { keys.replace("cmd", self.0).leak() };
        KeyBinding::new(keys, action, context)
    }
}

/// As keystrokes arrive: a character typed with shift comes without it (`cmd-}` for ⇧⌘]), but for
/// letters.
pub fn bindings(system: &dyn Keys) -> Vec<KeyBinding> {
    let on = Binder(system.command());
    let mut keys = vec![
        on.bind("cmd-q", Quit, None),
        on.bind("cmd-t", NewTab, Some(WORKSPACE)),
        on.bind("cmd-k", OpenSwitcher, Some(WORKSPACE)),
        on.bind("cmd-w", CloseTab, Some(WORKSPACE)),
        on.bind("ctrl-tab", NextTab, Some(WORKSPACE)),
        on.bind("ctrl-shift-tab", PrevTab, Some(WORKSPACE)),
        on.bind("cmd-shift-t", ReopenTab, Some(WORKSPACE)),
        on.bind("cmd-=", TextBigger, Some(WORKSPACE)),
        on.bind("cmd-+", TextBigger, Some(PLUS_IS_PLUS)),
        on.bind("cmd--", TextSmaller, Some(WORKSPACE)),
        on.bind("cmd-0", TextReset, Some(WORKSPACE)),
        on.bind("cmd-é", TextReset, Some(WORKSPACE)),
        on.bind("alt-z", ToggleWrap, Some(WORKSPACE_KEYS)),
        on.bind("?", ShowKeys, Some(WORKSPACE_KEYS)),
        on.bind("cmd-b", ToggleSidePanel, Some(WORKSPACE)),
        on.bind("cmd-,", OpenSettings, Some(WORKSPACE)),
        on.bind("cmd-o", AddRepository, Some(WORKSPACE)),
        on.bind("cmd-enter", PaletteConfirmNewTab, Some(PALETTE)),
        on.bind("alt-enter", PaletteConfirmEditor, Some(PALETTE)),
        on.bind("cmd-p", GoToFile, Some(REVIEW)),
        on.bind("cmd-shift-p", ShowCommands, Some(REVIEW)),
        on.bind("cmd-shift-f", FocusSearch, Some(REVIEW)),
        on.bind("cmd-f", FindInFile, Some(REVIEW)),
        on.bind("cmd-c", CopySelection, Some(REVIEW)),
        on.bind("cmd-a", SelectAllInFile, Some(DIFF)),
        on.bind("cmd-l", CompareOptions, Some(REVIEW)),
        on.bind("cmd-e", OpenInEditor, Some(REVIEW)),
        on.bind("cmd-shift-e", BrowseFiles, Some(REVIEW)),
        on.bind("alt-up", PrevCommit, Some(REVIEW)),
        on.bind("alt-down", NextCommit, Some(REVIEW)),
        on.bind("cmd-r", FetchOrReferences, Some(REVIEW)),
        on.bind("ctrl-g", GoToLine, Some(REVIEW)),
        on.bind("f7", NextHunk, Some(REVIEW)),
        on.bind("shift-f7", PrevHunk, Some(REVIEW)),
        on.bind("alt-1", PresetUncommitted, Some(REVIEW_KEYS)),
        on.bind("alt-2", PresetLocalBase, Some(REVIEW_KEYS)),
        on.bind("alt-3", PresetRemoteBase, Some(REVIEW_KEYS)),
        on.bind("alt-4", PresetUpstream, Some(REVIEW_KEYS)),
        on.bind("alt-5", PresetRemotePr, Some(REVIEW_KEYS)),
        on.bind("alt-+", PresetUncommitted, Some(REVIEW_KEYS)),
        on.bind("alt-ľ", PresetLocalBase, Some(REVIEW_KEYS)),
        on.bind("alt-š", PresetRemoteBase, Some(REVIEW_KEYS)),
        on.bind("alt-č", PresetUpstream, Some(REVIEW_KEYS)),
        on.bind("alt-ť", PresetRemotePr, Some(REVIEW_KEYS)),
        on.bind("escape", Dismiss, Some(DIFF)),
        on.bind("j", NextHunk, Some(DIFF_KEYS)),
        on.bind("k", PrevHunk, Some(DIFF_KEYS)),
        on.bind("shift-j", NextFile, Some(DIFF_KEYS)),
        on.bind("shift-k", PrevFile, Some(DIFF_KEYS)),
        on.bind("n", NextMatch, Some(DIFF_KEYS)),
        on.bind("shift-n", PrevMatch, Some(DIFF_KEYS)),
        on.bind("m", NextComment, Some(DIFF_KEYS)),
        on.bind("shift-m", PrevComment, Some(DIFF_KEYS)),
        on.bind("f", FoldFile, Some(DIFF_KEYS)),
        on.bind("v", MarkViewed, Some(DIFF_KEYS)),
        on.bind("shift-v", NextUnviewed, Some(DIFF_KEYS)),
        on.bind("alt-v", SinceViewed, Some(DIFF_KEYS)),
        on.bind("p", TogglePreview, Some(DIFF_KEYS)),
        on.bind("u", NextUnseen, Some(DIFF_KEYS)),
        on.bind("shift-u", PrevUnseen, Some(DIFF_KEYS)),
        on.bind("shift-f", FoldAllFiles, Some(DIFF_KEYS)),
        on.bind("s", ToggleSplit, Some(DIFF_KEYS)),
        on.bind("down", ScrollDown, Some(DIFF)),
        on.bind("up", ScrollUp, Some(DIFF)),
        on.bind("pagedown", PageDown, Some(DIFF)),
        on.bind("space", PageDown, Some(DIFF_KEYS)),
        on.bind("c", CommentOnLines, Some(DIFF_KEYS)),
        on.bind("shift-c", ToggleResolved, Some(DIFF_KEYS)),
        on.bind("shift-r", SearchRepository, Some(DIFF_KEYS)),
        on.bind("f12", GoToDefinition, Some(DIFF)),
        on.bind("shift-f12", FindReferences, Some(DIFF)),
        // Menus show the last one.
        on.bind("d", GoToDefinition, Some(DIFF_KEYS)),
        on.bind("r", FindReferences, Some(DIFF_KEYS)),
        on.bind("pageup", PageUp, Some(DIFF)),
        on.bind("shift-space", PageUp, Some(DIFF_KEYS)),
        on.bind("home", ScrollToTop, Some(DIFF)),
        on.bind("end", ScrollToBottom, Some(DIFF)),
        on.bind("escape", Dismiss, Some(PALETTE)),
        on.bind("escape", Dismiss, Some(SETTINGS)),
        on.bind("up", PaletteUp, Some(PALETTE)),
        on.bind("down", PaletteDown, Some(PALETTE)),
        on.bind("enter", PaletteConfirm, Some(PALETTE)),
    ];
    let tabs = ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9"];
    let shifted = ["cmd-+", "cmd-ľ", "cmd-š", "cmd-č", "cmd-ť", "cmd-ž", "cmd-ý", "cmd-á", "cmd-í"];
    for (i, (tab, shifted)) in tabs.into_iter().zip(shifted).enumerate() {
        keys.push(on.bind(tab, GoToTab(i), Some(WORKSPACE)));
        keys.push(on.bind(shifted, GoToTab(i), Some(PLUS_IS_ONE)));
    }
    keys.extend(system.own());
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{Mac, Pc};
    use gpui::KeyContext;

    const SYSTEMS: [&dyn Keys; 2] = [&Mac, &Pc];

    #[test]
    fn keys_that_type_still_type_in_a_field_inside_the_diff() {
        let stack = |names: &[&str]| names.iter().map(|n| KeyContext::parse(n).unwrap()).collect::<Vec<_>>();
        let diff = stack(&[WORKSPACE, REVIEW, DIFF]);
        let field = stack(&[WORKSPACE, REVIEW, DIFF, "Input"]);
        let mut typing_keys = 0;
        for b in bindings(&Mac) {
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

    /// The bindings of `k`, in the diff: the ones that count, which are the innermost.
    fn bound(system: &dyn Keys, k: &gpui::Keystroke, workspace: &str) -> Vec<&'static str> {
        let stack: Vec<_> = [workspace, REVIEW, DIFF].iter().map(|n| KeyContext::parse(n).unwrap()).collect();
        let depth = |b: &KeyBinding| (b.keystrokes().len() == 1 && k.should_match(&b.keystrokes()[0])).then(|| b.predicate().map_or(Some(usize::MAX), |p| p.depth_of(&stack)))?;
        let all = bindings(system);
        let innermost = all.iter().filter_map(depth).max();
        let mut names: Vec<_> = all.iter().filter(|b| innermost.is_some() && depth(b) == innermost).map(|b| b.action().name()).collect();
        // A key can be bound by its name and by what it types.
        names.dedup();
        names
    }

    #[test]
    fn every_key_shown_is_bound() {
        let commands = crate::palette::Command::ALL.iter().map(|c| c.key()).filter(|k| !k.is_empty());
        for shown in crate::keys::all().chain(commands) {
            for system in SYSTEMS {
                for k in crate::keys::keystrokes(&system.written(shown)) {
                    assert!(!bound(system, &k, WORKSPACE).is_empty(), "{shown}: {k:?}");
                }
            }
        }
    }

    #[test]
    fn shift_is_part_of_any_character_but_a_letter() {
        for b in SYSTEMS.into_iter().flat_map(bindings) {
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
        let does = |k: &str, workspace: &str| bound(&Mac, &gpui::Keystroke::parse_with_os(k, gpui::OperatingSystem::Mac).unwrap(), workspace);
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
        let does = |k: &str, workspace: &str| bound(&Mac, &gpui::Keystroke::parse_with_os(k, gpui::OperatingSystem::Mac).unwrap(), workspace);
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

    /// A keystroke of a PC as it arrives: `key`, and what it types if that is something else.
    fn arrives(key: &str, types: &str) -> gpui::Keystroke {
        let k = gpui::Keystroke::parse_with_os(key, gpui::OperatingSystem::Linux).unwrap();
        gpui::Keystroke { key_char: (!types.is_empty()).then(|| types.to_owned()), ..k }
    }

    /// What GPUI makes of the row of digits, of [ and ] and of letters, on Linux and on Windows.
    #[test]
    fn a_pcs_keys_work_on_the_layouts_in_use() {
        let does = |key: &str, types: &str, layout: &str| bound(&Pc, &arrives(key, types), layout);
        // Linux names the keys that have letters for digits, and Windows doesn't.
        let slovak = ["+", "ľ", "š", "č", "ť", "ž", "ý", "á", "í"];
        let named = ["+", "lcaron", "scaron", "ccaron", "tcaron", "zcaron", "yacute", "aacute", "iacute"];
        for i in 0..9 {
            let digit = (i + 1).to_string();
            assert_eq!(does(&format!("ctrl-{digit}"), "", WORKSPACE), ["dv::GoToTab"]);
            assert_eq!(does(&format!("ctrl-{}", slovak[i]), "", WORKSPACE_SHIFTED), ["dv::GoToTab"], "{}", slovak[i]);
            assert_eq!(does(&format!("ctrl-{}", named[i]), slovak[i], WORKSPACE_SHIFTED), ["dv::GoToTab"], "{}", named[i]);
        }
        let panels = ["dv::ShowFiles", "dv::ShowCommits", "dv::ShowComments"];
        for (i, panel) in panels.into_iter().enumerate() {
            assert_eq!(does(&format!("ctrl-{}", i + 1), "", WORKSPACE_SHIFTED), [panel], "Slovak has the digits under shift");
            assert_eq!(does(&format!("ctrl-{}", ["!", "@", "#"][i]), "", WORKSPACE), [panel], "U.S.");
            assert_eq!(does(&format!("ctrl-{}", ["!", "\"", "№"][i]), "", WORKSPACE), [panel], "Ukrainian");
        }
        let presets = ["dv::PresetUncommitted", "dv::PresetLocalBase", "dv::PresetRemoteBase", "dv::PresetUpstream", "dv::PresetRemotePr"];
        for (i, preset) in presets.into_iter().enumerate() {
            assert_eq!(does(&format!("alt-{}", i + 1), "", WORKSPACE), [preset]);
            assert_eq!(does(&format!("alt-{}", slovak[i]), "", WORKSPACE_SHIFTED), [preset], "Windows");
            assert_eq!(does(&format!("alt-{}", named[i]), slovak[i], WORKSPACE_SHIFTED), [preset], "Linux");
        }
        for (fold, unfold, layout) in [("ctrl-{", "ctrl-}", WORKSPACE), ("ctrl-Х", "ctrl-Ї", WORKSPACE), ("ctrl-/", "ctrl-(", WORKSPACE_SHIFTED)] {
            assert_eq!((does(fold, "", layout), does(unfold, "", layout)), (vec!["dv::CollapseAllFiles"], vec!["dv::ExpandAllFiles"]), "{fold}");
        }
        for (key, types, action) in [("ctrl-0", "", "dv::TextReset"), ("ctrl-é", "", "dv::TextReset"), ("ctrl-eacute", "é", "dv::TextReset"), ("ctrl--", "", "dv::TextSmaller"), ("j", "о", "dv::NextHunk"), ("ctrl-p", "з", "dv::GoToFile"), ("alt-shift-c", "", "dv::CopyPath"), ("ctrl-shift-c", "", "dv::CopyRelativePath")] {
            assert_eq!(does(key, types, WORKSPACE_SHIFTED), [action], "{key}");
        }
        assert_eq!(does("ctrl-+", "", WORKSPACE), ["dv::TextBigger"]);
    }

    /// GNOME has the U.S. layout beside every other. A key that types no ASCII comes with Ctrl as the
    /// control character of the U.S. one, and without shift.
    #[test]
    fn keys_work_as_gnome_sends_them() {
        // The innermost one counts, and the last of those.
        fn does(key: &str, layout: &'static str) -> Option<Box<dyn Action>> {
            let (k, stack) = (arrives(key, ""), [layout, REVIEW, DIFF].map(|n| KeyContext::parse(n).unwrap()));
            let fits = |b: &KeyBinding| k.should_match(&b.keystrokes()[0]).then(|| b.predicate().and_then(|p| p.depth_of(&stack))).flatten();
            let of = bindings(&Pc).into_iter().filter_map(|b| Some((fits(&b)?, b)));
            of.max_by_key(|(depth, _)| *depth).map(|(_, b)| b.action().boxed_clone())
        }
        let is = |key: &str, layout: &'static str, action: &dyn Action| {
            let found = does(key, layout);
            assert!(found.as_ref().is_some_and(|a| a.partial_eq(action)), "{layout}: {key} is {found:?}");
        };
        let slovak = ["+", "@", "[", "\\", "]", "^", "_", "aacute", "9"];
        for (i, key) in slovak.into_iter().enumerate() {
            is(&format!("ctrl-{key}"), layout_context(&["Slovak"]), &GoToTab(i));
        }
        is("ctrl-2", layout_context(&["Slovak"]), &ShowCommits);
        is("ctrl-[", layout_context(&["Ukrainian"]), &CollapseAllFiles);
        is("ctrl-]", layout_context(&["Ukrainian"]), &ExpandAllFiles);
        is("ctrl-@", layout_context(&["English (US)"]), &ShowCommits);
        // On a Mac these are back and forward: nothing of another kind happens by habit.
        assert!(does("ctrl-[", layout_context(&["English (US)"])).is_none());
    }
}

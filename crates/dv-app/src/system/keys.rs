//! The keys of each system. The app has a name for each of its keys, the one a Mac shows (`⇧⌘F`), and
//! asks here how that is written, and which keystrokes are bound besides those that are the same on
//! every system but for the key of commands. All of it is here on every system, for the tests.

use crate::actions::*;
use gpui::{KeyBinding, SharedString};

pub trait Keys: Sync {
    /// The key that commands are given with, as keystrokes have it.
    fn command(&self) -> &'static str;

    /// `keys` as they are written here: one, or several with spaces between. Empty if there are none.
    fn written(&self, keys: &'static str) -> SharedString;

    /// The bindings that only this system has.
    fn own(&self) -> Vec<KeyBinding>;
}

/// The window, with a keyboard that has the digits under shift.
const SHIFTED: &str = "Workspace && ShiftedDigits";
/// A review in the window, with a keyboard that has letters on the keys of [ and ].
#[cfg_attr(target_os = "macos", allow(dead_code))]
const LETTERS_REVIEW: &str = "LetterBrackets > Review";

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Mac;

impl Keys for Mac {
    fn command(&self) -> &'static str {
        "cmd"
    }

    fn written(&self, keys: &'static str) -> SharedString {
        keys.into()
    }

    fn own(&self) -> Vec<KeyBinding> {
        // Where digits are under shift, the keys of [ and ] are ú and ä (/ and ( with shift), and [ ]
        // need ⌥.
        vec![
            KeyBinding::new("cmd-}", NextTab, Some(WORKSPACE)),
            KeyBinding::new("cmd-{", PrevTab, Some(WORKSPACE)),
            KeyBinding::new("ctrl--", GoBack, Some(WORKSPACE)),
            KeyBinding::new("ctrl-_", GoForward, Some(WORKSPACE)),
            KeyBinding::new("cmd-[", GoBack, Some(WORKSPACE)),
            KeyBinding::new("cmd-]", GoForward, Some(WORKSPACE)),
            KeyBinding::new("alt-cmd-b", ToggleSidebar, Some(WORKSPACE)),
            KeyBinding::new("cmd-g", FindNext, Some(REVIEW)),
            KeyBinding::new("cmd-shift-g", FindPrev, Some(REVIEW)),
            KeyBinding::new("alt-cmd-c", CopyPath, Some(REVIEW)),
            KeyBinding::new("alt-shift-cmd-c", CopyRelativePath, Some(REVIEW)),
            KeyBinding::new("ctrl-1", ShowFiles, Some(REVIEW)),
            KeyBinding::new("ctrl-2", ShowCommits, Some(REVIEW)),
            KeyBinding::new("ctrl-3", ShowComments, Some(REVIEW)),
            // The same keys where digits are typed with shift (Slovak).
            KeyBinding::new("ctrl-+", ShowFiles, Some(REVIEW)),
            KeyBinding::new("ctrl-ľ", ShowCommits, Some(REVIEW)),
            KeyBinding::new("ctrl-š", ShowComments, Some(REVIEW)),
            KeyBinding::new("cmd-ú", GoBack, Some(SHIFTED)),
            KeyBinding::new("cmd-ä", GoForward, Some(SHIFTED)),
            KeyBinding::new("cmd-/", PrevTab, Some(SHIFTED)),
            KeyBinding::new("cmd-(", NextTab, Some(SHIFTED)),
            KeyBinding::new("alt-cmd-ú", CollapseAllFiles, Some(SHIFTED_REVIEW)),
            KeyBinding::new("alt-cmd-ä", ExpandAllFiles, Some(SHIFTED_REVIEW)),
            KeyBinding::new("alt-cmd-[", CollapseAllFiles, Some(REVIEW)),
            KeyBinding::new("alt-cmd-]", ExpandAllFiles, Some(REVIEW)),
            KeyBinding::new("cmd-up", ScrollToTop, Some(DIFF)),
            KeyBinding::new("cmd-down", ScrollToBottom, Some(DIFF)),
        ]
    }
}

/// Linux and Windows. None is with Ctrl and Alt, which together type characters on many keyboards.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub struct Pc;

impl Keys for Pc {
    fn command(&self) -> &'static str {
        "ctrl"
    }

    fn written(&self, keys: &'static str) -> SharedString {
        let keys = keys.replace("⌘ click", "⌘click").replace("-click", "click");
        let written: Vec<String> = keys.split(' ').map(on_pc).filter(|k| !k.is_empty()).collect();
        written.join(" ").into()
    }

    fn own(&self) -> Vec<KeyBinding> {
        let mut keys = vec![
            KeyBinding::new("ctrl-pagedown", NextTab, Some(WORKSPACE)),
            KeyBinding::new("ctrl-pageup", PrevTab, Some(WORKSPACE)),
            KeyBinding::new("alt-left", GoBack, Some(WORKSPACE)),
            KeyBinding::new("alt-right", GoForward, Some(WORKSPACE)),
            KeyBinding::new("ctrl-shift-b", ToggleSidebar, Some(WORKSPACE)),
            KeyBinding::new("f3", FindNext, Some(REVIEW)),
            KeyBinding::new("shift-f3", FindPrev, Some(REVIEW)),
            KeyBinding::new("alt-shift-c", CopyPath, Some(REVIEW)),
            KeyBinding::new("ctrl-shift-c", CopyRelativePath, Some(REVIEW)),
            // Where digits are typed with shift (Slovak), these are what others have as ⇧1 to ⇧3.
            KeyBinding::new("ctrl-1", ShowFiles, Some(SHIFTED_REVIEW)),
            KeyBinding::new("ctrl-2", ShowCommits, Some(SHIFTED_REVIEW)),
            KeyBinding::new("ctrl-3", ShowComments, Some(SHIFTED_REVIEW)),
            // The keys of [ and ] with shift: Slovak, Ukrainian on Windows, and U.S.
            KeyBinding::new("ctrl-/", CollapseAllFiles, Some(SHIFTED_REVIEW)),
            KeyBinding::new("ctrl-(", ExpandAllFiles, Some(SHIFTED_REVIEW)),
            // GNOME has the U.S. layout beside every other: a key that types no ASCII comes with Ctrl as
            // the control character of the U.S. one, and never with shift.
            KeyBinding::new("ctrl-[", CollapseAllFiles, Some(LETTERS_REVIEW)),
            KeyBinding::new("ctrl-]", ExpandAllFiles, Some(LETTERS_REVIEW)),
            KeyBinding::new("ctrl-Х", CollapseAllFiles, Some(REVIEW)),
            KeyBinding::new("ctrl-Ї", ExpandAllFiles, Some(REVIEW)),
            KeyBinding::new("ctrl-{", CollapseAllFiles, Some(REVIEW)),
            KeyBinding::new("ctrl-}", ExpandAllFiles, Some(REVIEW)),
            // How Linux names the keys that have letters for digits (Slovak), with Alt.
            KeyBinding::new("alt-lcaron", PresetLocalBase, Some(REVIEW_KEYS)),
            KeyBinding::new("alt-scaron", PresetRemoteBase, Some(REVIEW_KEYS)),
            KeyBinding::new("alt-ccaron", PresetUpstream, Some(REVIEW_KEYS)),
            KeyBinding::new("alt-tcaron", PresetRemotePr, Some(REVIEW_KEYS)),
            KeyBinding::new("ctrl-home", ScrollToTop, Some(DIFF)),
            KeyBinding::new("ctrl-end", ScrollToBottom, Some(DIFF)),
        ];
        // What ⇧1 to ⇧3 type: U.S., and where others differ (U.K., German, Ukrainian).
        keys.push(KeyBinding::new("ctrl-!", ShowFiles, Some(REVIEW)));
        keys.extend(["ctrl-\"", "ctrl-@"].map(|k| KeyBinding::new(k, ShowCommits, Some(REVIEW))));
        keys.extend(["ctrl-£", "ctrl-§", "ctrl-№", "ctrl-#"].map(|k| KeyBinding::new(k, ShowComments, Some(REVIEW))));
        // The digits 2 to 8 on Slovak, as GNOME sends them (see above); the keys of [ and ] are the same
        // as 3 and 5 then. The first is also ⇧2 elsewhere: of two that fit, the last one counts.
        let digits = ["ctrl-@", "ctrl-[", "ctrl-\\", "ctrl-]", "ctrl-^", "ctrl-_", "ctrl-aacute"];
        keys.extend(digits.into_iter().zip(1..).map(|(k, tab)| KeyBinding::new(k, GoToTab(tab), Some(SHIFTED))));
        keys.push(KeyBinding::new("ctrl-@", GoToTab(1), Some(SHIFTED_REVIEW)));
        keys
    }
}

/// A key's name, as Linux and Windows have it written; nothing if there is none to show.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn on_pc(key: &str) -> String {
    let known = match key {
        "⌘" => "Ctrl",
        "⌃-" | "⌃⇧-" => "",
        // Ctrl+PgUp and Ctrl+PgDn: the list of keys has no room for them beside Ctrl+Tab.
        "⇧⌘[" | "⇧⌘]" => "",
        "⌘[" => "Alt+←",
        "⌘]" => "Alt+→",
        "⌥⌘[" => "Ctrl+Shift+[",
        "⌥⌘]" => "Ctrl+Shift+]",
        "⌥⌘B" => "Ctrl+Shift+B",
        "⌥⌘C" => "Shift+Alt+C",
        "⌥⇧⌘C" => "Ctrl+Shift+C",
        "⌘G" => "F3",
        "⇧⌘G" => "Shift+F3",
        "⌃1" => "Ctrl+Shift+1",
        "⌃2" => "Ctrl+Shift+2",
        "⌃3" => "Ctrl+Shift+3",
        _ => {
            if let Some((from, to)) = key.split_once('–') {
                return format!("{}–{}", on_pc(from), to.trim_start_matches(MODIFIERS));
            }
            let name = key.trim_start_matches(MODIFIERS);
            let held = &key[..key.len() - name.len()];
            let with = [("⌘⌃", "Ctrl+"), ("⇧", "Shift+"), ("⌥", "Alt+")].into_iter().filter(|(signs, _)| held.contains(|c| signs.contains(c)));
            let name = match name {
                "⇥" => "Tab",
                "↵" | "↩" => "Enter",
                "esc" => "Esc",
                name => name,
            };
            return with.map(|(_, name)| name).chain([name]).collect();
        }
    };
    known.to_owned()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
const MODIFIERS: [char; 4] = ['⌘', '⌃', '⇧', '⌥'];

/// The keystroke of `system` that does what `mac` does on a Mac: for tests, which press keys.
#[cfg(all(test, feature = "dev-tools"))]
pub fn pressed(system: &dyn Keys, mac: &str) -> String {
    use gpui::{Keystroke, OperatingSystem::Linux};
    let command = system.command();
    if command == Mac.command() {
        return mac.to_owned();
    }
    let does = |b: &KeyBinding, k: &Keystroke| matches!(b.keystrokes(), [one] if (one.modifiers(), one.key()) == (&k.modifiers, k.key.as_str()));
    let key = Keystroke::parse_with_os(mac, Linux).unwrap();
    let same = |a: &KeyBinding, b: &KeyBinding| a.action().partial_eq(b.action()) && a.predicate() == b.predicate();
    let own = Mac.own().into_iter().find(|b| does(b, &key));
    // The last one is what menus show.
    let here = own.and_then(|mac| system.own().into_iter().rfind(|b| same(b, &mac)));
    here.map_or_else(|| mac.replace(Mac.command(), command), |b| b.keystrokes()[0].unparse(Linux))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_as_a_pc_has_them() {
        for (keys, written) in [
            ("⇧⌘F", "Ctrl+Shift+F"),
            ("⌘,", "Ctrl+,"),
            ("⌥⇧⌘C", "Ctrl+Shift+C"),
            ("⌥Z", "Alt+Z"),
            ("⌃⇥ ⌃⇧⇥", "Ctrl+Tab Ctrl+Shift+Tab"),
            ("⌘[ ⌘]", "Alt+← Alt+→"),
            ("⌃- ⌃⇧-", ""),
            ("⇧⌘] ⇧⌘[", ""),
            ("⌘1–⌘9", "Ctrl+1–9"),
            ("⌃1–⌃3", "Ctrl+Shift+1–3"),
            ("⌘+ ⌘− ⌘0", "Ctrl++ Ctrl+− Ctrl+0"),
            ("⇧J ⇧K", "Shift+J Shift+K"),
            ("⌘↵", "Ctrl+Enter"),
            ("⇧↩", "Shift+Enter"),
            ("esc", "Esc"),
            ("F7 ⇧F7", "F7 Shift+F7"),
            ("⌘ click", "Ctrl+click"),
            ("⌘", "Ctrl"),
            ("⌥-click: all", "Alt+click: all"),
        ] {
            assert_eq!(Pc.written(keys), written, "{keys}");
            assert_eq!(Mac.written(keys), keys);
        }
    }

    #[test]
    fn no_sign_of_a_mac_is_left_on_a_pc() {
        let commands = crate::palette::Command::ALL.iter().map(|c| c.key());
        for keys in crate::keys::all().chain(commands) {
            assert!(!Pc.written(keys).contains(['⌘', '⌃', '⇧', '⌥', '⇥', '↵', '↩']), "{keys}: {}", Pc.written(keys));
        }
    }

    #[test]
    fn a_pc_has_none_with_ctrl_and_alt() {
        for b in bindings(&Pc) {
            assert!(b.keystrokes().iter().all(|k| !(k.modifiers().control && k.modifiers().alt) && !k.modifiers().platform), "{:?}", b.keystrokes());
        }
    }

    #[cfg(feature = "dev-tools")]
    #[test]
    fn tests_press_what_does_the_same_here() {
        let keys = [("cmd-shift-f", "ctrl-shift-f"), ("cmd-[", "alt-left"), ("ctrl-3", "ctrl-#"), ("cmd-g", "f3"), ("alt-cmd-b", "ctrl-shift-b"), ("cmd-}", "ctrl-pagedown"), ("cmd--", "ctrl--"), ("ctrl-tab", "ctrl-tab"), ("j", "j")];
        for (mac, pc) in keys {
            assert_eq!(pressed(&Pc, mac), pc);
            assert_eq!(pressed(&Mac, mac), mac);
        }
    }
}

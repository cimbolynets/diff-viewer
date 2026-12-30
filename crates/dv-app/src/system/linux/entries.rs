//! The entries that Linux desktops have for their apps (`.desktop` files, by the Desktop Entry
//! Specification): which of the apps edit code, and how each is told which line of a file to show.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// An app, as its entry has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Entry {
    /// The name of its file, without `.desktop`; its path if it isn't where the desktop has its entries,
    /// or is a program without one.
    pub(super) id: String,
    pub(super) name: String,
    pub(super) path: PathBuf,
    icon: Option<String>,
    exec: Vec<String>,
    /// It is in the menus, in a window of its own.
    shown: bool,
    /// By what it says of itself.
    edits_text: bool,
}

/// How an app is told which line to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    /// `--goto file:line`: VS Code and what is built on it.
    Goto,
    /// `file:line`
    Colon,
    /// `--line line file`
    Option,
    /// `+line file`
    Plus,
}

impl Line {
    /// By the name of the app's program.
    fn known(program: &str) -> Option<Line> {
        let name = program.strip_suffix(".sh").unwrap_or(program);
        Some(match name {
            "code" | "code-insiders" | "code-oss" | "codium" | "codium-insiders" | "vscodium" | "cursor" | "windsurf" | "positron" => Line::Goto,
            "zed" | "zeditor" | "zed-editor" | "subl" | "sublime_text" => Line::Colon,
            "idea" | "webstorm" | "pycharm" | "goland" | "rubymine" | "clion" | "rustrover" | "phpstorm" | "rider" | "studio" => Line::Option,
            "kate" | "kwrite" | "geany" | "mousepad" => Line::Option,
            "gedit" | "xed" | "pluma" | "gvim" | "emacs" | "emacsclient" => Line::Plus,
            _ => return None,
        })
    }

    /// By that, or by what is installed with the program.
    fn of(program: &Path) -> Option<Line> {
        let known = program.file_name().and_then(|name| Line::known(name.to_str()?));
        known.or_else(|| {
            let folder = program.canonicalize().ok()?.parent()?.to_owned();
            if folder.join("resources/app/product.json").exists() {
                return Some(Line::Goto);
            }
            folder.parent()?.join("product-info.json").exists().then_some(Line::Option)
        })
    }
}

impl Entry {
    /// The entry in the file at `path`, or one for the program there.
    pub(super) fn at(path: &Path) -> Option<Entry> {
        let name = path.file_name()?.to_string_lossy();
        match name.strip_suffix(".desktop") {
            Some(id) => Entry::parse(id, path, &std::fs::read_to_string(path).ok()?),
            None => {
                let program = dv_platform::files().program(path.parent()?, &name)?.to_str()?.to_owned();
                Some(Entry { id: program.clone(), name: name.into_owned(), path: path.to_owned(), exec: vec![program], ..Entry::default() })
            }
        }
    }

    fn parse(id: &str, path: &Path, text: &str) -> Option<Entry> {
        let group = text.lines().map(str::trim).skip_while(|l| *l != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
        let keys: BTreeMap<&str, &str> = group.filter_map(|l| l.split_once('=')).map(|(key, value)| (key.trim_end(), value.trim_start())).collect();
        let is = |key: &str| keys.get(key) == Some(&"true");
        let has = |key: &str, any: &[&str]| keys.get(key).is_some_and(|list| list.split(';').any(|item| any.contains(&item)));
        if keys.get("Type") != Some(&"Application") {
            return None;
        }
        let entry = Entry {
            id: id.to_owned(),
            name: unescape(keys.get("Name")?),
            path: path.to_owned(),
            icon: keys.get("Icon").map(|icon| unescape(icon)).filter(|icon| !icon.is_empty()),
            exec: words(&unescape(keys.get("Exec")?)),
            shown: !is("NoDisplay") && !is("Hidden") && !is("Terminal"),
            edits_text: has("MimeType", &["text/plain"]) && has("Categories", &["TextEditor", "IDE"]),
        };
        // Without a program, the file it is given would be the one to run.
        let mut words = entry.exec.iter().map(String::as_str);
        let first = words.next().filter(|first| !Path::new(first).ends_with("env")).or_else(|| words.find(|word| !word.contains('=')))?;
        (!first.is_empty() && !first.starts_with('%') && !first.starts_with("@@")).then_some(entry)
    }

    /// The app's program, whatever starts it.
    fn program(&self) -> Option<&Path> {
        let mut words = self.exec.iter().map(String::as_str);
        let mut first = words.next()?;
        if Path::new(first).ends_with("env") {
            first = words.find(|word| !word.contains('='))?;
        }
        if Path::new(first).ends_with("flatpak") {
            first = words.find_map(|word| word.strip_prefix("--command="))?;
        }
        Some(Path::new(first))
    }

    /// The command that shows `file` at `line`.
    pub(super) fn command(&self, file: &Path, line: u32) -> Vec<String> {
        let way = self.program().and_then(Line::of);
        let address = address(file);
        let (file, line) = (file.to_string_lossy().into_owned(), line.max(1));
        let mut file = Some(match way {
            Some(Line::Goto) => vec!["--goto".into(), format!("{file}:{line}")],
            Some(Line::Colon) => vec![format!("{file}:{line}")],
            Some(Line::Option) => vec!["--line".into(), line.to_string(), file],
            Some(Line::Plus) => vec![format!("+{line}"), file],
            None => vec![file],
        });
        let mut command = Vec::new();
        for word in &self.exec {
            match word.as_str() {
                // Flatpak lets the app at the files that are between these, which it may not read itself. They
                // are files alone: those that are told a line are apps that may read all.
                "@@" | "@@u" | "--file-forwarding" if way.is_some() => {}
                "%f" | "%F" | "%u" | "%U" if command.last().is_some_and(|last| last == "@@u") => {
                    file = None;
                    command.push(address.clone());
                }
                "%f" | "%F" | "%u" | "%U" => command.extend(file.take().into_iter().flatten()),
                // An icon, a name, and names from before the specification.
                "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
                word => command.push(word.replace("%%", "%")),
            }
        }
        command.extend(file.into_iter().flatten());
        command
    }
}

/// The address of the file at `path`: `file:///a%20b`.
fn address(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b.into());
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A value's escapes, as every value of an entry can have them.
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => out.extend(['\\', other]),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

/// The words of a command: those in double quotes can have spaces, and escapes of their own.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(chars.next()),
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The folders that apps leave their entries and icons in, those of the user first.
pub(super) struct Folders(pub(super) Vec<PathBuf>);

impl Folders {
    pub(super) fn of_the_desktop() -> Folders {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let own = var("XDG_DATA_HOME").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".local/share")));
        let shared = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        // Those of Flatpak and Snap are in the variable where a session was started since they were
        // installed.
        let packaged = own.iter().map(|own| own.join("flatpak/exports/share")).chain(["/var/lib/flatpak/exports/share".into(), "/var/lib/snapd/desktop".into()]).collect::<Vec<_>>();
        let mut all: Vec<PathBuf> = Vec::new();
        for folder in own.into_iter().chain(std::env::split_paths(&shared)).chain(packaged) {
            if folder.is_absolute() && !all.contains(&folder) {
                all.push(folder);
            }
        }
        Folders(all)
    }

    /// The entry in the file at `path`, or one for the program there, by a name that finds it again.
    pub(super) fn at(&self, path: &Path) -> Option<Entry> {
        let entry = Entry::at(path)?;
        let found = self.entry(&entry.id).is_some_and(|found| found.path == path);
        Some(if found { entry } else { Entry { id: path.to_str()?.to_owned(), ..entry } })
    }

    /// The first there is of the app `id`: it stands for those in later folders.
    pub(super) fn entry(&self, id: &str) -> Option<Entry> {
        // In a folder of its own, that is part of the name.
        let places = |folder: &PathBuf| {
            let whole = folder.join("applications");
            let nested = id.split_once('-').map(|(sub, name)| whole.join(sub).join(format!("{name}.desktop")));
            [Some(whole.join(format!("{id}.desktop"))), nested].into_iter().flatten().find(|path| path.is_file())
        };
        let path = self.0.iter().find_map(places)?;
        Entry::parse(id, &path, &std::fs::read_to_string(&path).ok()?)
    }

    /// The apps that edit code, by name.
    pub(super) fn editors(&self) -> Vec<Entry> {
        let mut ids: Vec<String> = Vec::new();
        let names = |folder: &Path| -> Vec<(PathBuf, String)> {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            entries.filter_map(|e| Some((e.path(), e.file_name().into_string().ok()?))).collect()
        };
        for folder in &self.0 {
            for (path, name) in names(&folder.join("applications")) {
                match name.strip_suffix(".desktop") {
                    Some(id) => ids.push(id.to_owned()),
                    None if path.is_dir() => ids.extend(names(&path).iter().filter_map(|(_, nested)| Some(format!("{name}-{}", nested.strip_suffix(".desktop")?)))),
                    None => {}
                }
            }
        }
        ids.sort();
        ids.dedup();
        let edits = |e: &Entry| e.shown && (e.edits_text || e.program().is_some_and(|program| Line::of(program).is_some()));
        let mut found: Vec<Entry> = ids.iter().filter_map(|id| self.entry(id)).filter(edits).collect();
        found.sort_by_key(|e| e.name.to_lowercase());
        found
    }

    /// The app's icon, a PNG or an SVG: the largest up to what the settings show it at.
    pub(super) fn icon(&self, entry: &Entry) -> Option<PathBuf> {
        let name = entry.icon.as_deref()?;
        let usable = |path: &Path| path.is_file() && path.extension().is_some_and(|e| e == "png" || e == "svg");
        if Path::new(name).is_absolute() {
            return Some(PathBuf::from(name)).filter(|path| usable(path));
        }
        const IN: [&str; 8] = ["128x128", "256x256", "scalable", "512x512", "96x96", "64x64", "48x48", "32x32"];
        let places = IN.iter().map(|size| format!("icons/hicolor/{size}/apps")).chain(["pixmaps".into()]);
        let places: Vec<String> = places.collect();
        places.iter().flat_map(|place| self.0.iter().map(move |folder| folder.join(place))).flat_map(|folder| ["png", "svg"].map(|kind| folder.join(format!("{name}.{kind}")))).find(|path| usable(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "[Desktop Entry]\nName=Visual Studio Code\nName[sk]=Iné\nComment=Code Editing.\nExec=/usr/share/code/code %F\nIcon=vscode\nType=Application\n\
        Categories=TextEditor;Development;IDE;\nMimeType=application/x-code-workspace;\nActions=new-empty-window;\n\n[Desktop Action new-empty-window]\nName=New Empty Window\nExec=/usr/share/code/code --new-window %F\n";

    fn entry(exec: &str) -> Entry {
        Entry::parse("a", Path::new("/a.desktop"), &format!("[Desktop Entry]\nType=Application\nName=A\nExec={exec}\n")).unwrap()
    }

    fn command(exec: &str) -> String {
        entry(exec).command(Path::new("/a b/c.ts"), 12).join("|")
    }

    #[test]
    fn an_entry_is_read_without_what_belongs_to_its_actions() {
        let code = Entry::parse("code", Path::new("/code.desktop"), CODE).unwrap();
        assert_eq!((code.id.as_str(), code.name.as_str(), code.icon.as_deref()), ("code", "Visual Studio Code", Some("vscode")));
        assert_eq!(code.command(Path::new("/a b/c.ts"), 12).join("|"), "/usr/share/code/code|--goto|/a b/c.ts:12");
        assert!(code.shown);
        assert_eq!(Entry::parse("a", Path::new("/a"), "[Desktop Entry]\nType=Link\nName=A\nExec=a\n"), None);
        assert_eq!(Entry::parse("a", Path::new("/a"), "Type=Application\nName=A\nExec=a\n"), None);
        // A file of the repository's must never be the program.
        for exec in ["", "%F", "\"\" %F", "env", "env A=b %F", "@@ %f @@"] {
            assert_eq!(Entry::parse("a", Path::new("/a"), &format!("[Desktop Entry]\nType=Application\nName=A\nExec={exec}\n")), None, "{exec}");
        }
    }

    #[test]
    fn each_kind_of_editor_is_told_the_line_its_own_way() {
        assert_eq!(command("env BAMF_DESKTOP_FILE_HINT=/x.desktop /snap/bin/code --force-user-env %F"), "env|BAMF_DESKTOP_FILE_HINT=/x.desktop|/snap/bin/code|--force-user-env|--goto|/a b/c.ts:12");
        assert_eq!(
            command("/usr/bin/flatpak run --branch=stable --command=codium --file-forwarding com.vscodium.codium @@ %F @@"),
            "/usr/bin/flatpak|run|--branch=stable|--command=codium|com.vscodium.codium|--goto|/a b/c.ts:12"
        );
        // One that may not read all files, whose line can't be told.
        assert_eq!(
            command("/usr/bin/flatpak run --command=gnome-text-editor --file-forwarding org.gnome.TextEditor @@u %U @@"),
            "/usr/bin/flatpak|run|--command=gnome-text-editor|--file-forwarding|org.gnome.TextEditor|@@u|file:///a%20b/c.ts|@@"
        );
        assert_eq!(command("flatpak run --file-forwarding org.x.Editor @@ %f @@"), "flatpak|run|--file-forwarding|org.x.Editor|@@|/a b/c.ts|@@");
        assert_eq!(command("zeditor %U"), "zeditor|/a b/c.ts:12");
        assert_eq!(command(r#""/opt/Web Storm/bin/webstorm.sh" %f"#), "/opt/Web Storm/bin/webstorm.sh|--line|12|/a b/c.ts");
        assert_eq!(command("kate -b %U"), "kate|-b|--line|12|/a b/c.ts");
        assert_eq!(command("gedit %U"), "gedit|+12|/a b/c.ts");
        // One not known, which takes no file by what it says, and has a sign that stands for another.
        assert_eq!(command("other --at=50%% -i %i"), "other|--at=50%|-i|/a b/c.ts");
        assert_eq!(entry("zed %U").command(Path::new("/a"), 0), ["zed", "/a:1"]);
    }

    #[test]
    fn quotes_and_escapes_are_as_the_specification_has_them() {
        assert_eq!(entry(r#"a "b c" "" "d\\"e\\\\" f\sg"#).exec, ["a", "b c", "", r#"d"e\"#, "f", "g"]);
    }

    #[test]
    fn what_is_built_on_a_known_editor_is_told_by_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = |path: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        let (fork, ide, other) = (file("fork/fork"), file("ide/bin/ide"), file("other/bin/other"));
        file("fork/resources/app/product.json");
        file("ide/product-info.json");
        assert_eq!((Line::of(&fork), Line::of(&ide), Line::of(&other)), (Some(Line::Goto), Some(Line::Option), None));
    }

    #[test]
    fn the_apps_that_edit_code_are_found_with_their_icons() {
        let dir = tempfile::tempdir().unwrap();
        let put = |path: &str, text: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let app = |name: &str, more: &str| format!("[Desktop Entry]\nType=Application\nName={name}\n{more}\n");
        let text = "MimeType=text/x-c;text/plain;\nCategories=GNOME;TextEditor;";
        put("own/applications/code.desktop", CODE);
        put("shared/applications/code.desktop", &app("Hidden behind the user's", "Exec=code"));
        put("shared/applications/code-url-handler.desktop", &app("Code", "Exec=code --open-url %U\nNoDisplay=true"));
        put("shared/applications/org.gnome.TextEditor.desktop", &app("Text Editor", &format!("Exec=gnome-text-editor %U\nIcon=/none.png\n{text}")));
        put("shared/applications/vim.desktop", &app("Vim", &format!("Exec=vim %F\nTerminal=true\n{text}")));
        put("shared/applications/writer.desktop", &app("Writer", "Exec=writer %U\nMimeType=text/plain;\nCategories=Office;"));
        put("shared/applications/kde/kate.desktop", &app("Kate", "Exec=kate %U\nIcon=kate"));
        put("shared/applications/notes.txt", "");
        put("shared/icons/hicolor/48x48/apps/vscode.png", "");
        put("shared/icons/hicolor/256x256/apps/vscode.png", "");
        put("shared/icons/hicolor/scalable/apps/kate.svg", "");
        let folders = Folders(vec![dir.path().join("own"), dir.path().join("shared"), dir.path().join("none")]);
        let found = folders.editors();
        let names: Vec<_> = found.iter().map(|e| (e.id.as_str(), e.name.as_str())).collect();
        assert_eq!(names, [("kde-kate", "Kate"), ("org.gnome.TextEditor", "Text Editor"), ("code", "Visual Studio Code")]);
        for e in &found {
            assert_eq!(folders.entry(&e.id).as_ref(), Some(e));
        }
        // One picked by hand is found again too, also where another has its name.
        put("mine/code.desktop", &app("Mine", "Exec=mine %F"));
        for (path, id) in [("mine/code.desktop", None), ("shared/applications/code.desktop", None), ("own/applications/code.desktop", Some("code"))] {
            let path = dir.path().join(path);
            assert_eq!(folders.at(&path).unwrap().id, id.map_or(path.to_str().unwrap(), |id| id));
        }
        let icons: Vec<_> = found.iter().map(|e| folders.icon(e).map(|p| p.strip_prefix(dir.path()).unwrap().to_str().unwrap().to_owned())).collect();
        assert_eq!(icons, [Some("shared/icons/hicolor/scalable/apps/kate.svg".into()), None, Some("shared/icons/hicolor/256x256/apps/vscode.png".into())]);
    }

    #[test]
    fn a_program_without_an_entry_can_be_picked() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("mine");
        std::fs::write(&program, "").unwrap();
        assert_eq!(Entry::at(&program), None);
        dv_platform::files().make_runnable(&program).unwrap();
        let mine = Entry::at(&program).unwrap();
        assert_eq!((mine.name.as_str(), Path::new(&mine.id)), ("mine", program.as_path()));
        assert_eq!(mine.command(Path::new("/f"), 3), [mine.id.as_str(), "/f"]);
    }
}

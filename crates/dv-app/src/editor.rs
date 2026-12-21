//! Opening a file in the user's editor: an app picked in the settings, else the `editor`
//! setting, a command with `{file}` and `{line}` placeholders (e.g. `zed {file}:{line}`);
//! without either, macOS `open` picks the default app.

use crate::persist::Settings;
use gpui::{Image, ImageFormat};
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSBundle, NSDictionary, NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

pub const DEFAULT: &str = "open {file}";

/// An installed app that edits code.
#[derive(Clone, Debug, PartialEq)]
pub struct Editor {
    /// Bundle identifier.
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

/// Editors looked for by name: those that don't tell the system they open text files, and
/// those that can't be told from other apps by what is in them.
const KNOWN: &[&str] = &[
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.WebStorm",
    "com.jetbrains.pycharm",
    "com.jetbrains.pycharm.ce",
    "com.jetbrains.goland",
    "com.jetbrains.rubymine",
    "com.jetbrains.CLion",
    "com.jetbrains.rustrover",
    "com.jetbrains.PhpStorm",
    "com.jetbrains.rider",
    "com.google.android.studio",
    "com.sublimetext.4",
    "com.sublimetext.3",
    "com.panic.Nova",
    "com.barebones.bbedit",
    "com.macromates.TextMate",
    "com.coteditor.CotEditor",
    "org.vim.MacVim",
    "org.gnu.Emacs",
    "com.apple.TextEdit",
];

/// How an app is told which line to show, by what is in its bundle.
enum Launcher {
    /// VS Code and what is built on it: its executable run as Node, with its CLI script. (Its
    /// shell script does the same, but a fork's may do more: Cursor's installs its agent.)
    VsCode { exe: PathBuf, cli: PathBuf },
    /// A command that takes `file:line`.
    FileLine(PathBuf),
    Xcode(PathBuf),
    JetBrains,
}

impl Launcher {
    fn of(app: &Path) -> Option<Launcher> {
        let at = |p: &str| Some(app.join("Contents").join(p)).filter(|p| p.exists());
        if let (Some(cli), Some(_)) = (at("Resources/app/out/cli.js"), at("Resources/app/product.json")) {
            let exe = bundle(app)?.executablePath()?.to_string();
            return Some(Launcher::VsCode { exe: exe.into(), cli });
        }
        if let (Some(cli), Some(_)) = (at("MacOS/cli"), at("MacOS/zed")) {
            return Some(Launcher::FileLine(cli));
        }
        if let Some(subl) = at("SharedSupport/bin/subl") {
            return Some(Launcher::FileLine(subl));
        }
        if let Some(xed) = at("Developer/usr/bin/xed") {
            return Some(Launcher::Xcode(xed));
        }
        at("Resources/product-info.json").map(|_| Launcher::JetBrains)
    }
}

fn bundle(app: &Path) -> Option<objc2::rc::Retained<NSBundle>> {
    NSBundle::bundleWithPath(&NSString::from_str(app.to_str()?))
}

impl Editor {
    /// The app at `path`, whatever it is.
    pub fn at(path: PathBuf) -> Option<Editor> {
        let id = bundle(&path)?.bundleIdentifier()?.to_string();
        let name = path.file_stem()?.to_string_lossy().into_owned();
        Some(Editor { id, name, path })
    }

    /// The installed app with bundle identifier `id`.
    pub fn find(id: &str) -> Option<Editor> {
        let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
        Editor::at(file_path(&url)?)
    }

    /// The editors installed here, by name: known ones, and any built on VS Code.
    pub fn installed() -> Vec<Editor> {
        let openers = UTType::typeWithIdentifier(&NSString::from_str("public.plain-text"))
            .map(|t| NSWorkspace::sharedWorkspace().URLsForApplicationsToOpenContentType(&t).to_vec())
            .unwrap_or_default();
        let openers = openers.iter().filter_map(|u| file_path(u)).filter(|p| Launcher::of(p).is_some()).filter_map(Editor::at);
        // The system names one copy of an app for an identifier: that one is opened.
        let mut ids: Vec<String> = openers.map(|e| e.id).chain(KNOWN.iter().map(|&id| id.to_owned())).collect();
        ids.sort();
        ids.dedup();
        let mut found: Vec<Editor> = ids.iter().filter_map(|id| Editor::find(id)).collect();
        found.sort_by_key(|e| e.name.to_lowercase());
        found.dedup_by(|a, b| a.path == b.path);
        found
    }

    /// The app's icon.
    pub fn icon(&self) -> Option<Arc<Image>> {
        /// In points; twice as many pixels.
        const SIZE: f64 = 64.;
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(self.path.to_str()?));
        let mut rect = NSRect::new(NSPoint::ZERO, NSSize::new(SIZE, SIZE));
        // SAFETY: `rect` outlives the call, and no hints are passed.
        let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        // SAFETY: an empty dictionary holds no property of a wrong type.
        let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
    }

    /// The command that opens `file` at `line` in the app; at its start if the app has no
    /// known way to be told the line.
    fn command(&self, file: &Path, line: u32) -> Vec<String> {
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let (app, file, line) = (text(&self.path), text(file), line.max(1).to_string());
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect();
        match Launcher::of(&self.path) {
            Some(Launcher::VsCode { exe, cli }) => {
                args(&["/usr/bin/env", "ELECTRON_RUN_AS_NODE=1", &text(&exe), &text(&cli), "--goto", &format!("{file}:{line}")])
            }
            Some(Launcher::FileLine(cli)) => args(&[&text(&cli), &format!("{file}:{line}")]),
            Some(Launcher::Xcode(xed)) => args(&[&text(&xed), "--line", &line, &file]),
            // A second instance hands the file to the one that is running.
            Some(Launcher::JetBrains) => args(&["/usr/bin/open", "-na", &app, "--args", "--line", &line, &file]),
            None => args(&["/usr/bin/open", "-a", &app, &file]),
        }
    }
}

fn file_path(url: &NSURL) -> Option<PathBuf> {
    Some(PathBuf::from(url.path()?.to_string()))
}

/// The command's arguments with placeholders filled in. Each word is one argument, so a
/// path with spaces stays whole.
pub fn args(template: &str, file: &Path, line: u32) -> Vec<String> {
    let file = file.to_string_lossy();
    let line = line.max(1).to_string();
    // In one go: a file's name can have what looks like a placeholder.
    let fill = |word: &str| {
        let (mut out, mut rest) = (String::new(), word);
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let (value, name) = [("{file}", &*file), ("{line}", &line)].into_iter().find(|(n, _)| rest.starts_with(n)).map_or(("{", "{"), |(n, v)| (v, n));
            out.push_str(value);
            rest = &rest[name.len()..];
        }
        out + rest
    };
    template.split_whitespace().map(fill).collect()
}

/// Opens `file` at `line` as the settings say.
pub fn open(s: &Settings, file: &Path, line: u32) -> std::io::Result<()> {
    match &s.editor_app {
        Some(id) => {
            let app = Editor::find(id).ok_or_else(|| std::io::Error::other(format!("{id} isn't installed")))?;
            run(&app.command(file, line))
        }
        None => run(&args(s.editor.as_deref().unwrap_or(DEFAULT), file, line)),
    }
}

/// Starts a command without waiting for it. It runs through the login shell, so commands
/// on the user's shell PATH work when the app was started from Finder.
fn run(args: &[String]) -> std::io::Result<()> {
    if args.is_empty() {
        return Err(std::io::Error::other("empty editor command"));
    }
    let mut shell = Command::new(std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned()));
    shell.arg("-lc").arg(r#"exec "$0" "$@""#).args(args);
    start(shell)
}

fn start(mut command: Command) -> std::io::Result<()> {
    // An editor can run for as long as the file is open in it.
    let mut child = dv_core::process::own_descriptors_only(&mut command).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    // Until someone asks how it ended, the system keeps it listed.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Processes of ours that ended and are still listed.
    fn left_over() -> usize {
        let out = Command::new("/bin/ps").args(["-axo", "ppid=,stat="]).output().unwrap();
        let me = std::process::id().to_string();
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.split_whitespace().next() == Some(&me) && l.contains('Z')).count()
    }

    #[test]
    fn an_editor_holds_no_pipe_it_was_not_given() {
        // It runs past the check: one that holds the pipe would hold it all along.
        let mut sleep = Command::new("/bin/sleep");
        sleep.arg("5");
        assert!(dv_core::process::leaves_pipes_alone(|| start(sleep).unwrap()));
    }

    #[test]
    fn a_command_that_ended_leaves_nothing_behind() {
        for _ in 0..3 {
            start(Command::new("/usr/bin/true")).unwrap();
        }
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while left_over() > 0 {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn a_files_name_is_not_a_placeholder() {
        assert_eq!(args("zed {file}:{line}", Path::new("/a/{line}.txt"), 24), ["zed", "/a/{line}.txt:24"]);
        assert_eq!(args("x {line}{file}{other}", Path::new("/{file}"), 2), ["x", "2/{file}{other}"]);
    }

    #[test]
    fn placeholders_and_spaces() {
        let f = Path::new("/a b/c.rs");
        assert_eq!(args("zed {file}:{line}", f, 12), ["zed", "/a b/c.rs:12"]);
        assert_eq!(args("idea --line {line} {file}", f, 0), ["idea", "--line", "1", "/a b/c.rs"]);
        assert_eq!(args(DEFAULT, f, 3), ["open", "/a b/c.rs"]);
    }

    #[test]
    fn runs_through_the_shell() {
        let dir = std::env::temp_dir().join(format!("dv-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        // `touch` stands in for an editor: it receives the filled-in path.
        open(&Settings { editor: Some("touch {file}".into()), ..Settings::default() }, &out, 1).unwrap();
        for _ in 0..100 {
            if out.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(out.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An app bundle with `files`, its executable `exe`.
    fn app(dir: &Path, name: &str, exe: &str, files: &[&str]) -> Editor {
        let path = dir.join(format!("{name}.app"));
        let exe = format!("MacOS/{exe}");
        for f in files.iter().copied().chain([exe.as_str()]) {
            let f = path.join("Contents").join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "").unwrap();
        }
        let plist = format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>test.{name}</string>\
             <key>CFBundleExecutable</key><string>{}</string></dict></plist>",
            &exe[6..]
        );
        std::fs::write(path.join("Contents/Info.plist"), plist).unwrap();
        Editor::at(path).unwrap()
    }

    #[test]
    fn each_kind_of_editor_is_told_the_line_its_own_way() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let of = |name: &str, exe: &str, files: &[&str]| {
            let e = app(dir.path(), name, exe, files);
            assert_eq!((e.id.as_str(), e.name.as_str()), (format!("test.{name}").as_str(), name));
            e.command(Path::new("/a b/c.ts"), 12).join("|").replace(&format!("{root}/"), "")
        };
        assert_eq!(
            of("Fork", "Electron", &["Resources/app/out/cli.js", "Resources/app/product.json", "Resources/app/bin/fork"]),
            "/usr/bin/env|ELECTRON_RUN_AS_NODE=1|Fork.app/Contents/MacOS/Electron|Fork.app/Contents/Resources/app/out/cli.js|--goto|/a b/c.ts:12"
        );
        assert_eq!(of("Zed", "zed", &["MacOS/cli"]), "Zed.app/Contents/MacOS/cli|/a b/c.ts:12");
        assert_eq!(of("Sublime Text", "sublime_text", &["SharedSupport/bin/subl"]), "Sublime Text.app/Contents/SharedSupport/bin/subl|/a b/c.ts:12");
        assert_eq!(of("Xcode", "Xcode", &["Developer/usr/bin/xed"]), "Xcode.app/Contents/Developer/usr/bin/xed|--line|12|/a b/c.ts");
        assert_eq!(of("WebStorm", "webstorm", &["Resources/product-info.json"]), "/usr/bin/open|-na|WebStorm.app|--args|--line|12|/a b/c.ts");
        assert_eq!(of("Other", "other", &[]), "/usr/bin/open|-a|Other.app|/a b/c.ts");
    }

    #[test]
    fn the_systems_own_editor_is_found_with_its_icon() {
        let all = Editor::installed();
        let e = all.iter().find(|e| e.id == "com.apple.TextEdit").expect("TextEdit is always there");
        assert_eq!((e.name.as_str(), Editor::find(&e.id).as_ref()), ("TextEdit", Some(e)));
        let icon = e.icon().unwrap();
        assert!(icon.bytes().starts_with(b"\x89PNG"));
        let mut ids: Vec<&str> = all.iter().map(|e| e.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "each once");
        let gone = open(&Settings { editor_app: Some("test.gone".into()), ..Settings::default() }, Path::new("/x"), 1);
        assert_eq!(gone.unwrap_err().to_string(), "test.gone isn't installed");
    }
}

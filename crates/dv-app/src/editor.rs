//! Opening a file in the user's editor: an app picked in the settings, else the `editor`
//! setting, a command with `{file}` and `{line}` placeholders (e.g. `zed {file}:{line}`);
//! without either, the system picks the default app. Which apps there are, and how each is told
//! the line, is the system's part ([`crate::system::Editors`]).

use crate::backdrop::STARTED;
use crate::persist::Settings;
use crate::settings::settings;
use crate::system::editors;
use dv_platform::{processes, tools};
use gpui::{App, BorrowAppContext, Global, Image};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

/// An installed app that edits code.
#[derive(Clone, Debug, PartialEq)]
pub struct Editor {
    /// The system's name of it.
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

/// The apps to choose from, as they were found last.
#[derive(Default)]
pub struct Installed {
    /// None until they were looked for.
    pub editors: Option<Vec<Editor>>,
    /// By the id of the app; none for an app without one.
    pub icons: HashMap<String, Option<Arc<Image>>>,
    looking: bool,
}

impl Global for Installed {}

impl Installed {
    /// Whether they, or the one that is `picked`, are still looked for: those that are known are there
    /// meanwhile.
    pub fn is_loading(&self, picked: Option<&str>) -> bool {
        self.looking && self.editors.as_ref().is_none_or(|all| picked.is_some_and(|id| all.iter().all(|e| e.id != id)))
    }
}

/// Looks for the installed editors with their icons, and the one that is picked, whatever it is; one
/// look at a time. Not on the thread that draws: every app's files are read for it, which takes seconds
/// on a slow disk.
pub fn look(cx: &mut App) {
    let known = cx.update_default_global(|here: &mut Installed, _| (!std::mem::replace(&mut here.looking, true)).then(|| here.icons.keys().cloned().collect::<HashSet<_>>()));
    let Some(known) = known else { return };
    let picked = settings(cx).editor_app;
    let also = picked.clone();
    cx.spawn(async move |cx| {
        crate::pause("editors").await;
        let found = cx.background_executor().spawn(async move {
            let mut found = editors().installed();
            let other = also.filter(|id| found.iter().all(|e| e.id != *id));
            found.extend(other.and_then(|id| editors().find(&id)));
            let new = found.iter().filter(|e| !known.contains(&e.id));
            let icons: Vec<_> = new.map(|e| (e.id.clone(), editors().icon(e))).collect();
            (found, icons)
        });
        let (found, icons) = found.await;
        cx.update(|cx| {
            // Another one can have been picked meanwhile.
            let other = settings(cx).editor_app.filter(|id| picked.as_ref() != Some(id) && found.iter().all(|e| e.id != *id));
            cx.update_default_global(|here: &mut Installed, _| {
                here.icons.extend(icons);
                (here.editors, here.looking) = (Some(found), false);
            });
            if other.is_some() {
                look(cx);
            }
        });
    })
    .detach();
}

/// Looks for them once the app has started, so that the settings open with them.
pub fn look_ahead(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(STARTED).await;
        cx.update(look);
    })
    .detach();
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

/// Opens `file` at `line` as the settings say. It looks for the app, so not on the thread that draws.
pub fn open(s: &Settings, file: &Path, line: u32) -> std::io::Result<()> {
    match &s.editor_app {
        Some(id) => {
            let app = editors().find(id).ok_or_else(|| std::io::Error::other(format!("{id} isn't installed")))?;
            run(&editors().command(&app, file, line))
        }
        None => run(&args(s.editor.as_deref().unwrap_or(editors().default_command()), file, line)),
    }
}

/// Starts a command without waiting for it. It runs as in the user's shell, so commands on its
/// PATH work when the desktop started the app.
fn run(args: &[String]) -> std::io::Result<()> {
    if args.is_empty() {
        return Err(std::io::Error::other("empty editor command"));
    }
    start(tools().in_shell(args))
}

fn start(mut command: Command) -> std::io::Result<()> {
    // An editor can run for as long as the file is open in it.
    let mut child = processes().own_descriptors_only(&mut command).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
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
        assert!(dv_platform::testing::leaves_pipes_alone(|| start(sleep).unwrap()));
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
        assert_eq!(args(editors().default_command(), f, 3).last().unwrap(), "/a b/c.rs");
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
}

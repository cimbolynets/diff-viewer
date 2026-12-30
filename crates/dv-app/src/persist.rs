//! What the app remembers between runs: repositories, tabs, recent comparisons, and the
//! user's settings. Everything lives in the system's folder for it ([`dv_platform::Folders`];
//! `DV_STATE_DIR` overrides it, for development).

use crate::backdrop::Background;
use crate::file_mark::Kind;
use crate::file_tab::FileRef;
use crate::fonts::CodeFont;
use crate::history::Look;
use crate::side_panel::TreeAt;
use crate::themes::ColorTheme;
use dv_core::compare::{Comparison, Preset};
use dv_core::DiffSpec;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[cfg(test)]
thread_local! {
    /// This test's state directory (tests run in parallel, each on its own thread).
    pub static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// A state directory set for this run (benchmarks keep theirs apart from the user's).
static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keeps this run's state in `dir` (before anything reads or saves it).
#[cfg_attr(not(feature = "bench"), allow(dead_code))]
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// A state directory other than the app's own.
fn set_apart() -> Option<PathBuf> {
    if let Some(d) = DIR.get() {
        return Some(d.clone());
    }
    #[cfg(test)]
    if let Some(d) = TEST_DIR.with_borrow(|d| d.clone()) {
        return Some(d);
    }
    std::env::var_os(dv_cli::ipc::STATE_DIR_ENV).filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// The app's state directory.
pub fn dir() -> PathBuf {
    set_apart().unwrap_or_else(dv_cli::ipc::state_dir)
}

/// Where what can be made again is kept.
pub fn caches() -> PathBuf {
    set_apart().map_or_else(dv_cli::ipc::caches_dir, |d| d.join("caches"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub repos: Vec<RepoState>,
    pub tabs: Vec<TabSpec>,
    pub active: usize,
    pub sidebar: bool,
    /// One file at a time instead of all files in one scroll.
    pub one_file: bool,
    pub split: bool,
    /// Newest first.
    pub recents: Vec<Recent>,
    pub window: Option<WindowState>,
    /// Widths of the workspace sidebar and the Files/Commits panel.
    pub sidebar_w: f32,
    pub side_panel_w: f32,
    pub side_panel: bool,
}

/// Window frame in screen points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

impl Default for State {
    fn default() -> State {
        State {
            repos: Vec::new(),
            tabs: Vec::new(),
            active: 0,
            sidebar: true,
            one_file: false,
            split: true,
            recents: Vec::new(),
            window: None,
            sidebar_w: crate::ui::SIDEBAR_W,
            side_panel_w: crate::ui::SIDE_PANEL_W,
            side_panel: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepoState {
    /// The repository's main root (`RepoInfo::main_root`).
    pub path: PathBuf,
    pub color: u32,
    pub collapsed: bool,
}

/// One tab: what it reviews and how. It can be opened with no more than a path.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TabSpec {
    /// The worktree (or any directory in it) the review runs in.
    pub path: PathBuf,
    /// Review this branch instead of the worktree's checked-out one.
    pub branch: Option<String>,
    /// What to compare, if that preset is available.
    pub comparison: Option<Comparison>,
    /// Explicit refs instead of a preset.
    #[serde(default, with = "refs")]
    pub explicit: Option<DiffSpec>,
    /// The branch whose comments go with those refs, where they don't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments_of: Option<String>,
    /// What the tab showed last time, for its label before the repository is read again.
    pub title: Option<TabTitle>,
    /// The diff the tab showed last time: loading starts on it while the repository is
    /// read, and is redone only if the comparison now resolves differently.
    #[serde(default, with = "refs")]
    pub last: Option<DiffSpec>,
    /// The tab shows this file rather than a comparison.
    pub file: Option<FileRef>,
    /// The next file gone to takes this tab.
    pub temporary: bool,
    /// Written only if there are any.
    #[serde(default, skip_serializing_if = "Folders::is_empty")]
    pub folders: Folders,
    /// What was read in it, and where the tree beside that was: it opens there.
    #[serde(default, deserialize_with = "if_readable", skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    #[serde(default, deserialize_with = "if_readable", skip_serializing_if = "Option::is_none")]
    pub tree: Option<TreeAt>,
}

/// A saved value, or none if it can't be read: what was saved with it is of use without it.
fn if_readable<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    let saved = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(saved).ok())
}

impl TabSpec {
    /// A tab that shows `file`, gone to from the tab `from`.
    pub fn of_file(file: FileRef, temporary: bool, from: TabSpec) -> TabSpec {
        TabSpec { file: Some(file), temporary, last: None, folders: Folders::default(), look: None, tree: None, ..from }
    }
}

/// The folders of a tab's file tree that aren't as they are at first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Folders {
    /// Beside a comparison: closed by hand.
    pub closed: BTreeSet<String>,
    /// Opened by hand though all in them is viewed, by what that is marked for.
    pub opened: BTreeMap<String, BTreeSet<String>>,
    /// Beside a file, where they are closed at first: open.
    pub listed: BTreeSet<String>,
}

impl Folders {
    fn is_empty(&self) -> bool {
        *self == Folders::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabTitle {
    /// The repository's main root.
    pub repo: PathBuf,
    pub project: String,
    pub branch: String,
}

/// How refs compared are stored: every diff here has the usual lines of context.
mod refs {
    use dv_core::{DiffSpec, Target};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Refs {
        base: String,
        /// None: the working tree.
        target: Option<String>,
        merge_base: bool,
    }

    pub fn serialize<S: Serializer>(spec: &Option<DiffSpec>, to: S) -> Result<S::Ok, S::Error> {
        let refs = spec.clone().map(|DiffSpec { base, target, merge_base, .. }| {
            let target = if let Target::Rev(rev) = target { Some(rev) } else { None };
            Refs { base, target, merge_base }
        });
        refs.serialize(to)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(from: D) -> Result<Option<DiffSpec>, D::Error> {
        let refs = Option::<Refs>::deserialize(from)?;
        Ok(refs.map(|Refs { base, target, merge_base }| DiffSpec { target: target.map_or(Target::WorkingTree, Target::Rev), ..DiffSpec::working_tree(&base, merge_base) }))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub repo: PathBuf,
    pub path: PathBuf,
    pub branch: Option<String>,
    pub label: String,
    pub preset: Preset,
    /// The comparison with its options (direct, swapped, working tree), for a preset.
    pub comparison: Option<Comparison>,
    /// The refs, for explicit ones.
    #[serde(default, with = "refs")]
    pub explicit: Option<DiffSpec>,
    /// Unix seconds.
    pub at: u64,
}

pub const MAX_RECENTS: usize = 8;

impl State {
    /// The saved state, or the default when there is none. A file that can't be read is
    /// kept aside as `<name>.bad` rather than silently overwritten later.
    pub fn load(path: &Path) -> State {
        let Some(bytes) = read_saved(path) else { return State::default() };
        match serde_json::from_slice(&bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("dv: ignoring {}: {e}", path.display());
                set_aside(path);
                State::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        // Mostly nothing changed.
        if std::fs::read(path).is_ok_and(|now| now == bytes) {
            return Ok(());
        }
        save_over(path, &bytes)
    }

    /// Puts `recent` first, dropping an older entry for the same review.
    pub fn push_recent(recents: &mut Vec<Recent>, recent: Recent) {
        recents.retain(|r| !(r.path == recent.path && r.branch == recent.branch && r.preset == recent.preset && r.explicit == recent.explicit));
        recents.insert(0, recent);
        recents.truncate(MAX_RECENTS);
    }
}

/// What the settings view edits, kept in `settings.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Command that opens a file in an editor: `{file}` and `{line}` are replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// Bundle identifier of the app that opens files, rather than the command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_app: Option<String>,
    /// The code's font.
    pub code_font: CodeFont,
    /// It draws such as `=>` as one sign, where it can.
    pub ligatures: bool,
    /// The code's text, in points.
    pub code_font_size: f32,
    /// Everything else's text, in points.
    pub ui_font_size: f32,
    /// Long lines wrap instead of scrolling sideways.
    pub word_wrap: bool,
    /// Markdown files are shown as they read, not by their lines, until the reader turns that off.
    pub markdown_preview: bool,
    /// Multiplies mouse-wheel scrolling.
    pub scroll_speed: f32,
    /// Keyboard jumps and wheel steps glide instead of jumping.
    pub smooth_scroll: bool,
    /// Kinds of files left out of every diff.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_files: Vec<Kind>,
    /// The comments panel lists the oldest first; the newest otherwise.
    pub oldest_comments_first: bool,
    /// Light or dark.
    pub appearance: Appearance,
    /// The colours.
    pub theme: ColorTheme,
    /// What is behind the glass, in the light look and in the dark one.
    pub background_light: Background,
    pub background_dark: Background,
    pub navigation: Navigation,
}

/// When the definition of a name shows beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Definitions {
    /// While the pointer rests on the name.
    #[default]
    Hover,
    /// While ⌘ is held too.
    Command,
    Never,
}

/// Where code navigation gets its answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Navigation {
    #[serde(deserialize_with = "if_good")]
    pub definitions: Definitions,
    /// Languages that aren't looked up.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "good_ones")]
    pub off: Vec<String>,
    /// The user's language servers.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "good_ones")]
    pub servers: Vec<dv_navigation::Server>,
    /// What the user has set of the servers that the app knows, by their languages.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "if_good")]
    pub known: BTreeMap<String, Tuned>,
    /// Whether language servers may run in a repository, where that was said.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "good_ones")]
    pub repositories: Vec<Permission>,
    /// They don't run in the others, and nobody is asked.
    #[serde(deserialize_with = "if_good")]
    pub refuse_new: bool,
}

/// A server the app knows, as the user runs it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuned {
    /// The one to run of those that are there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// After the app's own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Over the app's own.
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub settings: serde_json::Value,
}

/// A repository, by its main worktree, and what tells it from another that takes its place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Repository {
    pub path: PathBuf,
    pub identity: String,
}

/// Whether language servers may run in a repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Run {
    Ask,
    Allow,
    Never,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Permission {
    #[serde(flatten)]
    pub repository: Repository,
    pub run: Run,
}

/// The default for a value that isn't one, without losing those beside it.
fn if_good<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The entries of a list that can be read.
fn good_ones<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    let serde_json::Value::Array(entries) = value else { return Ok(Vec::new()) };
    Ok(entries.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

impl Navigation {
    /// TypeScript and JavaScript, in `off`.
    pub const TYPESCRIPT: &str = "typescript";

    pub fn is_on(&self, language: &str) -> bool {
        !self.off.iter().any(|l| l == language)
    }

    pub fn turn(&mut self, language: &str, on: bool) {
        self.off.retain(|l| l != language);
        if !on {
            self.off.push(language.to_owned());
        }
    }

    /// What is set of the server of a language that the app knows.
    pub fn tuned(&self, language: &str) -> Tuned {
        self.known.get(language).cloned().unwrap_or_default()
    }

    pub fn tune(&mut self, language: &str, f: impl FnOnce(&mut Tuned)) {
        let mut tuned = self.tuned(language);
        f(&mut tuned);
        if tuned == Tuned::default() {
            self.known.remove(language);
        } else {
            self.known.insert(language.to_owned(), tuned);
        }
    }

    pub fn run_in(&self, repository: &Repository) -> Run {
        let said = self.repositories.iter().find(|p| p.repository == *repository).map(|p| p.run);
        said.unwrap_or(if self.refuse_new { Run::Never } else { Run::Ask })
    }

    /// Lets servers run in `repository` or not; what was said of another in its place goes.
    pub fn set_run(&mut self, repository: &Repository, run: Run) {
        let new = Permission { repository: repository.clone(), run };
        match self.repositories.iter_mut().find(|p| p.repository.path == repository.path) {
            Some(old) => *old = new,
            None => self.repositories.push(new),
        }
    }

    /// Whether servers may run in a repository with these that they may not with `next`.
    pub fn allows_more_than(&self, next: &Navigation) -> bool {
        self.repositories.iter().any(|p| p.run == Run::Allow && next.run_in(&p.repository) != Run::Allow)
    }

    /// The languages that aren't looked up with `next` as they are with these.
    pub fn differs_in(&self, next: &Navigation) -> Vec<String> {
        let off = next.off.iter().filter(|l| self.is_on(l)).cloned();
        let own = self.servers.iter().filter(|s| !next.servers.contains(s)).map(|s| s.language.clone());
        let known = self.known.keys().chain(next.known.keys()).filter(|l| self.known.get(*l) != next.known.get(*l)).cloned();
        let all: std::collections::BTreeSet<String> = off.chain(own).chain(known).collect();
        all.into_iter().collect()
    }
}

/// Light or dark: the system's, or set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}


pub const CODE_FONT_SIZES: std::ops::RangeInclusive<f32> = 9.0..=20.0;
pub const UI_FONT_SIZES: std::ops::RangeInclusive<f32> = 11.0..=16.0;
pub const SCROLL_SPEEDS: std::ops::RangeInclusive<f32> = 0.5..=4.0;


impl Default for Settings {
    fn default() -> Settings {
        Settings {
            editor: None,
            editor_app: None,
            code_font: CodeFont::default(),
            ligatures: true,
            code_font_size: 12.,
            ui_font_size: 13.,
            word_wrap: false,
            markdown_preview: true,
            scroll_speed: 1.5,
            smooth_scroll: false,
            hidden_files: Vec::new(),
            oldest_comments_first: false,
            appearance: Appearance::System,
            theme: ColorTheme::GitHub,
            background_light: Background::default_for(true),
            background_dark: Background::default_for(false),
            navigation: Navigation::default(),
        }
    }
}

impl Settings {
    /// The saved settings: a value that doesn't fit takes its default and the others stay;
    /// a file that can't be read at all is kept aside as `<name>.bad`.
    pub fn load(path: &Path) -> Settings {
        let Some(bytes) = read_saved(path) else { return Settings::default() };
        let s = match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(serde_json::Value::Object(saved)) => Settings::from_fields(saved),
            Ok(_) | Err(_) => {
                eprintln!("dv: ignoring {}", path.display());
                set_aside(path);
                Settings::default()
            }
        };
        s.clamped()
    }

    /// What is saved now, read again while the app runs: `None` while it can't be used (an
    /// edit by hand not finished, say) or isn't there, when the settings stay as they are. One
    /// that can't be used is left where it is, and isn't written over until it can be.
    pub fn read_again(path: &Path) -> Option<Settings> {
        let bytes = read_saved(path)?;
        match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(serde_json::Value::Object(saved)) => Some(Settings::from_fields(saved).clamped()),
            Ok(_) | Err(_) => {
                UNREAD.lock().unwrap_or_else(|e| e.into_inner()).push(path.to_owned());
                None
            }
        }
    }

    /// The defaults, with each of `saved`'s fields that has the right type.
    fn from_fields(saved: serde_json::Map<String, serde_json::Value>) -> Settings {
        let serde_json::Value::Object(mut merged) = serde_json::to_value(Settings::default()).unwrap_or_default() else {
            return Settings::default();
        };
        for (key, value) in saved {
            let mut trial = merged.clone();
            trial.insert(key, value);
            if serde_json::from_value::<Settings>(serde_json::Value::Object(trial.clone())).is_ok() {
                merged = trial;
            }
        }
        serde_json::from_value(serde_json::Value::Object(merged)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        save_over(path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn background(&self, light: bool) -> &Background {
        if light { &self.background_light } else { &self.background_dark }
    }

    pub fn background_mut(&mut self, light: bool) -> &mut Background {
        if light { &mut self.background_light } else { &mut self.background_dark }
    }

    /// Values pulled into the ranges the app supports.
    pub fn clamped(self) -> Settings {
        let clamp = |v: f32, r: &std::ops::RangeInclusive<f32>, d: f32| if v.is_finite() { v.clamp(*r.start(), *r.end()) } else { d };
        let d = Settings::default();
        Settings {
            code_font: if crate::system::fonts().code().contains(&self.code_font) { self.code_font } else { d.code_font },
            code_font_size: clamp(self.code_font_size, &CODE_FONT_SIZES, d.code_font_size),
            ui_font_size: clamp(self.ui_font_size, &UI_FONT_SIZES, d.ui_font_size),
            scroll_speed: clamp(self.scroll_speed, &SCROLL_SPEEDS, d.scroll_speed),
            background_light: self.background_light.fitting(true),
            background_dark: self.background_dark.fitting(false),
            ..self
        }
    }
}

/// Saved files that are there but couldn't be read: they aren't written over until they are
/// read, so that what is in them isn't lost.
static UNREAD: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());

/// The bytes of a saved file; `None` when there is none, or it can't be read (then it isn't
/// written over until it is).
fn read_saved(path: &Path) -> Option<Vec<u8>> {
    let read = std::fs::read(path);
    let mut unread = UNREAD.lock().unwrap_or_else(|e| e.into_inner());
    unread.retain(|p| p != path);
    match read {
        Ok(bytes) => Some(bytes),
        // A link to what isn't there (on a disk not mounted, say) is kept until it can be read.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !is_link(path) => None,
        Err(e) => {
            eprintln!("dv: can't read {}: {e}", path.display());
            unread.push(path.to_owned());
            None
        }
    }
}

/// Whether the saved file at `path` is there but couldn't be read: what it holds isn't known.
pub fn unread(path: &Path) -> bool {
    UNREAD.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| p == path)
}

/// Keeps a saved file that can't be used aside as `<name>.bad`, beside any set aside before. A
/// link stays as it is (what it links to may be shared with other machines), as does a file
/// that can't be moved: neither is written over until it can be read.
fn set_aside(path: &Path) {
    let moved = !is_link(path) && aside(path).inspect_err(|e| eprintln!("dv: can't keep {} aside: {e}", path.display())).is_ok();
    if !moved {
        UNREAD.lock().unwrap_or_else(|e| e.into_inner()).push(path.to_owned());
    }
}

/// Moves `path` to the first of `<name>.bad`, `<name>.bad.2`, … that isn't taken.
fn aside(path: &Path) -> std::io::Result<()> {
    for n in 1..100 {
        let to = if n == 1 { path.with_extension("json.bad") } else { path.with_extension(format!("json.bad.{n}")) };
        // Unlike a rename, a link fails where the name is taken: nothing is replaced.
        match std::fs::hard_link(path, &to) {
            Ok(()) => return std::fs::remove_file(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many set aside already"))
}

/// Writes `bytes` over the saved file at `path`, unless it is there unread.
fn save_over(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if unread(path) {
        return Err(std::io::Error::other("it couldn't be read, so it isn't written over"));
    }
    write_atomic(path, bytes)
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Writes `path` through a temporary file and a rename, so it is never half written. The
/// temporary name is this process's: two apps saving at once don't mix their writes. A link
/// stays one: what it points at is written.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let path = if is_link(path) { &std::fs::canonicalize(path)? } else { path };
    if let Some(d) = path.parent() {
        dv_platform::files().create_private_folders(d)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_entry_of_code_navigation_is_forgotten_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"word_wrap":true,"navigation":{"off":["go",1],"definitions":"sometimes","known":[],"refuse_new":1,
            "repositories":["/r",{"path":"/other","identity":"123","run":"allow"},{"path":"/third","identity":"4","run":"perhaps"}]}}"#).unwrap();
        let s = Settings::load(&path);
        assert!(s.word_wrap);
        let other = Permission { repository: Repository { path: "/other".into(), identity: "123".into() }, run: Run::Allow };
        assert_eq!(s.navigation, Navigation { off: vec!["go".into()], repositories: vec![other], ..Navigation::default() });
    }

    /// One set aside before stays as it was: the next is set aside beside it.
    #[test]
    fn a_file_set_aside_doesnt_replace_one_set_aside_before() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(path.with_extension("json.bad"), "recovery data").unwrap();
        std::fs::write(&path, "{broken").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert_eq!(std::fs::read_to_string(path.with_extension("json.bad")).unwrap(), "recovery data");
        let kept: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        assert!(kept.contains(&"{broken".to_owned()) && !path.exists(), "{kept:?}");
    }

    /// A link (to settings shared between machines, say) stays one: what it links to is kept as
    /// it is until it can be read.
    #[test]
    fn a_link_to_a_file_that_cant_be_read_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(dir.path().join("shared.json"), "{broken").unwrap();
        std::os::unix::fs::symlink("shared.json", &path).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(Settings::default().save(&path).is_err());
        assert!(is_link(&path));
        assert_eq!(std::fs::read_to_string(dir.path().join("shared.json")).unwrap(), "{broken");
    }

    #[test]
    fn a_link_is_written_through_and_one_to_nothing_isnt_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let target = dir.path().join("not-mounted").join("settings.json");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        let is_link = || std::fs::symlink_metadata(&path).unwrap().file_type().is_symlink();
        assert!(Settings::load(&path).save(&path).is_err() && is_link());
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, r#"{"word_wrap":true}"#).unwrap();
        let mut s = Settings::load(&path);
        assert!(s.word_wrap);
        s.scroll_speed = 2.5;
        s.save(&path).unwrap();
        assert!(is_link());
        assert_eq!(Settings::load(&target).scroll_speed, 2.5);
    }

    #[test]
    fn a_bad_setting_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"editor":"zed {file}:{line}","code_font_size":"12","word_wrap":true,"scroll_speed":2.5,"background_dark":{"pattern":"embers"}}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.editor.as_deref(), Some("zed {file}:{line}"));
        assert!(s.word_wrap);
        assert_eq!(s.scroll_speed, 2.5);
        assert_eq!(s.background_dark, Background::default_for(false), "a retired pattern falls back to the default");
        assert_eq!(s.code_font_size, Settings::default().code_font_size, "the bad one takes its default");
    }

    #[test]
    fn the_settings_of_code_navigation_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut s = Settings::default();
        s.navigation.turn("go", false);
        s.navigation.turn("go", false);
        let repo = Repository { path: "/r".into(), identity: "123".into() };
        s.navigation.set_run(&repo, Run::Never);
        s.navigation.set_run(&repo, Run::Allow);
        s.navigation.tune("rust", |t| t.args.push("-v".into()));
        s.navigation.definitions = Definitions::Command;
        let known = dv_navigation::servers::Known::Ty.server(Path::new("/bin/ty"), Path::new("/c"));
        s.navigation.servers.push(dv_navigation::Server { settings: serde_json::Value::Null, ..known });
        assert_eq!((s.navigation.off.len(), s.navigation.repositories.len(), s.navigation.is_on("go")), (1, 1, false));
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        s.navigation.tune("rust", |t| t.args.clear());
        assert!(s.navigation.known.is_empty(), "what is as the app has it isn't kept");
    }

    #[test]
    fn what_ends_is_what_may_not_run_as_it_does() {
        let repo = Repository { path: "/r".into(), identity: "123".into() };
        let mut was = Navigation::default();
        was.set_run(&repo, Run::Allow);
        was.servers.push(dv_navigation::servers::OFFERS[0].server(Path::new("/c")));
        let after = |f: &dyn Fn(&mut Navigation)| {
            let mut next = was.clone();
            f(&mut next);
            (was.allows_more_than(&next), was.differs_in(&next))
        };
        let of = |l: &str| (false, vec![l.to_owned()]);
        assert_eq!(after(&|_| {}), (false, vec![]));
        assert_eq!(after(&|n| n.turn("go", false)), of("go"));
        assert_eq!(after(&|n| n.servers[0].args.clear()), of("swift"));
        assert_eq!(after(&|n| n.servers.clear()), of("swift"));
        assert_eq!(after(&|n| n.tune("rust", |t| t.args.push("-v".into()))), of("rust"));
        assert_eq!(after(&|n| n.definitions = Definitions::Never), (false, vec![]));
        assert_eq!(after(&|n| n.set_run(&repo, Run::Never)), (true, vec![]));
        assert_eq!(after(&|n| n.set_run(&repo, Run::Ask)), (true, vec![]));
        assert_eq!(after(&|n| n.refuse_new = true), (false, vec![]), "it was said of this one");
        let mut off = was.clone();
        off.turn("go", false);
        assert!(off.differs_in(&was).is_empty(), "nothing of it runs yet");
    }

    #[test]
    fn a_repository_nothing_was_said_of_is_as_new_ones_are() {
        let (repo, replaced) = (Repository { path: "/r".into(), identity: "1".into() }, Repository { path: "/r".into(), identity: "2".into() });
        let mut n = Navigation::default();
        assert_eq!(n.run_in(&repo), Run::Ask);
        n.set_run(&repo, Run::Allow);
        assert_eq!((n.run_in(&repo), n.run_in(&replaced)), (Run::Allow, Run::Ask));
        n.refuse_new = true;
        assert_eq!((n.run_in(&repo), n.run_in(&replaced)), (Run::Allow, Run::Never));
        n.set_run(&replaced, Run::Ask);
        assert_eq!((n.repositories.len(), n.run_in(&replaced), n.run_in(&repo)), (1, Run::Ask, Run::Never));
    }

    #[test]
    fn the_kinds_hidden_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings { hidden_files: vec![Kind::Test, Kind::Lock], ..Settings::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        std::fs::write(&path, r#"{"hidden_files":["test","no-such-kind"],"word_wrap":true}"#).unwrap();
        let s = Settings::load(&path);
        assert!(s.hidden_files.is_empty() && s.word_wrap);
    }

    #[test]
    fn versions_are_side_by_side_unless_the_user_chose_one_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        assert!(State::load(&path).split);
        State { split: false, ..State::default() }.save(&path).unwrap();
        assert!(!State::load(&path).split);
    }

    #[test]
    fn a_file_there_that_cant_be_read_isnt_written_over() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        for name in ["workspace.json", "settings.json"] {
            let path = dir.path().join(name);
            type Load = fn(&Path) -> bool;
            type Save = fn(&Path) -> std::io::Result<()>;
            let (load, save): (Load, Save) = if name == "workspace.json" {
                (|p| State::load(p) == State::default(), |p| State::default().save(p))
            } else {
                (|p| Settings::load(p) == Settings::default(), |p| Settings::default().save(p))
            };
            let mine = match name {
                "workspace.json" => serde_json::to_string(&State { split: false, ..State::default() }).unwrap(),
                _ => r#"{"word_wrap":true}"#.to_owned(),
            };
            std::fs::write(&path, &mine).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
            assert!(load(&path), "{name}: the defaults meanwhile");
            assert!(save(&path).is_err(), "{name}: not written over");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), mine, "{name}: as it was");
            // Read again once it can be, it is saved again.
            assert!(!load(&path), "{name}: read");
            assert!(save(&path).is_ok());
        }
    }

    #[test]
    fn a_file_that_cant_be_set_aside_isnt_written_over() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        for name in ["workspace.json", "settings.json"] {
            let path = dir.path().join(name);
            std::fs::write(&path, "{ not json").unwrap();
            // Nothing can be moved in its folder.
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
            let saved = if name == "workspace.json" {
                assert_eq!(State::load(&path), State::default());
                State::default().save(&path)
            } else {
                assert_eq!(Settings::load(&path), Settings::default());
                Settings::default().save(&path)
            };
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(saved.is_err_and(|e| e.to_string().contains("isn't written over")), "{name}: not written over");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json", "{name}");
        }
    }

    #[test]
    fn a_settings_file_that_cant_be_read_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert_eq!(std::fs::read_to_string(path.with_extension("json.bad")).unwrap(), "{ not json");
    }

    #[test]
    fn a_recent_comparison_keeps_its_refs_and_options() {
        let recent = Recent {
            repo: "/r".into(),
            path: "/r".into(),
            branch: None,
            label: "r › feat".into(),
            preset: Preset::Custom,
            comparison: None,
            explicit: Some(DiffSpec::direct("abc123", "def456")),
            at: 1,
        };
        let back: Recent = serde_json::from_str(&serde_json::to_string(&recent).unwrap()).unwrap();
        assert_eq!(back, recent);
    }

    #[test]
    fn round_trip_and_bad_files() {
        let dir = std::env::temp_dir().join(format!("dv-persist-{}", std::process::id()));
        let path = dir.join("workspace.json");
        assert_eq!(State::load(&path), State::default(), "missing file");
        let state = State {
            repos: vec![RepoState { path: "/r".into(), color: 0x5aa9ff, collapsed: true }],
            tabs: vec![TabSpec {
                path: "/r".into(),
                branch: Some("feat".into()),
                comparison: Some(Comparison::new(Preset::RemotePr)),
                explicit: None,
                comments_of: None,
                title: None,
                last: Some(DiffSpec::merge_base("origin/main", "feat")),
                file: Some(crate::file_tab::FileRef {
                    path: "src/a.rs".into(),
                    version: crate::file_tab::Version { rev: Some("feat".into()), label: "feat".into(), base: false, made_from: None },
                }),
                temporary: false,
                folders: Folders {
                    closed: ["src/a".into()].into(),
                    opened: [("main...feat".into(), ["src/b".into()].into())].into(),
                    listed: ["docs".into()].into(),
                },
                look: None,
                tree: Some(TreeAt { path: "docs/".into(), top: -3.5 }),
            }],
            active: 0,
            sidebar: false,
            one_file: true,
            split: false,
            recents: Vec::new(),
            window: Some(WindowState { x: 10., y: 20., w: 1200., h: 800., maximized: false }),
            sidebar_w: 300.,
            side_panel_w: 420.,
            side_panel: false,
        };
        state.save(&path).unwrap();
        assert_eq!(State::load(&path), state);

        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(State::load(&path), State::default());
        assert!(path.with_extension("json.bad").exists(), "kept aside");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn appearance_defaults_to_the_system_and_a_bad_value_keeps_the_rest() {
        let parse = |j: &str| Settings::from_fields(serde_json::from_str(j).unwrap());
        assert_eq!(Settings::default().appearance, Appearance::System);
        assert_eq!(parse(r#"{"code_font_size": 15}"#).appearance, Appearance::System);
        for (j, a) in [("system", Appearance::System), ("light", Appearance::Light), ("dark", Appearance::Dark)] {
            let s = parse(&format!(r#"{{"appearance": "{j}"}}"#));
            assert_eq!(s.appearance, a);
            assert_eq!(parse(&serde_json::to_string(&s).unwrap()), s);
        }
        let s = parse(r#"{"code_font_size": 15, "appearance": "purple"}"#);
        assert_eq!((s.code_font_size, s.appearance), (15., Appearance::System));
    }

    #[test]
    fn the_code_is_in_the_systems_first_font_with_ligatures_unless_set() {
        let parse = |j: &str| Settings::from_fields(serde_json::from_str(j).unwrap());
        let s = parse(r#"{"code_font_size": 15}"#);
        assert_eq!((s.code_font, s.ligatures), (CodeFont::default(), true));
        for &f in crate::system::fonts().code() {
            let s = parse(&format!(r#"{{"code_font": "{}", "ligatures": false}}"#, f.family()));
            assert_eq!((s.code_font, s.ligatures), (f, false));
            assert_eq!(parse(&serde_json::to_string(&s).unwrap()), s);
        }
        let s = parse(r#"{"code_font_size": 15, "code_font": "Comic Mono"}"#);
        assert_eq!((s.code_font_size, s.code_font), (15., CodeFont::default()));
    }

    #[test]
    fn the_theme_is_githubs_unless_set() {
        let parse = |j: &str| Settings::from_fields(serde_json::from_str(j).unwrap());
        assert_eq!(parse(r#"{"appearance": "dark"}"#).theme, ColorTheme::GitHub);
        for p in ColorTheme::ALL {
            let s = parse(&format!(r#"{{"theme": "{}"}}"#, p.name().to_lowercase()));
            assert_eq!(s.theme, p);
            assert_eq!(parse(&serde_json::to_string(&s).unwrap()), s);
        }
        let s = parse(r#"{"appearance": "dark", "theme": "neon"}"#);
        assert_eq!((s.appearance, s.theme), (Appearance::Dark, ColorTheme::GitHub));
    }

    #[test]
    fn settings_default_clamp_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("dv-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let d = Settings::load(&path);
        assert_eq!(d, Settings::default(), "missing file");
        assert_eq!((d.code_font_size, d.ui_font_size, d.scroll_speed, d.word_wrap, d.smooth_scroll), (12., 13., 1.5, false, false));

        // A file from before these settings existed keeps its editor and gets the defaults.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, br#"{"editor":"zed {file}:{line}"}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.editor.as_deref(), Some("zed {file}:{line}"));
        assert_eq!(s.code_font_size, 12.);

        // Out-of-range values are pulled into range.
        std::fs::write(&path, br#"{"code_font_size":99,"ui_font_size":2,"scroll_speed":-1}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!((s.code_font_size, s.ui_font_size, s.scroll_speed), (*CODE_FONT_SIZES.end(), *UI_FONT_SIZES.start(), *SCROLL_SPEEDS.start()));

        let s = Settings { word_wrap: true, smooth_scroll: true, code_font_size: 14., ..Settings::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The tab opens at the start of what it showed, and the others as they were.
    #[test]
    fn a_place_that_cant_be_read_is_left_out() {
        let tab = |b: &str| TabSpec { path: "/r".into(), branch: Some(b.into()), ..TabSpec::default() };
        let state = State { tabs: vec![tab("a"), tab("b")], ..State::default() };
        for place in [serde_json::json!({ "shown": { "Commit": [] } }), serde_json::json!(7), serde_json::Value::Null] {
            let mut saved = serde_json::to_value(&state).unwrap();
            for of in ["look", "tree"] {
                saved["tabs"][0][of] = place.clone();
            }
            assert_eq!(serde_json::from_value::<State>(saved).unwrap(), state, "{place}");
        }
    }

    #[test]
    fn recents_dedupe_and_cap() {
        let r = |p: &str, preset| Recent { repo: "/r".into(), path: p.into(), branch: None, label: p.into(), preset, comparison: None, explicit: None, at: 0 };
        let mut v = Vec::new();
        for i in 0..10 {
            State::push_recent(&mut v, r(&format!("/w{i}"), Preset::LocalBase));
        }
        assert_eq!(v.len(), MAX_RECENTS);
        State::push_recent(&mut v, r("/w5", Preset::LocalBase));
        assert_eq!(v[0].path, PathBuf::from("/w5"));
        assert_eq!(v.iter().filter(|x| x.path == Path::new("/w5")).count(), 1);
    }
}

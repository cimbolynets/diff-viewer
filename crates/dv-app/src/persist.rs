//! What the app remembers between runs: repositories, tabs, recent comparisons, and the
//! user's settings. Everything lives in `~/Library/Application Support/Diff Viewer/`
//! (`DV_STATE_DIR` overrides it, for development).

use dv_core::compare::{Comparison, Preset};
use dv_core::{DiffSpec, Target};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The app's state directory.
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("DV_STATE_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join("Library/Application Support/Diff Viewer")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub repos: Vec<RepoState>,
    pub tabs: Vec<TabState>,
    pub active: usize,
    pub sidebar: bool,
    /// One file at a time instead of all files in one scroll.
    pub one_file: bool,
    pub split: bool,
    /// Newest first.
    pub recents: Vec<Recent>,
    pub window: Option<WindowState>,
}

/// Window frame in screen points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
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
            split: false,
            recents: Vec::new(),
            window: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepoState {
    /// The repository's main root (`RepoInfo::main_root`).
    pub path: PathBuf,
    pub color: u32,
    #[serde(default)]
    pub collapsed: bool,
}

/// One tab: what it reviews and how.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    /// The worktree (or any directory in it) the review runs in.
    pub path: PathBuf,
    /// A branch reviewed without its own worktree.
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub comparison: Option<Comparison>,
    #[serde(default)]
    pub explicit: Option<Explicit>,
    /// What the tab showed last time, for its label before the repository is read again.
    #[serde(default)]
    pub title: Option<TabTitle>,
    /// The diff the tab showed last time: loading starts on it while the repository is
    /// read, and is redone only if the comparison now resolves differently.
    #[serde(default)]
    pub last: Option<Explicit>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabTitle {
    /// The repository's main root.
    pub repo: PathBuf,
    pub project: String,
    pub branch: String,
}

/// Refs given explicitly instead of a preset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Explicit {
    pub base: String,
    /// None: the working tree.
    pub target: Option<String>,
    pub merge_base: bool,
}

impl Explicit {
    pub fn from_spec(s: &DiffSpec) -> Explicit {
        Explicit {
            base: s.base.clone(),
            target: match &s.target {
                Target::Rev(t) => Some(t.clone()),
                Target::WorkingTree => None,
            },
            merge_base: s.merge_base,
        }
    }

    pub fn spec(&self) -> DiffSpec {
        match &self.target {
            Some(t) => DiffSpec { base: self.base.clone(), target: Target::Rev(t.clone()), merge_base: self.merge_base, context: 3 },
            None => DiffSpec::working_tree(&self.base, self.merge_base),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub repo: PathBuf,
    pub path: PathBuf,
    #[serde(default)]
    pub branch: Option<String>,
    pub label: String,
    pub preset: Preset,
    /// Unix seconds.
    pub at: u64,
}

pub const MAX_RECENTS: usize = 8;

impl State {
    /// The saved state, or the default when there is none. A file that can't be read is
    /// kept aside as `<name>.bad` rather than silently overwritten later.
    pub fn load(path: &Path) -> State {
        let Ok(bytes) = std::fs::read(path) else { return State::default() };
        match serde_json::from_slice(&bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("dv: ignoring {}: {e}", path.display());
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                State::default()
            }
        }
    }

    /// Writes atomically (temp file + rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }

    /// Puts `recent` first, dropping an older entry for the same review.
    pub fn push_recent(recents: &mut Vec<Recent>, recent: Recent) {
        recents.retain(|r| !(r.path == recent.path && r.branch == recent.branch && r.preset == recent.preset));
        recents.insert(0, recent);
        recents.truncate(MAX_RECENTS);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Command that opens a file in an editor: `{file}` and `{line}` are replaced.
    pub editor: Option<String>,
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bad_files() {
        let dir = std::env::temp_dir().join(format!("dv-persist-{}", std::process::id()));
        let path = dir.join("workspace.json");
        assert_eq!(State::load(&path), State::default(), "missing file");
        let state = State {
            repos: vec![RepoState { path: "/r".into(), color: 0x5aa9ff, collapsed: true }],
            tabs: vec![TabState {
                path: "/r".into(),
                branch: Some("feat".into()),
                comparison: Some(Comparison::new(Preset::RemotePr)),
                explicit: None,
                title: None,
                last: Some(Explicit { base: "origin/main".into(), target: Some("feat".into()), merge_base: true }),
            }],
            active: 0,
            sidebar: false,
            one_file: true,
            split: false,
            recents: Vec::new(),
            window: Some(WindowState { x: 10., y: 20., w: 1200., h: 800., maximized: false }),
        };
        state.save(&path).unwrap();
        assert_eq!(State::load(&path), state);

        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(State::load(&path), State::default());
        assert!(path.with_extension("json.bad").exists(), "kept aside");
        // Unknown and missing fields are tolerated.
        std::fs::write(&path, br#"{"repos":[{"path":"/x","color":1}],"future":1}"#).unwrap();
        assert_eq!(State::load(&path).repos[0].path, PathBuf::from("/x"));
        assert!(State::load(&path).sidebar, "default kept");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recents_dedupe_and_cap() {
        let r = |p: &str, preset| Recent { repo: "/r".into(), path: p.into(), branch: None, label: p.into(), preset, at: 0 };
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

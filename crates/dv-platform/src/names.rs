//! What the app is called.

/// The names of the app. A pre-release is an app of its own beside the normal one: nothing of theirs is
/// in the same place. The scripts have them too (`scripts/names.sh`, `scripts/install.sh`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct App {
    /// For people, and for its folders on macOS.
    pub title: &'static str,
    /// For its folders and its program on Linux, and for the desktop.
    pub name: &'static str,
    /// In a shell.
    pub command: &'static str,
}

impl App {
    pub const RELEASE: App = App { title: "Diff Viewer", name: "diff-viewer", command: "dv" };
    pub const ALPHA: App = App { title: "Diff Viewer Alpha", name: "diff-viewer-alpha", command: "dv-alpha" };

    pub fn is_alpha(&self) -> bool {
        *self == App::ALPHA
    }
}

/// This one: its version says which, as pre-releases have a hyphen in theirs (`1.2.0-alpha.1`).
pub const fn app() -> App {
    if env!("CARGO_PKG_VERSION_PRE").is_empty() { App::RELEASE } else { App::ALPHA }
}

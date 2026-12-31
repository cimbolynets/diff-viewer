//! Where each system has the folders of apps. All of them are here on every system, for the tests.

use crate::{App, Environment, Folders};
use std::path::PathBuf;

/// `~/Library`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) struct Library(pub App);

impl Folders for Library {
    fn state(&self, env: &Environment) -> PathBuf {
        env.home().join("Library/Application Support").join(self.0.title)
    }

    fn caches(&self, env: &Environment) -> PathBuf {
        env.home().join("Library/Caches").join(self.0.title)
    }
}

/// Linux: where the XDG Base Directory Specification has them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Xdg(pub App);

impl Folders for Xdg {
    fn state(&self, env: &Environment) -> PathBuf {
        env.path("XDG_DATA_HOME").unwrap_or_else(|| env.home().join(".local/share")).join(self.0.name)
    }

    fn caches(&self, env: &Environment) -> PathBuf {
        env.path("XDG_CACHE_HOME").unwrap_or_else(|| env.home().join(".cache")).join(self.0.name)
    }
}

/// Windows: with what stays on this computer, as comments name paths on it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct AppData(pub App);

impl Folders for AppData {
    fn state(&self, env: &Environment) -> PathBuf {
        env.path("LOCALAPPDATA").unwrap_or_else(|| env.home().join("AppData").join("Local")).join(self.0.title)
    }

    fn caches(&self, env: &Environment) -> PathBuf {
        self.state(env).join("Caches")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn with<'a>(home: Option<&str>, var: &'a dyn Fn(&str) -> Option<OsString>) -> Environment<'a> {
        Environment { home: home.map(PathBuf::from), var }
    }

    #[test]
    fn a_mac_has_them_in_the_library() {
        let env = with(Some("/Users/me"), &|_| None);
        assert_eq!(Library(App::RELEASE).state(&env), PathBuf::from("/Users/me/Library/Application Support/Diff Viewer"));
        assert_eq!(Library(App::RELEASE).caches(&env), PathBuf::from("/Users/me/Library/Caches/Diff Viewer"));
    }

    #[test]
    fn linux_has_them_where_the_user_says_or_in_the_home() {
        let env = with(Some("/home/me"), &|_| None);
        assert_eq!(Xdg(App::RELEASE).state(&env), PathBuf::from("/home/me/.local/share/diff-viewer"));
        assert_eq!(Xdg(App::RELEASE).caches(&env), PathBuf::from("/home/me/.cache/diff-viewer"));
        let env = with(Some("/home/me"), &|name| Some(if name == "XDG_DATA_HOME" { "/data" } else { "/cache" }.into()));
        assert_eq!((Xdg(App::RELEASE).state(&env), Xdg(App::RELEASE).caches(&env)), ("/data/diff-viewer".into(), "/cache/diff-viewer".into()));
        // The specification has relative ones, and empty ones, ignored.
        for ignored in ["", "data"] {
            assert_eq!(Xdg(App::RELEASE).state(&with(Some("/home/me"), &|_| Some(ignored.into()))), PathBuf::from("/home/me/.local/share/diff-viewer"));
        }
    }

    #[test]
    fn windows_has_them_in_the_local_app_data() {
        let env = with(Some("/me"), &|name| (name == "LOCALAPPDATA").then(|| "/local".into()));
        assert_eq!((AppData(App::RELEASE).state(&env), AppData(App::RELEASE).caches(&env)), ("/local/Diff Viewer".into(), "/local/Diff Viewer/Caches".into()));
        assert_eq!(AppData(App::RELEASE).state(&with(Some("/me"), &|_| None)), PathBuf::from("/me/AppData/Local/Diff Viewer"));
    }

    #[test]
    fn a_pre_release_has_its_own() {
        let env = with(Some("/me"), &|_| None);
        assert_eq!(Library(App::ALPHA).state(&env), PathBuf::from("/me/Library/Application Support/Diff Viewer Alpha"));
        assert_eq!(Xdg(App::ALPHA).caches(&env), PathBuf::from("/me/.cache/diff-viewer-alpha"));
        let of = |app: App| [&Library(app) as &dyn Folders, &Xdg(app), &AppData(app)].map(|f| [f.state(&env), f.caches(&env)]);
        assert!(of(App::RELEASE).as_flattened().iter().all(|r| of(App::ALPHA).as_flattened().iter().all(|a| !a.starts_with(r) && !r.starts_with(a))));
    }

    #[test]
    fn without_a_home_they_are_with_what_is_kept_for_a_while() {
        for home in [None, Some("")] {
            for folders in [&Library(App::RELEASE) as &dyn Folders, &Xdg(App::RELEASE), &AppData(App::RELEASE)] {
                assert!(folders.state(&with(home, &|_| None)).starts_with(std::env::temp_dir()));
            }
        }
    }
}

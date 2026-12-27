mod common;
use common::*;
use dv_cli::{Env, Outcome};
use std::path::Path;

fn started_from(exe: &str) -> Env {
    Env { exe: exe.into(), ..env(Path::new("/somewhere")) }
}

/// The app where the script installs it, and what that place is called.
fn installed() -> (String, &'static str) {
    if cfg!(target_os = "macos") {
        return ("/Applications/Diff Viewer.app/Contents/MacOS/dv".into(), "/Applications");
    }
    let place = ".local/lib/diff-viewer";
    (std::env::home_dir().unwrap().join(place).join("diff-viewer").display().to_string(), "~/.local/lib/diff-viewer")
}

#[test]
fn the_app_that_the_script_installed_is_updated() {
    let r = run(&started_from(&installed().0), &["update"]);
    assert_eq!((r.outcome, r.out.as_str(), r.err.as_str()), (Outcome::Update, "", ""));
}

#[test]
fn a_copy_elsewhere_is_not_updated_into_a_second_one() {
    for exe in ["/Users/me/Applications/Diff Viewer.app/Contents/MacOS/dv", "/src/target/debug/dv"] {
        assert_eq!(fails(&started_from(exe), &["update"], 1), format!("dv: only the app in {} can be updated, not {exe}\n", installed().1));
    }
}

mod common;
use common::*;
use dv_cli::{Env, Outcome};
use std::path::Path;

fn started_from(exe: &str) -> Env {
    Env { exe: exe.into(), ..env(Path::new("/somewhere")) }
}

#[test]
fn the_app_in_applications_is_updated() {
    let r = run(&started_from("/Applications/Diff Viewer.app/Contents/MacOS/dv"), &["update"]);
    assert_eq!((r.outcome, r.out.as_str(), r.err.as_str()), (Outcome::Update, "", ""));
}

#[test]
fn a_copy_elsewhere_is_not_updated_into_a_second_one() {
    for exe in ["/Users/me/Applications/Diff Viewer.app/Contents/MacOS/dv", "/src/target/debug/dv"] {
        assert_eq!(fails(&started_from(exe), &["update"], 1), format!("dv: only the app in /Applications can be updated, not {exe}\n"));
    }
}

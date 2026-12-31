mod common;
use common::*;
use dv_cli::{Env, Outcome};
use dv_platform::{App, app};
use std::path::Path;

fn started_from(exe: &str) -> Env {
    Env { exe: exe.into(), ..env(Path::new("/somewhere")) }
}

/// `app` where the script installs it, and what that place is called.
fn installed(app: App) -> (String, String) {
    if cfg!(target_os = "macos") {
        return (format!("/Applications/{}.app/Contents/MacOS/dv", app.title), "/Applications".into());
    }
    let place = format!(".local/lib/{}", app.name);
    (std::env::home_dir().unwrap().join(&place).join(app.name).display().to_string(), format!("~/{place}"))
}

#[test]
fn the_app_that_the_script_installed_is_updated() {
    let r = run(&started_from(&installed(app()).0), &["update"]);
    assert_eq!((r.outcome, r.out.as_str(), r.err.as_str()), (Outcome::Update, "", ""));
}

#[test]
fn a_copy_elsewhere_is_not_updated_into_a_second_one() {
    // Nor is the other app: this one's script would replace this one.
    let other = if app().is_alpha() { App::RELEASE } else { App::ALPHA };
    for exe in ["/Users/me/Applications/Diff Viewer.app/Contents/MacOS/dv", "/src/target/debug/dv", &installed(other).0] {
        assert_eq!(fails(&started_from(exe), &["update"], 1), format!("dv: only the app in {} can be updated, not {exe}\n", installed(app()).1));
    }
}

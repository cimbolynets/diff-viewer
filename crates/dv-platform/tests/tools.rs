//! What [`dv_platform::Tools`] promises.

use dv_platform::tools;
use std::path::Path;
use std::process::Command;

#[test]
fn the_programs_the_app_counts_on_run() {
    let says = |mut cmd: Command| cmd.arg("--version").output().unwrap();
    let git = says(Command::new(tools().git()));
    assert!(git.stdout.starts_with(b"git version"));
    assert!(says(tools().curl()).status.success());
    assert!(says(tools().tar()).status.success());
}

#[test]
fn arguments_reach_a_program_as_they_are() {
    let d = tempfile::tempdir().unwrap();
    let args = |path: &Path| if cfg!(windows) { vec!["git".into(), "init".into(), path.display().to_string()] } else { vec!["mkdir".into(), path.display().to_string()] };
    let made = d.path().join("a 'b' $HOME c");
    assert!(tools().in_shell(&args(&made)).output().unwrap().status.success());
    assert!(made.is_dir());
}

#[test]
fn programs_are_looked_for_in_the_users_folders_first() {
    let home = std::env::temp_dir().join("me");
    let all = tools().folders(Some(&home));
    let own = all.iter().take_while(|d| d.starts_with(&home)).count();
    assert!(own > 0 && own < all.len());
    assert!(all[own..].iter().all(|d| d.is_absolute() && !d.starts_with(&home)));
    assert_eq!(tools().folders(None), all[own..]);
}

#[test]
fn what_is_no_picture_is_not_converted() {
    let d = tempfile::tempdir().unwrap();
    let text = d.path().join("notes.txt");
    std::fs::write(&text, "no image").unwrap();
    assert!(!tools().convert_picture(&text, None, &d.path().join("out.png")));
}

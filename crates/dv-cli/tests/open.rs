mod common;
use common::*;
use dv_cli::request::Compare;
use dv_cli::{Env, OpenRequest, Outcome, ipc};
use dv_core::compare::Preset;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

fn spawned(env: &Env, args: &[&str]) -> OpenRequest {
    let r = run(env, args);
    match r.outcome {
        Outcome::Spawn(req) if r.out.is_empty() && r.err.is_empty() => req,
        other => panic!("dv {args:?}: {other:?}, stdout {:?}, stderr {:?}", r.out, r.err),
    }
}

fn at(path: &Path) -> OpenRequest {
    OpenRequest { path: Some(path.to_owned()), ..Default::default() }
}

#[test]
fn without_an_app_it_starts_one() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    std::fs::create_dir(c.join("sub")).unwrap();
    // `dv`, `dv .`, `dv PATH`, `dv open PATH` from anywhere.
    assert_eq!(spawned(&env(&c), &[]), at(&c));
    assert_eq!(spawned(&env(&c), &["."]), at(&c));
    assert_eq!(spawned(&env(&sb.path), &["clone/sub"]), at(&c.join("sub")));
    assert_eq!(spawned(&env(&c.join("sub")), &["open", ".."]), at(&c));
    assert_eq!(
        spawned(&env(&sb.path), &["open", c.to_str().unwrap(), "--new-tab"]),
        OpenRequest { new_tab: true, ..at(&c) }
    );
}

#[test]
fn files_and_lines() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let e = env(&sb.path);
    let file = |f: &str, line| OpenRequest { file: Some(f.into()), line, ..at(&c) };
    assert_eq!(spawned(&e, &["clone", "--file", "feat.txt", "--line", "3"]), file("feat.txt", Some(3)));
    assert_eq!(spawned(&e, &["clone", "--file", "./feat.txt"]), file("feat.txt", None));
    // An absolute path inside the repository becomes repository-relative.
    let abs = c.join("feat.txt");
    assert_eq!(spawned(&e, &["clone", "--file", abs.to_str().unwrap()]), file("feat.txt", None));
    // A file as PATH opens its repository at that file.
    assert_eq!(
        spawned(&e, &["clone/feat.txt", "--line", "1"]),
        OpenRequest { line: Some(1), ..file("feat.txt", None) }
    );
    let err = fails(&e, &["clone", "--file", "/elsewhere/x.rs"], 1);
    assert!(err.contains("not in the repository"), "{err}");
}

#[test]
fn a_symlink_as_path_is_the_link_not_its_target() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let other = sb.init("other");
    write(&other, "target.txt", b"t\n");
    std::os::unix::fs::symlink(other.join("target.txt"), c.join("current")).unwrap();
    std::os::unix::fs::symlink("missing.txt", c.join("dangling")).unwrap();
    let e = env(&c);
    let file = |f: &str| OpenRequest { file: Some(f.into()), ..at(&c) };
    assert_eq!(spawned(&e, &["current"]), file("current"));
    assert_eq!(spawned(&e, &["dangling"]), file("dangling"));
}

#[test]
fn compare_options_are_resolved_and_checked_before_handing_over() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let e = env(&c);
    let preset = |p, direct, wip, swapped| Compare::Preset { preset: p, direct, wip, swapped };
    assert_eq!(spawned(&e, &["--preset", "upstream"]).compare, preset(Preset::Upstream, false, false, false));
    // Flags alone apply to the default preset.
    assert_eq!(spawned(&e, &["--wip"]).compare, preset(Preset::RemoteBase, false, true, false));
    assert_eq!(
        spawned(&e, &["--base", "main"]).compare,
        Compare::Range { base: "main".into(), target: Some("feat".into()), direct: false }
    );
    assert_eq!(
        spawned(&e, &["--base", "main", "--worktree", "--direct"]).compare,
        Compare::Range { base: "main".into(), target: None, direct: true }
    );
    git(&c, &["branch", "-q", "other", "main"]);
    let r = spawned(&e, &["--branch", "other"]);
    assert_eq!((r.branch.as_deref(), r.compare), (Some("other"), Compare::Default));

    let err = fails(&e, &["--branch", "nope"], 1);
    assert!(err.contains("nope"), "{err}");
    let err = fails(&e, &["--branch", "other", "--wip"], 1);
    assert!(err.contains("not checked out"), "{err}");
    let err = fails(&e, &["--base", "no-such-ref"], 1);
    assert!(err.contains("no-such-ref"), "{err}");
    let solo = sb.init("solo");
    write(&solo, "a", b"a\n");
    commit_all(&solo, "init", 1_700_000_000);
    let err = fails(&env(&solo), &["--preset", "remote-pr"], 1);
    assert!(err.contains("remote-pr") && err.contains("uncommitted, local-base"), "{err}");
}

#[test]
fn paths_outside_a_repository() {
    let sb = Sandbox::new();
    let err = fails(&env(&sb.path), &[], 1);
    assert!(err.contains("not a git repository"), "{err}");
    assert_eq!(fails(&env(&sb.path), &["coments"], 1), "dv: no command, file or directory coments (see dv help)\n");
    let err = fails(&env(&sb.path), &["missing"], 1);
    assert!(err.contains("missing"), "{err}");
}

#[test]
fn a_running_app_gets_the_request() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let seen: Arc<Mutex<Vec<OpenRequest>>> = Arc::default();
    let s = seen.clone();
    let sock = sb.join("dv.sock");
    let _server = ipc::serve(&sock, move |r| {
        if let dv_cli::ipc::Request::Open(r) = r {
            s.lock().unwrap().push(r);
        }
        Ok(())
    })
    .unwrap();
    let e = Env { socket: sock.clone(), ..env(&c) };
    assert_eq!(ok(&e, &["--file", "feat.txt"]), "");
    assert_eq!(*seen.lock().unwrap(), vec![OpenRequest { file: Some("feat.txt".into()), ..at(&c) }]);

    // `--foreground` runs the app here instead.
    let r = run(&e, &["--foreground", "--preset", "upstream"]);
    let want = OpenRequest {
        compare: Compare::Preset { preset: Preset::Upstream, direct: false, wip: false, swapped: false },
        ..at(&c)
    };
    assert_eq!(r.outcome, Outcome::Gui(want));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn an_app_that_rejects_the_request() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let sock = sb.join("dv.sock");
    let _server = ipc::serve(&sock, |_| Err("busy".into())).unwrap();
    let err = fails(&Env { socket: sock, ..env(&c) }, &[], 1);
    assert!(err.contains("busy"), "{err}");
}

#[test]
fn the_detached_app_command() {
    let req = OpenRequest { path: Some("/r".into()), line: Some(2), file: Some("a".into()), ..Default::default() };
    let cmd = dv_cli::gui_command(Path::new("/Applications/Diff Viewer.app/Contents/MacOS/dv"), &req).unwrap();
    assert_eq!(cmd.get_program(), OsStr::new("/Applications/Diff Viewer.app/Contents/MacOS/dv"));
    assert_eq!(cmd.get_args().count(), 0);
    assert_eq!(cmd.get_current_dir(), Some(Path::new("/")));
    let envs: Vec<_> = cmd.get_envs().collect();
    assert_eq!(envs.len(), 1);
    assert_eq!(envs[0].0, dv_cli::GUI_REQUEST_ENV);
    let sent: OpenRequest = serde_json::from_str(envs[0].1.unwrap().to_str().unwrap()).unwrap();
    assert_eq!(sent, req);
    // What the started process makes of it.
    let child =
        Env { gui_request: Some(envs[0].1.unwrap().to_owned()), stdin_is_terminal: false, ..env(Path::new("/")) };
    assert_eq!(run(&child, &[]).outcome, Outcome::Gui(req));
}

/// It says so if the app gets no window, and doesn't wait for the app's end if it does.
#[test]
fn the_command_waits_for_the_window() {
    let app = |does: &str| {
        let mut child = dv_cli::start(Command::new("/bin/sh").args(["-c", does]).stdout(Stdio::piped()))?;
        let running = child.try_wait()?.is_none();
        child.kill()?;
        child.wait()?;
        Ok::<_, std::io::Error>(running)
    };
    assert!(app("echo a driver is loaded; echo dv window: open; exec sleep 60").unwrap());
    let why = |does: &str| app(does).unwrap_err().to_string();
    assert_eq!(why("echo dv window: failed there is no driver; exec sleep 60"), "there is no driver");
    assert_eq!(why("echo a driver is loaded; exit 1"), "it ended before it had a window");
    let mut unheard = dv_cli::start(Command::new("/bin/sh").args(["-c", "exec sleep 60"]).stdout(Stdio::null())).unwrap();
    assert!(unheard.try_wait().unwrap().is_none(), "nobody listens to that one");
    unheard.kill().unwrap();
    unheard.wait().unwrap();
}

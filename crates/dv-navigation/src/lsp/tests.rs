use super::{Lsp, executable, transport::Wire};
use crate::servers::Known;
use crate::testing::{Sandbox, ask, git, places, write};
use crate::worker::What;
use crate::{Action, Backend, Failure, Note, Provider, Results, Server};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Fake {
    sandbox: Sandbox,
    root: PathBuf,
    lsp: Lsp,
}

impl Fake {
    fn new(name: &str, encoding: &str, files: &[(&str, &str)]) -> Fake {
        let sandbox = Sandbox::new();
        let root = sandbox.init("repo");
        for (path, text) in files {
            write(&root, path, text.as_bytes());
        }
        let script = sandbox.join("fake_server.py");
        std::fs::write(&script, include_str!("fake_server.py")).unwrap();
        let arg = |p: PathBuf| p.display().to_string();
        let server = Server {
            language: "python".into(),
            extensions: vec!["py".into()],
            command: executable("python3").expect("python3").display().to_string(),
            args: vec![arg(script), arg(sandbox.join("table")), arg(sandbox.join("log")), name.into(), encoding.into()],
            settings: json!({"quiet": true}),
            project_files: vec!["pyproject.toml".into()],
        };
        Fake { lsp: Lsp::new(server, None), sandbox, root }
    }

    fn uri(&self, path: &str) -> String {
        url::Url::from_file_path(self.root.join(path)).unwrap().into()
    }

    fn answers(&self, table: Value) {
        // In one go: the server reads it with every message.
        std::fs::write(self.sandbox.join("next"), table.to_string()).unwrap();
        std::fs::rename(self.sandbox.join("next"), self.sandbox.join("table")).unwrap();
    }

    fn ask(&mut self, path: &str, line: &str, action: Action) -> anyhow::Result<Results> {
        let text = std::fs::read_to_string(self.root.join(path)).unwrap();
        self.lsp.query(&ask(&self.root, None, path, &text, line, action))
    }

    /// What the server was sent, by method (its questions' answers under "").
    fn told(&self, method: &str) -> Vec<Value> {
        let log = std::fs::read_to_string(self.sandbox.join("log")).unwrap();
        let all = log.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
        all.filter(|m| m["method"].as_str().unwrap_or_default() == method).collect()
    }
}

fn range(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

const FILES: &[(&str, &str)] = &[
    ("app/pyproject.toml", "[project]\n"),
    ("app/src/é b.py", "x = '🦀'; größe = 1\r\n"),
    ("app/main.py", "from b import größe\n'🦀é', größe\n"),
];

#[test]
fn places_are_translated_both_ways() {
    for (encoding, at, name) in [("utf-16", 7, (10, 15)), ("utf-8", 10, (12, 19)), ("utf-32", 6, (9, 14))] {
        let mut f = Fake::new("fake", encoding, FILES);
        let there = f.uri("app/src/é b.py");
        f.answers(json!({
            "textDocument/definition": [{"targetUri": there, "targetRange": range(0, 0, 4), "targetSelectionRange": range(0, name.0, name.1)}],
            "textDocument/references": [
                {"uri": there, "range": range(0, name.0, name.1)},
                {"uri": f.uri("app/main.py"), "range": range(0, 14, if encoding == "utf-8" { 21 } else { 19 })},
                {"uri": f.uri("app/main.py"), "range": range(0, 14, if encoding == "utf-8" { 21 } else { 19 })},
                {"uri": "file:///usr/lib/python3/site-packages/numpy/core.py", "range": range(0, 0, 1)},
                {"uri": "what is this", "range": range(0, 0, 1)},
                {"nothing": true},
            ],
        }));
        let r = f.ask("app/main.py", "'🦀é', ‸größe", Action::References).unwrap();
        assert_eq!(places(&r.definitions), ["app/src/é b.py:1 größe"], "{encoding}");
        // The definition isn't a reference, and each place is there once.
        assert_eq!(places(&r.references), ["app/main.py:1 größe"], "{encoding}");
        assert_eq!((r.note, r.more), (None, false));

        assert_eq!(f.told("textDocument/definition")[0]["params"]["position"], json!({"line": 1, "character": at}), "{encoding}");
        let opened = &f.told("textDocument/didOpen")[0]["params"]["textDocument"];
        assert_eq!((&opened["languageId"], &opened["text"]), (&json!("python"), &json!(FILES[2].1)));
        // Started for the project the file is in, not for the repository.
        assert_eq!(f.told("initialize")[0]["params"]["rootUri"].as_str().unwrap().trim_end_matches('/'), f.uri("app"));
    }
}

#[test]
fn the_server_is_told_what_changed_on_disk() {
    let mut f = Fake::new("fake", "utf-8", &[("a.py", "a\n"), ("b.py", "b\n"), ("c.py", "c\n"), ("notes.txt", "n\n")]);
    f.answers(json!({"textDocument/definition": null}));
    assert_eq!(f.ask("a.py", "‸a", Action::Definition).unwrap().note, Some(Note::Because("No definition found".into())));
    assert!(f.told("workspace/didChangeWatchedFiles").is_empty());
    write(&f.root, "a.py", b"a\na2\n");
    write(&f.root, "b.py", b"b2\n");
    write(&f.root, "d.py", b"d\n");
    write(&f.root, "notes.txt", b"n2\n");
    std::fs::remove_file(f.root.join("c.py")).unwrap();
    f.ask("a.py", "‸a2", Action::Definition).unwrap();
    let mut changes = f.told("workspace/didChangeWatchedFiles")[0]["params"]["changes"].as_array().unwrap().clone();
    changes.sort_by_key(|c| c["uri"].to_string());
    let expected: Vec<Value> = [("a.py", 2), ("b.py", 2), ("c.py", 3), ("d.py", 1)].map(|(p, t)| json!({"uri": f.uri(p), "type": t})).into();
    assert_eq!(changes, expected);
    let change = &f.told("textDocument/didChange")[0]["params"];
    assert_eq!(change["contentChanges"], json!([{"text": "a\na2\n", "range": {"start": {"line": 0, "character": 0}, "end": {"line": 1, "character": 0}}}]));
    assert_eq!(f.told("initialize").len(), 1, "the same server");
}

#[test]
fn questions_are_answered_and_nothing_is_written() {
    let mut f = Fake::new("fake", "utf-8", &[("a.py", "a\n")]);
    f.answers(json!({"textDocument/definition": null}));
    f.ask("a.py", "‸a", Action::Definition).unwrap();
    // Once this one is answered, the answers before it have been read.
    f.ask("a.py", "‸a", Action::Definition).unwrap();
    let answers = f.told("");
    let of = |id: &str| answers.iter().find(|m| m["id"] == id).unwrap()["result"].clone();
    assert_eq!(of("settings"), json!([{"quiet": true}, {"quiet": true}]));
    assert_eq!(of("edit"), json!({"applied": false}));
    assert_eq!(f.told("initialize")[0]["params"]["initializationOptions"], json!({"quiet": true}));
    assert_eq!(git(&f.root, &["status", "--short"]), "?? a.py");
}

/// It finds nothing then, wherever a name is defined.
#[test]
fn a_server_that_cant_read_the_project_is_why_nothing_is_found() {
    let mut f = Fake::new("rust-analyzer", "utf-8", &[("a.py", "a\n")]);
    f.answers(json!({"health": "error", "message": "Failed to load workspaces.\n\nNo such file", "textDocument/definition": []}));
    let why = Failure { why: "The language server can't read this project".into(), said: Some(format!("Failed to load workspaces.\nNo such file\n…{}error: no manifest\n --> here", "x".repeat(142))) };
    for _ in 0..2 {
        assert_eq!(Failure::of(f.ask("a.py", "‸a", Action::Definition).unwrap_err()), why);
    }
    assert_eq!(f.told("initialize").len(), 1, "the same server");
    f.answers(json!({"health": "warning", "textDocument/definition": []}));
    f.lsp = Lsp::new(f.lsp.server.clone(), None);
    assert_eq!(f.ask("a.py", "‸a", Action::Definition).unwrap().note, Some(Note::Because("No definition found".into())));
}

/// It has read the project, which can take minutes.
#[test]
fn one_that_doesnt_answer_goes_on() {
    let mut f = Fake::new("fake", "utf-8", &[("a.py", "a\n")]);
    f.answers(json!({"textDocument/definition": null, "error": "internal\nerror"}));
    assert_eq!(f.ask("a.py", "‸a", Action::Definition).unwrap_err().to_string(), "The language server can't answer: internal error");
    f.answers(json!({"textDocument/definition": null, "slow": true}));
    f.lsp.patience = Duration::from_millis(100);
    let e = Failure::of(f.ask("a.py", "‸a", Action::Definition).unwrap_err());
    assert_eq!(e.why, "The language server took too long", "{e:?}");
    f.answers(json!({"textDocument/definition": {"uri": f.uri("a.py"), "range": range(0, 0, 1)}}));
    f.lsp.patience = Duration::from_secs(30);
    assert_eq!(places(&f.ask("a.py", "‸a", Action::Definition).unwrap().definitions), ["a.py:1 a"], "not the late answer");
    assert_eq!((f.told("initialize").len(), f.told("$/cancelRequest").len()), (1, 1));
}

#[test]
fn nothing_is_taken_once_the_time_is_over() {
    let mut f = Fake::new("fake", "utf-8", &[("a.py", "a\n")]);
    f.answers(json!({"textDocument/definition": null}));
    f.ask("a.py", "‸a", Action::Definition).unwrap();
    let wire = &mut f.lsp.session.as_mut().unwrap().wire;
    wire.request("textDocument/definition", json!({})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let now = std::time::Instant::now();
    assert!(wire.receive(now).unwrap().is_none(), "one that always has something to say would go on for ever");
    assert!(wire.receive(now + Duration::from_secs(10)).unwrap().is_some());
}

#[test]
fn what_a_server_is_busy_with_is_told_until_it_is_done() {
    let mut f = Fake::new("fake", "utf-8", &[("a.zig", "a\n")]);
    (f.lsp.server.language, f.lsp.server.extensions) = ("zig".into(), vec!["zig".into()]);
    let backend = Backend::Local(f.lsp.server.clone());
    f.answers(json!({"textDocument/definition": null}));
    assert_eq!(super::progress(&backend), None);
    f.ask("a.zig", "‸a", Action::Definition).unwrap();
    // It told that before it answered.
    assert_eq!(super::progress(&backend).as_deref(), Some("Indexing 43%"));
    let pid = f.lsp.session.as_ref().unwrap().wire.pid();
    let tell = |token: u32, value: Value| super::note_progress(pid, &json!({"token": token, "value": value}));
    tell(2, json!({"kind": "begin", "title": "Fetching"}));
    assert_eq!(super::progress(&backend).as_deref(), Some("Fetching"));
    tell(2, json!({"kind": "end"}));
    assert_eq!(super::progress(&backend).as_deref(), Some("Indexing 43%"));
    super::note(pid, |busy| busy.with = Some("Reading the project"));
    tell(1, json!({"kind": "end"}));
    assert_eq!(super::progress(&backend).as_deref(), Some("Reading the project"));
    for token in 10..1000 {
        tell(token, json!({"kind": "begin", "title": "x".repeat(1000)}));
    }
    super::note(pid, |busy| assert!(busy.titles.len() <= 50 && busy.titles.values().all(|t| t.0.len() <= 80)));
    drop(f.lsp.session.take());
    assert_eq!(super::progress(&backend), None);
}

#[test]
fn a_project_is_read_before_it_is_asked_about() {
    let mut f = Fake::new("rust-analyzer", "utf-8", &[("a.py", "a\n")]);
    f.answers(json!({"textDocument/definition": {"uri": f.uri("a.py"), "range": range(0, 0, 1)}, "modified": 2}));
    // Asked again when the server noticed a change meanwhile.
    assert_eq!(places(&f.ask("a.py", "‸a", Action::Definition).unwrap().definitions), ["a.py:1 a"]);
    assert_eq!(f.told("textDocument/definition").len(), 3);
    let log = std::fs::read_to_string(f.sandbox.join("log")).unwrap();
    assert!(log.find("quiescent").unwrap() < log.find("textDocument/didOpen").unwrap());
}

#[test]
fn one_that_stops_is_started_again() {
    let mut f = Fake::new("fake", "utf-8", &[("a.py", "a\n")]);
    f.answers(json!({"textDocument/definition": null, "crash": true}));
    let why = Failure::of(f.ask("a.py", "‸a", Action::Definition).unwrap_err());
    assert_eq!(why, Failure { why: "The language server stopped".into(), said: Some("reading\npanicked at src/main.rs:1".into()) });
    f.answers(json!({"textDocument/definition": {"uri": f.uri("a.py"), "range": range(0, 0, 1)}}));
    assert_eq!(places(&f.ask("a.py", "‸a", Action::Definition).unwrap().definitions), ["a.py:1 a"]);
    assert_eq!(f.told("initialize").len(), 2);
}

/// Also when that shows only as it is written to.
#[test]
fn one_that_stops_is_said_to_have_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let what = What { backend: Backend::TypeScript, root: dir.path().into(), project: dir.path().into() };
    let wire = Wire::start(&executable("true").unwrap(), &[], what, &std::env::var_os("PATH").unwrap(), None).unwrap();
    let begun = std::time::Instant::now();
    let error = loop {
        match wire.notify("initialized", json!({})) {
            Err(e) => break e,
            Ok(()) => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
        assert!(begun.elapsed().as_secs() < 10);
    };
    assert_eq!(error.to_string(), "The language server stopped");
}

#[test]
fn a_program_of_the_repository_is_never_taken_for_the_server() {
    assert_eq!(executable("./python3"), None);
    assert_eq!(executable("bin/python3"), None);
    assert_eq!(executable(".."), None);
    assert!(executable("sh").is_some());
    let f = Fake::new("fake", "utf-8", &[("a.py", "a\n")]);
    let mut server = f.lsp.server.clone();
    server.command = "no-such-server".into();
    let text = ask(&f.root, None, "a.py", "a\n", "‸a", Action::Definition);
    assert_eq!(Lsp::new(server, None).query(&text).unwrap_err().to_string(), "no-such-server isn't installed");
}

#[test]
fn a_probe_runs_at_the_root() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let path = sandbox.join("ty");
    std::fs::write(&path, "#!/bin/sh\n[ \"$PWD\" = / ] && echo 'ty 1.0.0'\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(Known::Ty.version(&path).as_deref(), Some("1.0.0"));
}

#[test]
fn programs_are_found_where_tools_are_installed_not_in_projects() {
    use std::os::unix::fs::symlink;
    let found = ["dv-test-own", "dv-test-linked", "dv-test-managed", "dv-test-inherited"];
    if std::env::var_os("DV_TEST_PATH").is_some() {
        assert_eq!(executable("dv-test-project"), None);
        for name in found {
            assert!(executable(name).is_some(), "{name}");
        }
        return;
    }
    let sandbox = Sandbox::new();
    // Dotfiles kept in Git, and a version manager that is a clone: like Homebrew's own directory.
    let home = sandbox.init("user");
    let (project, manager) = (sandbox.init("user/project").join("bin"), sandbox.init("user/.manager").join("bin"));
    let (own, inherited) = (home.join(".local/bin"), home.join("bin"));
    for dir in [&project, &manager, &own, &inherited] {
        std::fs::create_dir_all(dir).unwrap();
    }
    symlink("/bin/sh", project.join("dv-test-project")).unwrap();
    symlink("/bin/sh", own.join(found[0])).unwrap();
    symlink(project.join("dv-test-project"), own.join(found[1])).unwrap();
    symlink("/bin/sh", manager.join(found[2])).unwrap();
    symlink("/bin/sh", inherited.join(found[3])).unwrap();
    let path = std::env::join_paths([&project, &manager, &inherited]).unwrap();
    assert!(std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "lsp::tests::programs_are_found_where_tools_are_installed_not_in_projects"])
        .env("DV_TEST_PATH", "1").env("HOME", home).env("PATH", path).status().unwrap().success());
}

#[test]
fn a_lone_carriage_return_is_not_a_server_line() {
    let mut f = Fake::new("fake", "utf-8", &[("a.py", "# hi\rother()\nwanted()\n")]);
    f.answers(json!({"textDocument/definition": null}));
    assert_eq!(f.ask("a.py", "‸wanted", Action::Definition).unwrap().note, Some(Note::Because("Unusual line ends".into())));
    assert!(!f.sandbox.join("log").exists());
    write(&f.root, "b.py", b"wanted()\n");
    let there = json!({"uri": f.uri("a.py"), "range": range(2, 0, 6)});
    f.answers(json!({"textDocument/definition": there, "textDocument/references": [there]}));
    let found = f.ask("b.py", "‸wanted", Action::References).unwrap();
    assert!(found.definitions.is_empty() && found.references.is_empty(), "{found:?}");
    assert_eq!(found.note, Some(Note::Because("Unusual line ends".into())));
}

/// What runs is the process's: tests that start or stop some of it do so one at a time.
static RUNS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn one_server_ends_and_starts_again_by_itself() {
    use std::time::{Duration, Instant};
    let _alone = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let server = |language: &str| {
        let mut f = Fake::new("rust-analyzer", "utf-8", &[("a.py", "a\n")]);
        f.answers(json!({"textDocument/definition": null}));
        f.lsp.server.language = language.into();
        f
    };
    let (one, other) = (server("one"), server("other"));
    let backend = |f: &Fake| crate::Backend::Local(f.lsp.server.clone());
    let req = |f: &Fake| ask(&f.root, None, "a.py", "a\n", "‸a", Action::Definition);
    let runs = |language: &str| crate::running().into_iter().find(|r| r.language.as_deref() == Some(language));
    for f in [&one, &other] {
        crate::query(backend(f), req(f)).unwrap();
    }
    let running = runs("one").unwrap();
    assert_eq!(running.root, one.root.canonicalize().unwrap());
    assert!(running.memory > 1 << 20, "{running:?}");
    assert_eq!(running.busy.as_deref(), Some("Indexing 43%"));

    // Started again, it reads the project without being asked anything.
    crate::restart(Some("one"));
    let until = Instant::now() + Duration::from_secs(10);
    while one.told("quiescent").len() < 2 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((one.told("initialize").len(), one.told("textDocument/definition").len()), (2, 1));

    let before = crate::Generation::current();
    crate::cancel_one(Some("one"))();
    assert!(runs("one").is_none() && runs("other").is_some());
    assert!(before.query(backend(&one), req(&one)).is_err(), "asked before it ended");
    before.query(backend(&other), req(&other)).unwrap();
    assert_eq!(other.told("initialize").len(), 1, "it went on");
    crate::restart(Some("one"));
    assert!(runs("one").is_none(), "one that doesn't run isn't started");
    crate::query(backend(&one), req(&one)).unwrap();
    crate::stop();
    assert!(crate::running().is_empty());
}

#[test]
fn stop_ends_the_group_and_queued_lookups() {
    use std::time::{Duration, Instant};
    use std::thread;
    let _alone = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fake::new("fake", "utf-8", &[("a.py", "a\n"), ("b.py", "b\n")]);
    f.answers(json!({"textDocument/definition": null, "slow": true}));
    let start = |file, text: &str, name| {
        let backend = crate::Backend::Local(f.lsp.server.clone());
        let req = ask(&f.root, None, file, text, name, Action::Definition);
        thread::spawn(move || crate::query(backend, req))
    };
    let first = start("a.py", "a\n", "‸a");
    let until = Instant::now() + Duration::from_secs(10);
    let helper = loop {
        if let Some(pid) = std::fs::read_to_string(f.sandbox.join("log.pid")).ok().and_then(|s| s.parse::<i32>().ok()) {
            break pid;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    };
    let generation = crate::Generation::current();
    let backend = crate::Backend::Local(f.lsp.server.clone());
    let req = ask(&f.root, None, "b.py", "b\n", "‸b", Action::Definition);
    let second = crate::worker::enqueue(generation, backend.clone(), req.clone()).unwrap();
    let at = Instant::now();
    crate::stop();
    let (a, b) = (first.join().unwrap(), second.recv_timeout(Duration::from_secs(1)).unwrap());
    assert!(a.is_err() && b.is_err() && at.elapsed() < Duration::from_secs(1));
    assert!(generation.query(backend, req).is_err(), "scheduled before stop, started after");
    assert_eq!(f.told("textDocument/definition").len(), 1);
    while unsafe { libc::kill(helper, 0) } == 0 {
        assert!(at.elapsed() < Duration::from_secs(1), "server helper still running");
        thread::sleep(Duration::from_millis(5));
    }
    f.answers(json!({"textDocument/definition": null}));
    assert!(start("a.py", "a\n", "‸a").join().unwrap().is_ok());
    crate::stop();
}

/// While names are pointed at, each is asked about in place of the one before.
#[test]
fn a_list_that_was_asked_for_is_waited_for_while_names_are_looked_up() {
    let _alone = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fake::new("fake", "utf-8", &[("a.py", "a\nb\nc\nd\n")]);
    f.answers(json!({"textDocument/definition": null, "textDocument/references": [{"uri": f.uri("a.py"), "range": range(1, 0, 1)}], "slow": true}));
    let backend = Backend::Local(f.lsp.server.clone());
    let ask = |name: &str, action| crate::worker::enqueue(crate::Generation::current(), backend.clone(), ask(&f.root, None, "a.py", "a\nb\nc\nd\n", name, action)).unwrap();
    let first = ask("‸a", Action::Definition);
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !f.sandbox.join("log.pid").exists() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    f.answers(json!({"textDocument/definition": null, "textDocument/references": [{"uri": f.uri("a.py"), "range": range(1, 0, 1)}]}));
    let (passed, list, last) = (ask("‸b", Action::Definition), ask("‸c", Action::References), ask("‸d", Action::Definition));
    let answer = |r: std::sync::mpsc::Receiver<anyhow::Result<Results>>| r.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(answer(first).is_ok() && answer(passed).is_err() && answer(last).is_ok());
    assert_eq!(answer(list).unwrap().references.len(), 1);
    crate::stop();
}

/// The real ones, where `DV_SERVERS` has them (as [`Known::install`] puts them):
/// `DV_SERVERS=… cargo test -p dv-navigation real -- --ignored`.
fn real(known: Known, files: &[(&str, &str)]) -> Option<(Sandbox, PathBuf, Lsp)> {
    let dir = PathBuf::from(std::env::var_os("DV_SERVERS").expect("DV_SERVERS"));
    let command = known.installed(&dir)?.0;
    let sandbox = Sandbox::new();
    let root = sandbox.init("repo");
    for (path, text) in files {
        write(&root, path, text.as_bytes());
    }
    let lsp = Lsp::new(known.server(&command, &sandbox.join("cache")), None);
    Some((sandbox, root, lsp))
}

fn look(lsp: &mut Lsp, root: &Path, path: &str, line: &str) -> Results {
    let text = std::fs::read_to_string(root.join(path)).unwrap();
    lsp.query(&ask(root, None, path, &text, line, Action::References)).unwrap()
}

#[test]
#[ignore = "needs ty"]
fn real_python() {
    let (_s, root, mut lsp) = real(Known::Ty, &[
        ("svc/pyproject.toml", "[project]\nname = 'svc'\nversion = '1'\n"),
        ("svc/jobs.py", "class Job:\n    def run(self): ...\n\nclass Timer:\n    def run(self): ...\n"),
        ("svc/main.py", "from jobs import Job, Timer\nimport os\n\njob = Job()\njob.run()\nTimer().run()\nos.getcwd()\n"),
    ])
    .unwrap();
    let r = look(&mut lsp, &root, "svc/main.py", "job.‸run()");
    assert_eq!((places(&r.definitions), places(&r.references)), (vec!["svc/jobs.py:2 run".into()], vec!["svc/main.py:5 run".to_owned()]));
    let outside = look(&mut lsp, &root, "svc/main.py", "os.‸getcwd()");
    assert!(outside.definitions.is_empty(), "{outside:?}");
    assert!(outside.note.is_some_and(|n| matches!(n, Note::Outside(_))));
    // Another file, changed behind its back.
    write(&root, "svc/jobs.py", b"\n\nclass Job:\n    def run(self): ...\n");
    let r = look(&mut lsp, &root, "svc/main.py", "job.‸run()");
    assert_eq!(places(&r.definitions), ["svc/jobs.py:4 run"]);
    assert_eq!(git(&root, &["status", "--short", "-uall"]), "?? svc/jobs.py\n?? svc/main.py\n?? svc/pyproject.toml");
}

#[test]
#[ignore = "needs rust-analyzer"]
fn real_rust() {
    let (_s, root, mut lsp) = real(Known::RustAnalyzer, &[
        ("tool/Cargo.toml", "[package]\nname = \"tool\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[features]\nslow = []\n"),
        ("tool/Cargo.lock", "version = 4\n\n[[package]]\nname = \"tool\"\nversion = \"0.1.0\"\n"),
        ("tool/src/jobs.rs", "pub struct Job;\nimpl Job { pub fn run(&self) {} }\npub struct Timer;\nimpl Timer { pub fn run(&self) {} }\n"),
        ("tool/src/main.rs", "mod jobs;\nfn main() {\n    let job = jobs::Job;\n    job.run();\n    jobs::Timer.run();\n    String::new();\n}\n#[cfg(all(test, feature = \"slow\"))]\nmod slow {\n    fn wait() {}\n    fn all() { wait() }\n}\n"),
    ])
    .unwrap();
    let r = look(&mut lsp, &root, "tool/src/main.rs", "job.‸run()");
    assert_eq!((places(&r.definitions), places(&r.references)), (vec!["tool/src/jobs.rs:2 run".into()], vec!["tool/src/main.rs:4 run".to_owned()]));
    let outside = look(&mut lsp, &root, "tool/src/main.rs", "‸String::new");
    assert_eq!(outside.note, Some(Note::Outside("alloc".into())));
    let slow = look(&mut lsp, &root, "tool/src/main.rs", "fn all() { ‸wait()");
    assert_eq!(places(&slow.definitions), ["tool/src/main.rs:10 wait"], "what is built only with a feature");
    write(&root, "tool/src/jobs.rs", b"\n\npub struct Job;\nimpl Job { pub fn run(&self) {} }\npub struct Timer;\nimpl Timer { pub fn run(&self) {} }\n");
    let r = look(&mut lsp, &root, "tool/src/main.rs", "job.‸run()");
    assert_eq!(places(&r.definitions), ["tool/src/jobs.rs:4 run"]);
    assert_eq!(git(&root, &["status", "--short", "-uall"]).lines().count(), 4, "nothing was written into the repository");
}

#[test]
#[ignore = "needs gopls"]
fn real_go() {
    let (_s, root, mut lsp) = real(Known::Gopls, &[
        ("svc/go.mod", "module example.com/svc\n\ngo 1.19\n"),
        ("svc/jobs/jobs.go", "package jobs\n\ntype Job struct{}\n\nfunc (Job) Run() {}\n\ntype Timer struct{}\n\nfunc (Timer) Run() {}\n"),
        ("svc/main.go", "package main\n\nimport (\n\t\"fmt\"\n\n\t\"example.com/svc/jobs\"\n)\n\nfunc main() {\n\tjob := jobs.Job{}\n\tjob.Run()\n\tjobs.Timer{}.Run()\n\tfmt.Println()\n}\n"),
    ])
    .unwrap();
    let r = look(&mut lsp, &root, "svc/main.go", "job.‸Run()");
    assert_eq!((places(&r.definitions), places(&r.references)), (vec!["svc/jobs/jobs.go:5 Run".into()], vec!["svc/main.go:11 Run".to_owned()]));
    let outside = look(&mut lsp, &root, "svc/main.go", "fmt.‸Println()");
    assert!(outside.note.is_some_and(|n| matches!(n, Note::Outside(_))));
    write(&root, "svc/jobs/jobs.go", b"package jobs\n\n\n\ntype Job struct{}\n\nfunc (Job) Run() {}\n\ntype Timer struct{}\n\nfunc (Timer) Run() {}\n");
    let r = look(&mut lsp, &root, "svc/main.go", "job.‸Run()");
    assert_eq!(places(&r.definitions), ["svc/jobs/jobs.go:7 Run"]);
    assert_eq!(git(&root, &["status", "--short", "-uall"]).lines().count(), 3, "nothing was written into the repository");
}

/// One of [`servers::OFFERS`], where it is installed.
fn offered(name: &str, files: &[(&str, &str)]) -> (Sandbox, PathBuf, Lsp) {
    let sandbox = Sandbox::new();
    let root = sandbox.init("repo");
    for (path, text) in files {
        write(&root, path, text.as_bytes());
    }
    let offer = crate::servers::OFFERS.into_iter().find(|o| o.name == name).unwrap();
    let lsp = Lsp::new(offer.server(&sandbox.join("cache")), None);
    (sandbox, root, lsp)
}

#[test]
#[ignore = "needs sourcekit-lsp"]
fn real_swift() {
    let job = "public struct Job {\n    public init() {}\n    public func run() {}\n}\npublic struct Timer {\n    public init() {}\n    public func run() {}\n}\n";
    let package = "// swift-tools-version:5.9\nimport PackageDescription\nlet package = Package(name: \"Tool\", targets: [.target(name: \"Jobs\"), .executableTarget(name: \"Tool\", dependencies: [\"Jobs\"])])\n";
    let (_s, root, mut lsp) = offered("sourcekit-lsp", &[
        ("Package.swift", package),
        ("Sources/Jobs/Job.swift", job),
        ("Sources/Jobs/Other.swift", "func other() { Job().run() }\n"),
        ("Sources/Tool/main.swift", "import Jobs\nlet job = Job()\njob.run()\nTimer().run()\n"),
    ]);
    let r = look(&mut lsp, &root, "Sources/Tool/main.swift", "job.‸run()");
    assert_eq!((places(&r.definitions), places(&r.references)), (vec!["Sources/Jobs/Job.swift:3 run".into()], vec!["Sources/Jobs/Other.swift:1 run".to_owned(), "Sources/Tool/main.swift:3 run".into()]));
    write(&root, "Sources/Jobs/Job.swift", format!("\n\n{job}").as_bytes());
    write(&root, "Sources/Jobs/Third.swift", b"func third() { Job().run() }\n");
    let r = look(&mut lsp, &root, "Sources/Tool/main.swift", "job.‸run()");
    assert_eq!((places(&r.definitions), r.references.len()), (vec!["Sources/Jobs/Job.swift:5 run".into()], 3));
    assert_eq!(git(&root, &["status", "--short", "-uall"]).lines().count(), 5, "nothing was written into the repository");

    let (_s, root, mut lsp) = offered("sourcekit-lsp", &[("main.swift", "func f() {}\nfunc g() { f() }\n")]);
    let r = look(&mut lsp, &root, "main.swift", "func g() { ‸f() }");
    assert!(r.definitions.is_empty() && r.references.is_empty());
    assert_eq!(r.note, Some(Note::Because("Needs Package.swift or buildServer.json".into())));
}

#[test]
#[ignore = "needs lua-language-server"]
fn real_lua() {
    let (_s, root, mut lsp) = offered("lua-language-server", &[
        ("job.lua", "local Job = {}\nfunction Job.run() end\nreturn Job\n"),
        ("timer.lua", "local Timer = {}\nfunction Timer.run() end\nreturn Timer\n"),
        ("other.lua", "local Job = require('job')\nJob.run()\n"),
        ("main.lua", "local job = require('job')\nlocal timer = require('timer')\njob.run()\ntimer.run()\n"),
    ]);
    let r = look(&mut lsp, &root, "main.lua", "job.‸run()");
    assert_eq!((places(&r.definitions), places(&r.references)), (vec!["job.lua:2 run".into()], vec!["main.lua:3 run".to_owned(), "other.lua:2 run".into()]));
    write(&root, "job.lua", b"\n\nlocal Job = {}\nfunction Job.run() end\nreturn Job\n");
    write(&root, "third.lua", b"local Job = require('job')\nJob.run()\n");
    let r = look(&mut lsp, &root, "main.lua", "job.‸run()");
    assert_eq!((places(&r.definitions), r.references.len()), (vec!["job.lua:4 run".into()], 3));
    assert_eq!(git(&root, &["status", "--short", "-uall"]).lines().count(), 5, "nothing was written into the repository");
    // More of them than it reads unless it is told to, and one larger.
    for i in 0..6000 {
        write(&root, &format!("many/m{i}.lua"), b"local Job = require('job')\nJob.run()\n");
    }
    write(&root, "large.lua", format!("local Job = require('job')\nJob.run()\n{}", "-- filler\n".repeat(60_000)).as_bytes());
    let r = look(&mut lsp, &root, "main.lua", "job.‸run()");
    assert_eq!((places(&r.definitions), r.references.len(), r.more), (vec!["job.lua:4 run".into()], crate::LIMIT, true));
    let r = look(&mut lsp, &root, "large.lua", "Job.‸run()");
    assert_eq!(places(&r.definitions), ["job.lua:4 run"]);
}

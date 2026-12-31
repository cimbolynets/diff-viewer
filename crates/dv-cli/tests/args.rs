mod common;
use common::*;
use dv_cli::args::{Name, self, Command, CompareOpts, DiffArgs, FilesArgs, InfoArgs, OpenArgs, ParseError, SearchArgs};
use dv_cli::request::Compare;
use dv_cli::{Env, OpenRequest, Outcome};
use dv_core::compare::{Preset, Subject};
use std::path::{Path, PathBuf};

fn term() -> Env {
    env(Path::new("/somewhere"))
}

fn parse_in(env: &Env, a: &[&str]) -> Result<Command, ParseError> {
    args::parse(os(a), env)
}

fn parse(a: &[&str]) -> Command {
    parse_in(&term(), a).unwrap_or_else(|e| panic!("dv {a:?}: {e:?}"))
}

/// Asserts `a` is a usage error mentioning `msg`.
fn usage(a: &[&str], msg: &str) {
    match parse_in(&term(), a) {
        Err(ParseError { message, usage: Some(_) }) => assert!(message.contains(msg), "dv {a:?}: {message:?}"),
        other => panic!("dv {a:?}: expected a usage error, got {other:?}"),
    }
}

fn open(path: Option<&str>) -> OpenArgs {
    OpenArgs { path: path.map(PathBuf::from), ..Default::default() }
}

#[test]
fn bare_dv_opens_the_current_directory_from_a_terminal() {
    assert_eq!(parse(&[]), Command::Open(open(None)));
}

#[test]
fn bare_dv_from_finder_becomes_the_app() {
    let finder = Env { stdin_is_terminal: false, started_by_desktop: true, ..term() };
    assert_eq!(parse_in(&finder, &[]).unwrap(), Command::Gui(OpenRequest::default()));
    // Older macOS passes a process serial number.
    assert_eq!(parse_in(&finder, &["-psn_0_1234567"]).unwrap(), Command::Gui(OpenRequest::default()));
    // An agent (stdin not a terminal, not started by launchd) is never turned into the app.
    let agent = Env { stdin_is_terminal: false, ..term() };
    assert_eq!(parse_in(&agent, &[]).unwrap(), Command::Open(open(None)));
}

#[test]
fn a_process_number_is_ignored_only_where_finder_puts_it() {
    assert_eq!(parse(&["-psn_0_99", "repo"]), Command::Open(open(Some("repo"))));
    usage(&["info", "-psn_0_99"], "-psn_0_99");
    assert_eq!(
        parse(&["search", "--", "-psn_0_99"]),
        Command::Search(SearchArgs { query: "-psn_0_99".into(), ..Default::default() })
    );
}

#[test]
fn gui_request_from_the_environment() {
    let req = OpenRequest {
        path: Some("/r".into()),
        compare: Compare::Preset { preset: Preset::Upstream, direct: true, wip: false, swapped: false },
        file: Some("a b.rs".into()),
        line: Some(7),
        ..Default::default()
    };
    let e = Env { gui_request: Some(serde_json::to_string(&req).unwrap().into()), ..term() };
    assert_eq!(parse_in(&e, &[]).unwrap(), Command::Gui(req));
    // Only a bare process started by `dv` uses it; commands still run.
    assert_eq!(parse_in(&e, &["files"]).unwrap(), Command::Files(FilesArgs::default()));
    let bad = Env { gui_request: Some("{nope".into()), ..term() };
    let err = parse_in(&bad, &[]).unwrap_err();
    assert_eq!(err.usage, None);
    assert!(err.message.contains("DV_GUI_REQUEST"), "{err:?}");
}

#[test]
fn open_forms() {
    assert_eq!(parse(&["repo"]), Command::Open(open(Some("repo"))));
    assert_eq!(parse(&["open"]), Command::Open(open(None)));
    assert_eq!(
        parse(&["open", "repo", "--file", "src/a b.rs", "--line", "12", "--new-tab"]),
        Command::Open(OpenArgs {
            path: Some("repo".into()),
            file: Some("src/a b.rs".into()),
            line: Some(12),
            new_tab: true,
            ..Default::default()
        })
    );
    assert_eq!(
        parse(&["--foreground", "repo", "--preset=upstream", "--branch", "feat/x"]),
        Command::Open(OpenArgs {
            path: Some("repo".into()),
            compare: CompareOpts {
                preset: Some(Preset::Upstream),
                branch: Some("feat/x".into()),
                ..Default::default()
            },
            foreground: true,
            ..Default::default()
        })
    );
    // Options without a path, and `--foreground` after the command.
    assert_eq!(
        parse(&["--wip"]),
        Command::Open(OpenArgs { compare: CompareOpts { wip: true, ..Default::default() }, ..Default::default() })
    );
    assert_eq!(parse(&["open", "--foreground"]), Command::Open(OpenArgs { foreground: true, ..Default::default() }));
    // `./info` is a path, `info` the command.
    assert_eq!(parse(&["./info"]), Command::Open(open(Some("./info"))));
}

#[test]
fn query_forms() {
    assert_eq!(
        parse(&["info", "repo", "--branch", "feat", "--json"]),
        Command::Info(InfoArgs { path: Some("repo".into()), branch: Some("feat".into()), json: true })
    );
    assert_eq!(
        parse(&["files", "--preset", "local-base", "--direct", "--swap"]),
        Command::Files(FilesArgs {
            compare: CompareOpts { preset: Some(Preset::LocalBase), direct: true, swap: true, ..Default::default() },
            ..Default::default()
        })
    );
    assert_eq!(
        parse(&["files", "--base", "origin/main", "--target=feat", "r"]),
        Command::Files(FilesArgs {
            path: Some("r".into()),
            compare: CompareOpts {
                base: Some("origin/main".into()),
                target: Some("feat".into()),
                ..Default::default()
            },
            json: false,
        })
    );
    assert_eq!(
        parse(&["diff", "--file", "a.rs", "--json", "--file=dir/b c.rs", "--base", "main", "--worktree"]),
        Command::Diff(DiffArgs {
            compare: CompareOpts { base: Some("main".into()), worktree: true, ..Default::default() },
            files: vec!["a.rs".into(), "dir/b c.rs".into()],
            json: true,
            ..Default::default()
        })
    );
    assert_eq!(
        parse(&["search", "fn main", "repo", "--regex", "--case-sensitive", "--wip"]),
        Command::Search(SearchArgs {
            query: "fn main".into(),
            path: Some("repo".into()),
            compare: CompareOpts { wip: true, ..Default::default() },
            regex: true,
            case_sensitive: true,
            json: false,
        })
    );
    // `--` ends options: a query starting with a dash.
    assert_eq!(
        parse(&["search", "--json", "--", "-x", "--y"]),
        Command::Search(SearchArgs { query: "-x".into(), path: Some("--y".into()), json: true, ..Default::default() })
    );
    // A value that starts with a dash is still the option's value.
    assert_eq!(
        parse(&["diff", "--file", "-odd"]),
        Command::Diff(DiffArgs { files: vec!["-odd".into()], ..Default::default() })
    );
}

#[test]
fn help_and_version() {
    for a in [&["help"][..], &["-h"], &["--help"]] {
        assert_eq!(parse(a), Command::Help(None), "{a:?}");
    }
    for a in [&["files", "--help"][..], &["help", "files"], &["files", "--json", "-h"]] {
        assert_eq!(parse(a), Command::Help(Some(Name::Files)), "{a:?}");
    }
    assert_eq!(parse(&["agents", "add", "--help"]), Command::Help(Some(Name::Agents)));
    assert_eq!(parse(&[".", "--help"]), Command::Help(Some(Name::Open)));
    assert_eq!(fails(&term(), &["help", "me"], 1), "dv: no command me (see dv help)\n");
    assert_eq!(parse(&["--version"]), Command::Version);
    assert_eq!(parse(&["-V"]), Command::Version);
}

const COMMANDS: [&str; 12] = ["open", "info", "files", "diff", "search", "log", "comments", "comment", "reply", "resolve", "agents", "update"];

#[test]
fn a_commands_help_has_its_flags_and_no_others() {
    let all = ok(&term(), &["help"]);
    let pages = COMMANDS.map(|c| {
        assert!(all.contains(&format!("\n  {c} ")), "dv help lacks {c}");
        let page = ok(&term(), &[c, "--help"]);
        assert!(page.starts_with(&format!("Usage: dv {c} ")) && page.contains("\nExamples:\n  dv"), "{page}");
        assert!(page.lines().all(|l| l == l.trim_end() && l.chars().count() <= 130), "{page}");
        assert_eq!(ok(&term(), &["help", c]), page);
        page
    });
    let flags = |page: &str| -> Vec<String> {
        page.lines().filter_map(|l| l.trim_start().split(' ').next()).filter(|w| w.starts_with("--")).map(|w| w.split('=').next().unwrap().to_owned()).collect()
    };
    let known: std::collections::BTreeSet<String> = pages.iter().flat_map(|p| flags(p)).collect();
    assert!(known.contains("--worktree") && known.contains("--avatar") && known.contains("--all"));
    for (c, page) in COMMANDS.iter().zip(&pages) {
        for flag in &known {
            let taken = !matches!(parse_in(&term(), &[c, flag]), Err(e) if e.message.starts_with("unknown option") || e.message.starts_with("--foreground only"));
            assert_eq!(taken, flags(page).contains(flag), "dv {c} {flag}");
        }
    }
}

/// Every example can be called as it is.
#[test]
fn the_examples_are_right() {
    for c in COMMANDS {
        let page = ok(&term(), &[c, "--help"]);
        for line in page.split("Examples:\n").nth(1).unwrap().lines() {
            let mut words = Vec::new();
            // As a shell splits it, up to the two spaces before what it does.
            let mut rest = line.trim();
            while !rest.is_empty() && !rest.starts_with(' ') {
                let (word, after) = match rest.strip_prefix('\'') {
                    Some(quoted) => quoted.split_once('\'').unwrap(),
                    None => rest.split_once(' ').map_or((rest, ""), |(w, _)| (w, &rest[w.len()..])),
                };
                words.push(word);
                rest = after.strip_prefix(' ').unwrap_or(after);
            }
            assert_eq!(words.remove(0), "dv");
            let parsed = parse_in(&term(), &words).unwrap_or_else(|e| panic!("{line}: {e:?}"));
            assert!(!matches!(parsed, Command::Help(_)), "{line}");
        }
    }
}

/// So that what is copied from it is about the app it is of.
#[test]
fn a_program_with_another_name_says_that_everywhere() {
    let env = Env { command: "dv-alpha", ..term() };
    let named = |text: &str| {
        let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').filter(|w| w.starts_with("dv"));
        let words: Vec<&str> = words.collect();
        assert!(!words.is_empty() && words.iter().all(|w| *w == "dv-alpha"), "{words:?} in {text}");
    };
    named(&ok(&env, &["help"]));
    named(&ok(&env, &["--version"]));
    for c in COMMANDS {
        named(&ok(&env, &[c, "--help"]));
    }
    named(&fails(&env, &["help", "me"], 1));
    named(&fails(&env, &["files", "--bogus"], 2));
    let page = ok(&env, &["comments", "--help"]);
    assert!(page.contains("\n  dv-alpha comments 7      One in full, open or resolved\n"), "{page}");
}

#[test]
fn usage_errors() {
    usage(&["files", "--bogus"], "--bogus");
    usage(&["files", "-x"], "-x");
    usage(&["search"], "QUERY");
    usage(&["search", ""], "QUERY");
    usage(&["files", "a", "b"], "b");
    usage(&["open", "a", "b"], "b");
    usage(&["files", "--preset"], "--preset");
    usage(&["files", "--preset", "nope"], "nope");
    usage(&["files", "--preset", "custom"], "custom");
    usage(&["files", "--json=yes"], "--json");
    usage(&["files", "--preset", "upstream", "--preset", "local-base"], "--preset");
    usage(&["open", "--line", "3"], "--line");
    usage(&["open", "--file", "a", "--line", "0"], "--line");
    usage(&["open", "--file", "a", "--line", "x"], "--line");
    usage(&["files", "--preset", "upstream", "--base", "main"], "--preset");
    usage(&["files", "--target", "feat"], "--target");
    usage(&["files", "--worktree"], "--worktree");
    usage(&["files", "--base", "main", "--target", "x", "--worktree"], "--worktree");
    usage(&["files", "--base", "main", "--wip"], "--wip");
    usage(&["files", "--base", "main", "--swap"], "--swap");
    usage(&["files", "--wip", "--swap"], "--swap");
    usage(&["files", "--base", ""], "--base");
    usage(&["files", "--file", "a"], "--file");
    usage(&["info", "--preset", "upstream"], "--preset");
    usage(&["info", "--base", "main"], "--base");
    usage(&["--foreground", "files"], "--foreground");
    usage(&["files", "--foreground"], "--foreground");
    usage(&["search", "x", "--new-tab"], "--new-tab");
    usage(&["update", "1.0"], "1.0");
    usage(&["update", "--base", "main"], "--base");
}

#[test]
fn usage_errors_exit_2_with_the_usage_line() {
    let r = run(&term(), &["files", "--bogus"]);
    assert_eq!(r.outcome, Outcome::Exit(2));
    assert!(r.out.is_empty());
    assert!(r.err.starts_with("dv: "), "{}", r.err);
    assert!(r.err.contains("\nusage: dv files [...flags] [PATH]\ndv files --help says more\n"), "{}", r.err);
    let bad = Env { gui_request: Some("[".into()), ..term() };
    let r = run(&bad, &[]);
    assert_eq!(r.outcome, Outcome::Exit(1));
    assert!(!r.err.contains("usage:"), "{}", r.err);
}

#[test]
fn help_and_version_print_to_stdout() {
    assert!(ok(&term(), &["help"]).starts_with("dv is a read-only git diff viewer."));
    assert_eq!(ok(&term(), &["--version"]), format!("dv {}\n", env!("CARGO_PKG_VERSION")));
}

fn subject(branch: &str, available: &[Preset]) -> Subject {
    Subject {
        branch: branch.into(),
        detached: false,
        checked_out: true,
        base: "main".into(),
        remote: "origin".into(),
        upstream: None,
        revs: dv_core::compare::Revs::short(branch, "main", "origin"),
        available: available.to_vec(),
        has: Default::default(),
    }
}

#[test]
fn compare_options_to_a_comparison() {
    let s = subject("feat", &Preset::ALL);
    let c = |o: CompareOpts| o.compare(&s);
    assert_eq!(c(CompareOpts::default()), Compare::Default);
    // `--branch` alone keeps the subject's default.
    assert_eq!(c(CompareOpts { branch: Some("x".into()), ..Default::default() }), Compare::Default);
    assert_eq!(
        c(CompareOpts { preset: Some(Preset::Upstream), ..Default::default() }),
        Compare::Preset { preset: Preset::Upstream, direct: false, wip: false, swapped: false }
    );
    // Mode flags alone apply to the default preset.
    assert_eq!(
        c(CompareOpts { direct: true, wip: true, ..Default::default() }),
        Compare::Preset { preset: Preset::RemoteBase, direct: true, wip: true, swapped: false }
    );
    assert_eq!(
        c(CompareOpts { swap: true, ..Default::default() }),
        Compare::Preset { preset: Preset::RemoteBase, direct: false, wip: false, swapped: true }
    );
    // `--base` alone targets the branch.
    assert_eq!(
        c(CompareOpts { base: Some("v1".into()), ..Default::default() }),
        Compare::Range { base: "v1".into(), target: Some("feat".into()), direct: false }
    );
    assert_eq!(
        c(CompareOpts { base: Some("v1".into()), target: Some("v2".into()), direct: true, ..Default::default() }),
        Compare::Range { base: "v1".into(), target: Some("v2".into()), direct: true }
    );
    assert_eq!(
        c(CompareOpts { base: Some("v1".into()), worktree: true, ..Default::default() }),
        Compare::Range { base: "v1".into(), target: None, direct: false }
    );
}

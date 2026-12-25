//! `dv comments`, `dv comment`, `dv reply`, `dv resolve`.

mod common;

use common::*;
use dv_cli::args::{self, AgentsArgs, AnswerArgs, Command, CommentArgs, CommentsArgs, CompareOpts};
use dv_cli::ipc::{self, Request};
use dv_cli::{Env, Outcome};
use dv_core::comments::{NewThread, Side, Store};
use dv_core::git::Repo;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const FILE: &str = "import { Money } from './money';\n\nexport function applyDiscount(total, discount) {\n  return scale(total, 1 - discount.percent / 100);\n}\n";

/// `shop` on branch `discount-codes`, with two comments: #1 on line 4 of `discount.ts`, #2 on
/// lines 3 to 5.
fn shop(sb: &Sandbox) -> (PathBuf, Env) {
    let r = sb.init("shop");
    write(&r, "README", b"shop\n");
    commit_all(&r, "init", 1_700_000_000);
    git(&r, &["checkout", "-q", "-b", "discount-codes"]);
    write(&r, "src/discount.ts", FILE.as_bytes());
    commit_all(&r, "discounts", 1_700_000_100);
    let env = env(&r);
    comment(&env, 4, 4, "A percent over 100 makes the total negative.\nCap it here.");
    comment(&env, 3, 5, "Add a test");
    (r, env)
}

fn comment(env: &Env, start: u32, end: u32, text: &str) {
    let store = Store::open(&env.state_dir, &Repo::new(&env.cwd)).unwrap();
    let commit = git(&env.cwd, &["rev-parse", "HEAD"]);
    let content = std::fs::read(env.cwd.join("src/discount.ts")).unwrap();
    let branch = git(&env.cwd, &["branch", "--show-current"]);
    let new = NewThread { branch: &branch, commit: &commit, uncommitted: false, path: "src/discount.ts", side: Side::New, start, end, text, content: &content };
    store.add(&new).unwrap();
}

fn head(r: &Path) -> String {
    git(r, &["rev-parse", "--short=7", "HEAD"])
}

#[test]
fn open_comments_come_with_their_code() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    let sha = head(&r);
    let want = format!(
        "\
2 open on discount-codes

#1  src/discount.ts:4  {sha} · just now
       3  export function applyDiscount(total, discount) {{
  >    4    return scale(total, 1 - discount.percent / 100);
       5  }}
  You: A percent over 100 makes the total negative.
    Cap it here.

#2  src/discount.ts:3-5  {sha} · just now
       2
  >    3  export function applyDiscount(total, discount) {{
  >    4    return scale(total, 1 - discount.percent / 100);
  >    5  }}
  You: Add a test
"
    );
    assert_eq!(ok(&env, &["comments"]), want);
    assert_eq!(ok(&Env { cwd: sb.path.clone(), ..env }, &["comments", "shop/src"]), want, "from elsewhere, by path");
}

#[test]
fn an_agent_answers_and_resolves() {
    let sb = Sandbox::new();
    let (_, mut env) = shop(&sb);
    env.agent = Some("Claude".into());
    assert_eq!(ok(&env, &["reply", "2", "In which file?"]), "Replied to #2\n");
    let out = ok(&env, &["comments"]);
    assert!(out.contains("  You: Add a test\n  Claude: In which file?\n"), "{out}");
    assert_eq!(ok(&env, &["resolve", "#1", "Capped at 100."]), "Resolved #1\n");
    let out = ok(&env, &["comments"]);
    assert!(out.starts_with("1 open, 1 resolved on discount-codes\n\n#2 ") && !out.contains("#1"), "{out}");
    // The resolved ones are listed in brief, after those to do.
    let brief = "\nResolved (dv comments N: one in full)\n#1  src/discount.ts:4  A percent over 100 makes the total negative. Cap it here.\n";
    assert_eq!(ok(&env, &["comments", "--all"]), format!("{out}{brief}"));
    let out = ok(&env, &["comments", "1"]);
    assert!(out.starts_with("#1  src/discount.ts:4  resolved by Claude · just now\n       3  export"), "{out}");
    assert!(out.ends_with("  Claude: Capped at 100.\n"), "{out}");
    ok(&env, &["resolve", "2", "Done", "--as", "Codex"]);
    assert_eq!(ok(&env, &["comments"]), "0 open, 2 resolved on discount-codes\n");
    let j = json(&env, &["comments"]);
    assert_eq!((&j["open"], &j["resolved"], j["comments"].as_array().unwrap().len()), (&0.into(), &2.into(), 0));
    assert_eq!(json(&env, &["comments", "--all"])["comments"][1]["resolved"]["by"], "Codex");
    env.agent = None;
    ok(&env, &["reply", "2", "Really"]);
    assert_eq!(json(&env, &["comments", "--all"])["comments"][1]["messages"][3]["author"], "Agent");
}

/// What an agent has to say goes on the lines it is about. It isn't what the user asked for: other
/// agents see how many there are, and which if they ask, until the user answers one.
#[test]
fn an_agent_leaves_comments_of_its_own() {
    let sb = Sandbox::new();
    let (r, mut env) = shop(&sb);
    env.agent = Some("Codex".into());
    let sha = head(&r);
    assert_eq!(ok(&env, &["comment", "src/discount.ts:3-5", "Rounds twice?"]), "Commented on src/discount.ts:3-5 as #3\n");
    let out = ok(&env, &["comments"]);
    assert!(out.starts_with("2 open on discount-codes · 1 by agents (--agents)\n\n#1 ") && !out.contains("#3"), "{out}");
    let j = json(&env, &["comments"]);
    assert_eq!((&j["open"], &j["agents"], j["comments"].as_array().unwrap().len()), (&2.into(), &1.into(), 2));
    let third = format!(
        "\
#3  src/discount.ts:3-5  {sha} · just now
       2
  >    3  export function applyDiscount(total, discount) {{
  >    4    return scale(total, 1 - discount.percent / 100);
  >    5  }}
  Codex: Rounds twice?
"
    );
    let all = ok(&env, &["comments", "--agents"]);
    assert!(all.starts_with("3 open on discount-codes\n") && all.ends_with(&third), "{all}");
    assert_eq!(ok(&env, &["comments", "3"]), third);
    assert_eq!(json(&env, &["comments", "--agents"])["comments"][2]["messages"][0]["author"], "Codex");
    let j = json(&env, &["comments", "3"]);
    assert_eq!((&j["open"], &j["agents"], j["comments"].as_array().unwrap().len()), (&2.into(), &1.into(), 1), "counted the same by number");
    // Another agent's answer doesn't make it the user's; theirs does.
    ok(&env, &["reply", "3", "It does", "--as", "Claude"]);
    assert!(!ok(&env, &["comments"]).contains("#3"));
    let store = Store::open(&env.state_dir, &Repo::new(&r)).unwrap();
    store.reply(3, None, "Fix it").unwrap();
    let out = ok(&env, &["comments"]);
    assert!(out.starts_with("3 open on discount-codes\n") && out.ends_with("  Codex: Rounds twice?\n  Claude: It does\n  You: Fix it\n"), "{out}");
    // Those done with that the user had no word in aren't counted.
    ok(&env, &["comment", "README:1", "Say more"]);
    ok(&env, &["resolve", "4", "Never mind"]);
    assert_eq!(ok(&env, &["comments"]), out);
    assert!(ok(&env, &["comments", "--all", "--agents"]).starts_with("3 open, 1 resolved on discount-codes\n"));
}

/// Its lines are those of the file on disk, committed or not, of another branch's, or of the base's.
#[test]
fn an_agents_comment_is_on_the_file_it_means() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    let store = Store::open(&env.state_dir, &Repo::new(&r)).unwrap();
    let last = || {
        let t = store.threads().unwrap().pop().unwrap();
        let line = store.saved(&t).unwrap().lines().nth(t.start as usize - 1).unwrap().to_owned();
        (t, line)
    };
    let tip = git(&r, &["rev-parse", "HEAD"]);
    ok(&env, &["comment", "./src/discount.ts:4", "x"]);
    let (t, line) = last();
    assert_eq!((t.path.as_str(), t.branch.as_str(), t.commit.as_str(), t.uncommitted, t.side), ("src/discount.ts", "discount-codes", tip.as_str(), false, Side::New));
    assert!(line.contains("scale"));
    // Changed on disk, and not in git yet.
    write(&r, "src/discount.ts", format!("// Discounts\n{FILE}").as_bytes());
    write(&r, "src/new.ts", b"one\ntwo");
    ok(&env, &["comment", "src/discount.ts:5", "x"]);
    let (t, line) = last();
    assert!(t.uncommitted && t.commit == tip && line.contains("scale"));
    ok(&env, &["comment", "src/new.ts:2", "x"]);
    let (t, line) = last();
    assert!(t.uncommitted && line == "two");
    // As another branch has it, and as the base had it.
    git(&r, &["stash", "-q", "-u"]);
    write(&r, "README", b"discounts\n");
    commit_all(&r, "readme", 1_700_000_200);
    ok(&env, &["comment", "--old", "README:1", "Why not both?"]);
    let (t, line) = last();
    assert_eq!((t.side, line.as_str(), t.commit), (Side::Old, "shop", git(&r, &["rev-parse", "HEAD"])));
    let out = ok(&env, &["comments", &t.id.to_string()]);
    assert!(out.contains("README:1 (old)") && out.contains("  >    1  shop\n"), "{out}");
    git(&r, &["checkout", "-q", "main"]);
    ok(&env, &["comment", "--branch", "discount-codes", "README:1", "x"]);
    let (t, line) = last();
    assert_eq!((t.branch.as_str(), line.as_str(), t.uncommitted), ("discount-codes", "discounts", false));

    std::fs::write(r.join("a.bin"), [0, 1, 2]).unwrap();
    for (args, message) in [
        (&["comment", "src/discount.ts:4", "x"][..], "no file src/discount.ts on main"),
        (&["comment", "src:4", "x"], "no file src on main"),
        (&["comment", "README:2", "x"], "README has 1 line on main"),
        (&["comment", "a.bin:1", "x"], "a.bin is binary"),
        (&["comment", "../README:1", "x"], "not in the repository: ../README"),
        (&["comment", "--old", "--branch=discount-codes", "src/discount.ts:1", "x"], "no file src/discount.ts in main"),
        (&["comment", "--branch=none", "README:1", "x"], "no local branch none"),
        (&["comment", "README:1", "x", "--as", "you"], "that name is the user's"),
    ] {
        assert_eq!(fails(&env, args, 1), format!("dv: {message}\n"), "{args:?}");
    }
}

/// In a folder a path is that folder's or the repository's, whichever there is; one that both have is
/// asked about, and `./` and `../` say.
#[test]
fn an_agents_comment_in_a_folder() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    write(&r, "pkg/README", b"one\ntwo\n");
    write(&r, "pkg/only.ts", b"x\n");
    commit_all(&r, "pkg", 1_700_000_200);
    let store = Store::open(&env.state_dir, &Repo::new(&r)).unwrap();
    let here = Env { cwd: r.join("pkg"), ..env.clone() };
    for (place, path) in [("only.ts:1", "pkg/only.ts"), ("src/discount.ts:4", "src/discount.ts"), ("pkg/README:2", "pkg/README"), ("./README:2", "pkg/README"), ("../README:1", "README"), ("../src/discount.ts:4", "src/discount.ts")] {
        assert!(ok(&here, &["comment", place, "x"]).starts_with(&format!("Commented on {path}:")), "{place}");
        assert_eq!(store.threads().unwrap().pop().unwrap().path, path);
    }
    assert_eq!(fails(&here, &["comment", "README:1", "x"], 1), "dv: README is here and at the top of the repository: write ./README or ../README\n");
    assert_eq!(fails(&here, &["comment", "../../README:1", "x"], 1), "dv: not in the repository: ../../README\n");
    assert_eq!(fails(&here, &["comment", "none:1", "x"], 1), "dv: no file none on discount-codes\n");
    // In other capitals where the disk takes them for the same file.
    if r.join("SRC/Discount.ts").exists() {
        assert_eq!(ok(&env, &["comment", "SRC/Discount.ts:4", "x"]), "Commented on src/discount.ts:4 as #9\n");
        assert!(!store.threads().unwrap().pop().unwrap().uncommitted);
    }
}

/// Saved again without a change, a file is as it was committed; and text that git diffs as text can be
/// commented on.
#[test]
fn an_agents_comment_is_on_what_git_compares() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    let mut late = "line\n".repeat(2000).into_bytes();
    late.push(0);
    write(&r, "late.txt", &late);
    commit_all(&r, "late", 1_700_000_200);
    std::fs::File::open(r.join("src/discount.ts")).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_300)).unwrap();
    ok(&env, &["comment", "src/discount.ts:4", "x"]);
    ok(&env, &["comment", "late.txt:7", "x"]);
    let store = Store::open(&env.state_dir, &Repo::new(&r)).unwrap();
    assert_eq!(store.threads().unwrap()[2..].iter().map(|t| t.uncommitted).collect::<Vec<_>>(), [false, false]);
}

/// Removed lines are numbered as the diff's old side has them: that of the usual comparison, or of the
/// one asked for. The answer says which it was.
#[test]
fn an_agents_comment_on_removed_lines() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let env = env(&c);
    git(&c, &["checkout", "-q", "main"]);
    git(&c, &["reset", "-q", "--hard", "origin/main"]);
    write(&c, "a.txt", b"0\n1\n");
    commit_all(&c, "not pushed", 1_700_000_400);
    write(&c, "a.txt", b"0\n");
    let store = Store::open(&env.state_dir, &Repo::new(&c)).unwrap();
    let line = |n: u32| {
        let t = store.threads().unwrap().into_iter().find(|t| t.id == n).unwrap();
        store.saved(&t).unwrap().lines().nth(t.start as usize - 1).unwrap().to_owned()
    };
    assert_eq!(ok(&env, &["comment", "--old", "--preset=uncommitted", "a.txt:2", "Why?"]), "Commented on a.txt:2 (old, in HEAD) as #1\n");
    assert_eq!(ok(&env, &["comment", "--old", "a.txt:1", "Why?"]), "Commented on a.txt:1 (old, in origin/main) as #2\n");
    assert_eq!((line(1), line(2)), ("1".into(), "1".into()));
    assert_eq!(fails(&env, &["comment", "--old", "a.txt:2", "x"], 1), "dv: a.txt has 1 line in origin/main\n");
    assert_eq!(fails(&env, &["comment", "--old", "--base=none", "a.txt:1", "x"], 1), "dv: unknown revision: none\n");
    // The base went on since the branch left it.
    git(&c, &["checkout", "-q", "-f", "feat"]);
    let left = git(&c, &["rev-parse", "--short=7", "main~2"]);
    assert_eq!(fails(&env, &["comment", "--old", "--base=main", "b.txt:1", "x"], 1), format!("dv: no file b.txt where feat left main ({left})\n"));
    assert_eq!(ok(&env, &["comment", "--old", "--base=main", "a.txt:1", "x"]), format!("Commented on a.txt:1 (old, where feat left main, {left}) as #3\n"));
}

/// Several at once, by number: only those, and nothing about the others.
#[test]
fn comments_are_given_by_number() {
    let sb = Sandbox::new();
    let (_, env) = shop(&sb);
    let both = ok(&env, &["comments"]);
    let (_, both) = both.split_once("\n\n").unwrap();
    assert_eq!(ok(&env, &["comments", "1", "2"]), both);
    let j = json(&env, &["comments", "2"]);
    assert_eq!((j["comments"][0]["id"].as_u64(), j["comments"].as_array().unwrap().len(), j["open"].as_u64()), (Some(2), 1, Some(2)));
    let long = "Say why. ".repeat(20);
    comment(&env, 1, 1, &long);
    ok(&env, &["resolve", "3", "x"]);
    let all = ok(&env, &["comments", "--all"]);
    assert!(all.ends_with(&format!("#3  src/discount.ts:1  {}…\n", long[..80].trim_end())), "{all}");
}

#[test]
fn a_changed_line_shows_what_was_commented_on() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    let sha = head(&r);
    let new = format!("// Discounts\n{}", FILE.replace("discount.percent / 100", "cap(discount.percent) / 100"));
    write(&r, "src/discount.ts", new.as_bytes());
    let out = ok(&env, &["comments"]);
    let want = format!(
        "\
#1  src/discount.ts:5  {sha} · just now · line changed
       4  export function applyDiscount(total, discount) {{
  >    5    return scale(total, 1 - cap(discount.percent) / 100);
       6  }}
  as commented on:
       3  export function applyDiscount(total, discount) {{
  >    4    return scale(total, 1 - discount.percent / 100);
       5  }}
  You: A percent"
    );
    assert!(out.contains(&want), "{out}");
    let j = json(&env, &["comments"]);
    assert_eq!(j["branch"], "discount-codes");
    let c = &j["comments"][0];
    assert_eq!((c["id"].as_u64(), c["start"].as_u64(), c["change"].as_str(), c["resolved"].is_null()), (Some(1), Some(5), Some("line-changed"), true));
    assert_eq!(c["written"]["start"], 4);
    assert_eq!(c["lines"][1]["commented"], true);
    assert_eq!(c["messages"][0]["author"], "user");

    std::fs::remove_file(r.join("src/discount.ts")).unwrap();
    let out = ok(&env, &["comments"]);
    assert!(out.contains(&format!("#1  src/discount.ts:4  {sha} · just now · file removed\n  as commented on:\n")), "{out}");
    assert!(json(&env, &["comments"])["comments"][0]["start"].is_null());
}

#[test]
fn comments_belong_to_their_branch() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    git(&r, &["checkout", "-q", "main"]);
    assert_eq!(ok(&env, &["comments"]), "No comments on main\n");
    assert_eq!(fails(&env, &["comments", "2"], 1), "dv: #2 isn't on main: it is on discount-codes\n");
    let out = ok(&env, &["comments", "--branch", "discount-codes"]);
    assert!(out.starts_with("2 open on discount-codes\n") && out.contains("> "), "{out}");
    assert!(!out.contains("removed"), "read from the branch, not the files on disk: {out}");
    // The branch under a new name still has the commits.
    git(&r, &["checkout", "-q", "-b", "renamed", "discount-codes"]);
    assert!(ok(&env, &["comments"]).starts_with("2 open on renamed\n"));
    // Worktrees share them.
    git(&r, &["worktree", "add", "-q", "../linked", "discount-codes"]);
    let linked = Env { cwd: sb.join("linked"), ..env.clone() };
    assert!(ok(&linked, &["comments"]).starts_with("2 open on discount-codes\n"));
    ok(&linked, &["resolve", "1", "Done"]);
    assert!(ok(&env, &["comments"]).starts_with("1 open, 1 resolved on renamed\n"));
}

#[test]
fn mistakes_are_explained() {
    let sb = Sandbox::new();
    let (_, env) = shop(&sb);
    assert_eq!(fails(&env, &["resolve", "9", "Done"], 1), "dv: no comment #9\n");
    ok(&env, &["resolve", "1", "Done"]);
    assert_eq!(fails(&env, &["resolve", "1", "Done"], 1), "dv: #1 is already resolved\n");
    let usage = |args: &[&str], message: &str| {
        let err = fails(&env, args, 2);
        assert!(err.starts_with(&format!("dv: {message}\nusage: dv ")), "{args:?}: {err}");
    };
    usage(&["resolve", "2"], "missing REASON");
    usage(&["resolve", "2", " "], "REASON is empty");
    usage(&["resolve", "2", "Capped", "at", "100"], "unexpected argument at: quote REASON");
    usage(&["reply"], "missing N, the comment's number");
    usage(&["reply", "two", "x"], "N is a comment's number, not two");
    usage(&["reply", "2"], "missing TEXT");
    usage(&["comments", "--wip"], "unknown option --wip");
    usage(&["comments", "1", "--all"], "--all says which to list: leave it out with N");
    usage(&["comments", "1", "--agents"], "--agents says which to list: leave it out with N");
    usage(&["comment"], "missing WHERE, as src/a.ts:12 or src/a.ts:12-15");
    usage(&["comment", "src/a.ts:4"], "missing TEXT");
    usage(&["comment", "src/a.ts:4", "Cap", "it"], "unexpected argument it: quote TEXT");
    usage(&["comment", "src/a.ts:4-2", "x"], "WHERE goes from the first line to the last: src/a.ts:2-4");
    usage(&["comment", "src/a.ts:4", "x", "--json"], "unknown option --json");
    usage(&["comment", "src/a.ts:4", "x", "--base", "main"], "what is compared only matters with --old");
    for none in ["7", "src/a.ts", ":4", "src/a.ts:", "src/a.ts:0", "src/a.ts:4-", "src/a.ts:x"] {
        usage(&["comment", none, "x"], &format!("WHERE is a file and its lines, as src/a.ts:12 or src/a.ts:12-15, not {none}"));
    }
    assert_eq!(fails(&env, &["comments", "2", "9"], 1), "dv: no comment #9\n");
    let outside = Env { cwd: sb.path.clone(), ..env.clone() };
    assert!(fails(&outside, &["resolve", "2", "x"], 1).starts_with("dv: not a git repository"));
}

#[test]
fn parsing() {
    let parse = |a: &[&str]| args::parse(os(a), &env(Path::new("/x"))).unwrap();
    let all = CommentsArgs { path: Some("repo".into()), branch: Some("b".into()), all: true, json: true, ..Default::default() };
    assert_eq!(parse(&["comments", "repo", "--branch", "b", "--all", "--json"]), Command::Comments(all));
    let some = CommentsArgs { ids: vec![7, 12], path: Some("./7".into()), ..Default::default() };
    assert_eq!(parse(&["comments", "7", "./7", "#12"]), Command::Comments(some));
    let answer = AnswerArgs { id: 7, text: "--done".into(), name: Some("Codex".into()) };
    assert_eq!(parse(&["resolve", "--as=Codex", "7", "--", "--done"]), Command::Resolve(answer.clone()));
    assert_eq!(parse(&["reply", "#7", "--as", "Codex", "--", "--done"]), Command::Reply(answer));
    let comment = CommentArgs { file: "a:b.ts".into(), lines: (3, 5), text: "-x".into(), name: Some("Codex".into()), old: true, compare: CompareOpts { branch: Some("b".into()), ..Default::default() } };
    assert_eq!(parse(&["comment", "--old", "--branch=b", "a:b.ts:3-5", "--as", "Codex", "--", "-x"]), Command::Comment(comment));
    let add = AgentsArgs::Add { name: "GPT 5".into(), avatar: Some("a.png".into()) };
    assert_eq!(parse(&["agents", "add", "--avatar", "a.png", "GPT 5"]), Command::Agents(add));
    assert_eq!(parse(&["agents", "list", "--json"]), Command::Agents(AgentsArgs::List { json: true }));
}

#[test]
fn the_open_app_hears_of_it() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    let sock = sb.join("dv.sock");
    let seen: Arc<Mutex<Vec<Request>>> = Arc::default();
    let s = seen.clone();
    let _server = ipc::serve(&sock, move |r| {
        s.lock().unwrap().push(r);
        Ok(())
    })
    .unwrap();
    let env = Env { socket: sock, ..env };
    ok(&env, &["comments"]);
    ok(&env, &["reply", "1", "x"]);
    ok(&env, &["resolve", "1", "x"]);
    ok(&env, &["comment", "README:1", "x"]);
    let changed = Request::Comments(r.join(".git"));
    assert_eq!(*seen.lock().unwrap(), [changed.clone(), changed.clone(), changed]);
    ok(&env, &["agents", "add", "Codex"]);
    ok(&env, &["agents"]);
    ok(&env, &["agents", "remove", "codex"]);
    assert_eq!(seen.lock().unwrap()[3..], [Request::Agents {}, Request::Agents {}]);
    // An app that doesn't know the request is no reason to fail.
    drop(_server);
    let _old = ipc::serve(&env.socket, |_| Err("malformed request: nothing to open".into())).unwrap();
    assert_eq!(run(&env, &["reply", "1", "y"]).outcome, Outcome::Exit(0));
}

#[test]
fn agents_have_names_and_avatars() {
    let sb = Sandbox::new();
    let (r, mut env) = shop(&sb);
    assert_eq!(ok(&env, &["agents"]), "No agents: add one with dv agents add NAME [--avatar FILE]\n");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([217, 119, 87, 255])).save(r.join("logo.png")).unwrap();
    assert_eq!(ok(&env, &["agents", "add", "Claude", "--avatar", "logo.png"]), "Added Claude\n");
    assert_eq!(ok(&env, &["agents", "add", "GPT 5"]), "Added GPT 5\n");
    assert_eq!(ok(&env, &["agents"]), "Claude  avatar\nGPT 5   no avatar\n");
    let j = json(&env, &["agents"]);
    let avatar = Path::new(j["agents"][0]["avatar"].as_str().unwrap());
    assert!(avatar.starts_with(&env.state_dir) && j["agents"][1]["avatar"].is_null());
    assert_eq!(image::open(avatar).unwrap().width(), 96);

    // Answers go under the registered name, however it is typed; others may answer too.
    ok(&env, &["reply", "1", "a", "--as", "claude"]);
    ok(&env, &["reply", "1", "b", "--as", "Gemini"]);
    env.agent = Some("Claude".into());
    ok(&env, &["reply", "1", "c"]);
    let j = json(&env, &["comments"]);
    let by: Vec<&str> = j["comments"][0]["messages"].as_array().unwrap().iter().map(|m| m["author"].as_str().unwrap()).collect();
    assert_eq!(by, ["user", "Claude", "Gemini", "Claude"]);

    assert_eq!(ok(&env, &["agents", "add", "Claude"]), "Updated Claude\n");
    assert!(ok(&env, &["agents"]).starts_with("Claude  avatar\n"), "it keeps its avatar");
    assert_eq!(ok(&env, &["agents", "remove", "gpt 5"]), "Removed GPT 5\n");

    assert_eq!(fails(&env, &["agents", "remove", "GPT 5"], 1), "dv: no agent GPT 5\n");
    assert!(fails(&env, &["agents", "add", "X", "--avatar", "none.png"], 1).starts_with("dv: no file "));
    assert!(fails(&env, &["agents", "add", "X", "--avatar", "README"], 1).starts_with("dv: not an image: "));
    assert_eq!(fails(&env, &["agents", "add", "You"], 1), "dv: that name is the user's\n");
    assert_eq!(fails(&env, &["reply", "1", "x", "--as", "user"], 1), "dv: that name is the user's\n");
    assert_eq!(ok(&env, &["agents"]), "Claude  avatar\n", "nothing was added");
    for (args, message) in [
        (&["agents", "add"][..], "missing NAME"),
        (&["agents", "add", "GPT", "5"], "unexpected argument 5: quote NAME"),
        (&["agents", "remove", "X", "--avatar", "a"], "--avatar only applies to add"),
        (&["agents", "rename", "X"], "unknown command rename"),
        (&["agents", "add", "X", "--json"], "--json only applies to the list"),
    ] {
        let err = fails(&env, args, 2);
        assert!(err.starts_with(&format!("dv: {message}\nusage: dv agents")), "{args:?}: {err}");
    }
}

/// The branch compared can be another than the one checked out.
#[test]
fn a_comment_on_what_another_branch_removed_is_for_that_branch() {
    let sb = Sandbox::new();
    let (r, env) = shop(&sb);
    git(&r, &["checkout", "-q", "-b", "other", "main"]);
    write(&r, "README", b"new\n");
    commit_all(&r, "new", 1_700_000_120);
    git(&r, &["checkout", "-q", "discount-codes"]);
    ok(&env, &["comment", "--old", "--base=main", "--target=other", "--direct", "README:1", "on other only"]);
    assert!(!ok(&env, &["comments", "--agents"]).contains("on other only"));
    assert!(ok(&env, &["comments", "--agents", "--branch=other"]).contains("on other only"));
}

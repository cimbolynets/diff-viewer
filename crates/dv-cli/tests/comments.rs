//! `dv comments`, `dv reply`, `dv resolve`.

mod common;

use common::*;
use dv_cli::args::{self, AgentsArgs, AnswerArgs, Command, CommentsArgs};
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
    usage(&["comments", "1", "--all"], "--all lists them all: leave it out with N");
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
    let changed = Request::Comments(r.join(".git"));
    assert_eq!(*seen.lock().unwrap(), [changed.clone(), changed]);
    ok(&env, &["agents", "add", "Codex"]);
    ok(&env, &["agents"]);
    ok(&env, &["agents", "remove", "codex"]);
    assert_eq!(seen.lock().unwrap()[2..], [Request::Agents {}, Request::Agents {}]);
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

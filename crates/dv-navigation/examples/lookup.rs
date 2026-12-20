//! Looks names up from the command line, timed: `lookup <repository> [@rev] <path>:<line>:<name>…`
//! (a `?` before the path: its references).

use dv_core::{Repo, repo};
use dv_navigation::{Action, Backend, Request, WORKER_ARG, query, run_worker};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == WORKER_ARG) {
        return run_worker();
    }
    let root = std::path::PathBuf::from(args.next().expect("a repository"));
    let git = Repo::new(&root);
    let mut rev = None;
    for arg in args {
        if let Some(r) = arg.strip_prefix('@') {
            rev = repo::resolve(&git, r)?;
            continue;
        }
        let (action, place) = arg.strip_prefix('?').map_or((Action::Definition, arg.as_str()), |p| (Action::References, p));
        let mut parts = place.splitn(3, ':');
        let (path, line, symbol) = (parts.next().unwrap(), parts.next().unwrap().parse::<u32>()?, parts.next().unwrap());
        let text = String::from_utf8(git.read_file(rev.as_deref(), path)?.expect("a file"))?;
        let text = text.lines().nth(line as usize - 1).expect("a line").to_owned();
        let column = text.find(symbol).expect("the name in the line");
        let request = Request { root: root.clone(), rev: rev.clone(), path: path.into(), line, column, text, symbol: symbol.into(), action };
        let start = Instant::now();
        let r = query(Backend::TypeScript, request)?;
        println!("{arg}: {:?}, {} references, more: {}, note: {:?}", start.elapsed(), r.references.len(), r.more, r.note);
        for d in &r.definitions {
            println!("  = {}:{} {}", d.path, d.line, d.text.trim());
        }
        for h in r.references.iter().take(std::env::var("SHOW").map_or(0, |n| n.parse().unwrap())) {
            println!("    {}:{} {}", h.path, h.line, h.text.trim());
        }
    }
    // The compiler's process is still there: how much it took.
    let out = std::process::Command::new("ps").args(["-axo", "ppid,rss,command"]).output()?;
    let me = std::process::id().to_string();
    for line in String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.split_whitespace().next() == Some(&me) && l.contains(WORKER_ARG)) {
        println!("worker: {} MB", line.split_whitespace().nth(1).unwrap().parse::<u64>()? / 1024);
    }
    Ok(())
}

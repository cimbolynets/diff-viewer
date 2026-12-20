//! TypeScript and JavaScript: the language service, in JavaScriptCore, over a version's files as
//! git has them. It asks for the ones it needs.

mod jsc;
#[cfg(test)]
mod tests;

use crate::{Action, LIMIT, Provider, Request, Results, bundled};
use anyhow::{Context, Result};
use dv_core::snapshot::{self, Tree};
use dv_core::{Repo, repo};
use flate2::read::GzDecoder;
use serde::Serialize;
use std::cell::RefCell;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const COMPILER: &[u8] = include_bytes!("../vendor/typescript.js.gz");
const LIBRARIES: &[u8] = include_bytes!("../vendor/typescript-libs.json.gz");
const BRIDGE: &str = include_str!("typescript/bridge.js");
/// Of an installed file.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

thread_local! {
    /// What the language service of this thread reads.
    static SHOWN: RefCell<Option<Version>> = const { RefCell::new(None) };
}

/// The version of a repository that is looked at.
struct Version {
    repo: Repo,
    /// The worktree.
    root: PathBuf,
    commit: Option<String>,
    tree: Tree,
    /// What decides how files are found: their paths, and the configuration in JSON files.
    layout: Vec<(String, Option<String>)>,
}

impl Version {
    fn open(root: &Path, commit: Option<String>) -> Result<Version> {
        let repo = Repo::new(root).offline();
        let config = |p: &str| p.ends_with(".json") || p == "pnpm-workspace.yaml";
        let tree = Tree::open(&repo, commit.as_deref(), |p| bundled(p) || config(p))?;
        let mut layout: Vec<_> = tree.paths().map(|p| (p.to_owned(), config(p).then(|| tree.stamp(p)).flatten())).collect();
        // Package managers leave a note there of what they installed.
        layout.push((String::new(), snapshot::stamp(&root.join("node_modules"))));
        Ok(Version { root: root.canonicalize()?, repo, commit, tree, layout })
    }

    /// `path` in a `node_modules`, on disk.
    fn installed(&self, path: &str) -> Option<PathBuf> {
        let parts = Path::new(path).components();
        let inside = parts.clone().all(|c| matches!(c, Component::Normal(_))) && parts.into_iter().any(|c| c.as_os_str() == "node_modules");
        inside.then(|| self.root.join(path))
    }

    /// The sources that have one of `words`, whole.
    fn find(&self, words: &[String]) -> Option<String> {
        let mut found = Vec::new();
        snapshot::visit(&self.repo, self.commit.as_deref(), bundled, |path, text| {
            if words.iter().any(|w| mentions(text, w)) {
                found.push(path.to_owned());
            }
            true
        })
        .ok()?;
        serde_json::to_string(&found).ok()
    }
}

fn mentions(text: &str, word: &str) -> bool {
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let joined = |a: Option<char>, b: Option<char>| a.is_some_and(in_name) && b.is_some_and(in_name);
    text.match_indices(word).any(|(at, _)| {
        !joined(text[..at].chars().next_back(), word.chars().next())
            && !joined(word.chars().next_back(), text[at + word.len()..].chars().next())
    })
}

/// What the language service asks for (see `bridge.js`).
fn host(what: &str, argument: &str) -> Option<String> {
    SHOWN.with_borrow_mut(|shown| {
        let shown = shown.as_mut()?;
        if what == "find" {
            return shown.find(&serde_json::from_str::<Vec<String>>(argument).ok()?);
        }
        if what == "read" {
            return shown.tree.read(argument);
        }
        if what == "stamp" {
            return shown.tree.stamp(argument);
        }
        let installed = shown.installed(argument)?;
        match what {
            "readInstalled" => {
                let is_fit = installed.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
                is_fit.then(|| std::fs::read_to_string(&installed).ok()).flatten()
            }
            "stampInstalled" => snapshot::stamp(&installed),
            "file" => installed.is_file().then(String::new),
            "dir" => installed.is_dir().then(String::new),
            "dirs" => {
                let entries = installed.read_dir().ok()?.flatten().filter(|e| e.path().is_dir());
                serde_json::to_string(&entries.filter_map(|e| e.file_name().into_string().ok()).collect::<Vec<_>>()).ok()
            }
            // One linked to somewhere else (another worktree's, a package manager's store) stays
            // where it is linked from.
            "real" => installed.canonicalize().ok()?.strip_prefix(&shown.root).ok()?.to_str().map(str::to_owned),
            _ => None,
        }
    })
}

#[derive(Serialize)]
struct Query<'a> {
    path: &'a str,
    line: u32,
    /// In UTF-16 units.
    column: usize,
    symbol: &'a str,
    references: bool,
    limit: usize,
}

#[derive(Default)]
pub(crate) struct TypeScript {
    engine: Option<jsc::Context>,
}

impl Provider for TypeScript {
    fn query(&mut self, req: &Request) -> Result<Results> {
        self.show(req)?;
        let text = SHOWN.with_borrow_mut(|shown| shown.as_mut().and_then(|v| v.tree.read(&req.path)));
        if !text.is_some_and(|text| req.is_in(&text)) {
            return Ok(Results::changed());
        }
        let query = Query {
            path: &req.path,
            line: req.line,
            column: req.text[..req.column].encode_utf16().count(),
            symbol: &req.symbol,
            references: req.action == Action::References,
            limit: LIMIT,
        };
        let engine = self.engine.as_ref().expect("started by show");
        serde_json::from_str(&engine.call("dvQuery", &serde_json::to_string(&query)?)?).context("invalid TypeScript answer")
    }
}

impl TypeScript {
    /// Has the language service read the version that `req` is about, as it is now.
    fn show(&mut self, req: &Request) -> Result<()> {
        let commit = match &req.rev {
            Some(rev) => Some(repo::resolve(&Repo::new(&req.root).offline(), rev)?.with_context(|| format!("No revision {rev}"))?),
            None => None,
        };
        let root = req.root.canonicalize()?;
        let same = |v: &Version| commit.is_some() && v.commit == commit && v.root == root;
        if self.engine.is_some() && SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(same)) {
            return Ok(());
        }
        let new = Version::open(&req.root, commit)?;
        let known = self.engine.is_some()
            && SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|v| v.root == new.root && v.layout == new.layout));
        let paths = (!known).then(|| serde_json::to_string(&new.tree.paths().collect::<Vec<_>>())).transpose()?;
        SHOWN.set(Some(new));
        if self.engine.is_none() {
            let engine = jsc::Context::new(host)?;
            engine.eval("typescript.js", &inflate(COMPILER)?)?;
            engine.eval("bridge.js", BRIDGE)?;
            engine.call("dvLibraries", &inflate(LIBRARIES)?)?;
            self.engine = Some(engine);
        }
        if let (Some(paths), Some(engine)) = (paths, &self.engine) {
            engine.call("dvTree", &paths)?;
        }
        Ok(())
    }
}

fn inflate(bytes: &[u8]) -> Result<String> {
    let mut text = String::new();
    GzDecoder::new(bytes).read_to_string(&mut text)?;
    Ok(text)
}

//! TypeScript and JavaScript: the language service, in a script engine, over a version's files as
//! git has them. It asks for the ones it needs.

pub(crate) mod engine;
#[cfg(test)]
mod tests;

use crate::{Action, LIMIT, Preparation, Provider, Request, Results, bundled};
use anyhow::{Context, Result};
use dv_core::snapshot::{self, Tree};
use dv_core::{Repo, repo};
use flate2::read::GzDecoder;
use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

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
    /// The sources that words are in, of a commit: those of the working tree can change.
    candidates: HashMap<Vec<String>, String>,
    /// A source couldn't be searched for them: it is too large, or gone.
    incomplete: bool,
    /// The sources that declare something for all others.
    globals: Option<String>,
    declaring: Declaring,
    installed: Installed,
}

/// Whether a source declares something for all others, by the stamp of its text.
type Declaring = HashMap<String, bool>;

/// What was read of the installed files: their state on disk then, and what their text hashes to.
type Installed = HashMap<PathBuf, (String, String)>;

/// Searches of a commit that are kept.
const MOST_SEARCHES: usize = 200;

impl Version {
    fn open(root: &Path, commit: Option<String>) -> Result<Version> {
        let repo = Repo::new(root).offline();
        let config = |p: &str| p.ends_with(".json") || p == "pnpm-workspace.yaml";
        let tree = Tree::open(&repo, commit.as_deref(), |p| bundled(p) || config(p))?;
        let mut layout: Vec<_> = tree.paths().map(|p| (p.to_owned(), config(p).then(|| tree.stamp(p)).flatten())).collect();
        // Package managers leave a note there of what they installed.
        layout.push((String::new(), snapshot::stamp(&root.join("node_modules"))));
        Ok(Version { root: root.canonicalize()?, repo, commit, tree, layout, candidates: HashMap::new(), incomplete: false, globals: None, declaring: HashMap::new(), installed: HashMap::new() })
    }

    /// `path` in a `node_modules`, on disk.
    fn installed_path(&self, path: &str) -> Option<PathBuf> {
        let parts = Path::new(path).components();
        let inside = parts.clone().all(|c| matches!(c, Component::Normal(_))) && parts.into_iter().any(|c| c.as_os_str() == "node_modules");
        inside.then(|| self.root.join(path))
    }

    /// Differs whenever the text of the installed file at `path` does, and only then: of copies of
    /// a package the compiler reads one, and takes the others for outdated if theirs differs.
    fn installed_stamp(&mut self, path: PathBuf) -> Option<String> {
        let on_disk = snapshot::stamp(&path)?;
        if let Some((known, hash)) = self.installed.get(&path) && *known == on_disk {
            return Some(hash.clone());
        }
        let is_fit = path.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
        let bytes = is_fit.then(|| std::fs::read(&path).ok()).flatten()?;
        let hash: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
        self.installed.insert(path, (on_disk, hash.clone()));
        Some(hash)
    }

    /// The sources that declare something for all others: it isn't said in their names, and a module
    /// can do it without being imported.
    fn globals(&mut self) -> Option<String> {
        static GLOBAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bdeclare\s+global\s*\{").expect("valid pattern"));
        if self.globals.is_none() {
            let stamps: Vec<(&str, String)> = self.tree.paths().filter(|p| bundled(p)).filter_map(|p| Some((p, self.tree.stamp(p)?))).collect();
            let unread: HashSet<&str> = stamps.iter().filter(|s| !self.declaring.contains_key(&s.1)).map(|s| s.0).collect();
            let mut found = HashSet::new();
            if !unread.is_empty() {
                snapshot::visit(&self.repo, self.commit.as_deref(), |p| unread.contains(p), |path, text| {
                    if GLOBAL.is_match(text) {
                        found.insert(path.to_owned());
                    }
                    true
                })
                .ok()?;
            }
            let read = stamps.iter().filter(|s| unread.contains(s.0)).map(|(p, stamp)| (stamp.clone(), found.contains(*p)));
            self.declaring.extend(read.collect::<Vec<_>>());
            let paths: Vec<&str> = stamps.iter().filter(|s| self.declaring[&s.1]).map(|s| s.0).collect();
            self.globals = Some(serde_json::to_string(&paths).ok()?);
        }
        self.globals.clone()
    }

    /// The sources that have one of `words`, whole.
    fn find(&mut self, words: &[String]) -> Option<String> {
        if let Some(paths) = self.candidates.get(words) {
            return Some(paths.clone());
        }
        let mut found = Vec::new();
        self.incomplete |= snapshot::visit(&self.repo, self.commit.as_deref(), bundled, |path, text| {
            if words.iter().any(|w| mentions(text, w)) {
                found.push(path.to_owned());
            }
            true
        })
        .ok()?;
        let paths = serde_json::to_string(&found).ok()?;
        if self.commit.is_some() && self.candidates.len() < MOST_SEARCHES {
            self.candidates.insert(words.to_vec(), paths.clone());
        }
        Some(paths)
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
        if what == "globals" {
            return shown.globals();
        }
        if what == "read" {
            return shown.tree.read(argument);
        }
        if what == "stamp" {
            return shown.tree.stamp(argument);
        }
        let installed = shown.installed_path(argument)?;
        match what {
            "readInstalled" => {
                let is_fit = installed.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
                is_fit.then(|| std::fs::read_to_string(&installed).ok()).flatten()
            }
            "stampInstalled" => shown.installed_stamp(installed),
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
    engine: Option<Box<dyn engine::ScriptEngine>>,
}

impl Provider for TypeScript {
    fn query(&mut self, req: &Request) -> Result<Results> {
        self.show(&req.root, req.rev.as_deref())?;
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
        let results: Results = serde_json::from_str(&engine.call("dvQuery", &serde_json::to_string(&query)?)?).context("invalid TypeScript answer")?;
        let incomplete = query.references && SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|v| v.incomplete));
        Ok(Results { incomplete, ..results })
    }

    fn prepare(&mut self, what: &Preparation, part: usize) -> Result<bool> {
        self.show(&what.root, what.rev.as_deref())?;
        let engine = self.engine.as_ref().expect("started by show");
        Ok(engine.call("dvPrepare", &serde_json::to_string(&(&what.paths, part))?)? == "more")
    }
}

impl TypeScript {
    /// Nothing is asked for now: has the engine let go of what it no longer needs.
    pub(crate) fn tidy(&self) {
        if let Some(e) = &self.engine {
            e.tidy();
        }
    }

    /// How many programs were put together so far.
    #[cfg(test)]
    fn built(&self) -> u32 {
        self.engine.as_ref().map_or(0, |e| e.call("dvBuilt", "").unwrap().parse().unwrap())
    }

    /// Has the language service read revision `rev`, or the working tree as it is now.
    fn show(&mut self, root: &Path, rev: Option<&str>) -> Result<()> {
        let top = root.canonicalize()?;
        let shows = |commit: Option<&str>| {
            commit.is_some() && SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|v| v.commit.as_deref() == commit && v.root == top))
        };
        // A commit's whole name needs no looking up.
        if self.engine.is_some() && shows(rev) {
            return Ok(());
        }
        let commit = match rev {
            Some(rev) => Some(repo::resolve(&Repo::new(root).offline(), rev)?.with_context(|| format!("No revision {rev}"))?),
            None => None,
        };
        if self.engine.is_some() && shows(commit.as_deref()) {
            return Ok(());
        }
        let mut new = Version::open(root, commit)?;
        let known = match SHOWN.take() {
            Some(old) if old.root == new.root => {
                (new.installed, new.declaring) = (old.installed, old.declaring);
                self.engine.is_some() && old.layout == new.layout
            }
            _ => false,
        };
        let paths = (!known).then(|| serde_json::to_string(&new.tree.paths().collect::<Vec<_>>())).transpose()?;
        SHOWN.set(Some(new));
        if self.engine.is_none() {
            let engine = engine::start(host)?;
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

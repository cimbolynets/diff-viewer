//! Where names are defined and used, in the version of the repository that is shown.
//!
//! The answers are exact or missing, never guessed: TypeScript and JavaScript come from the
//! compiler's language service in the app ([`Backend::TypeScript`]), for any version; other
//! languages from a language server on the user's machine, for the working tree.

mod lsp;
pub mod servers;
mod typescript;
mod worker;

#[cfg(test)]
mod testing;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub use dv_core::snapshot::Hit;
pub use lsp::{executable, executables, progress};
pub use worker::{Generation, Running, WORKER_ARG, cancel, cancel_one, keep, prepare, query, restart, run_worker, running, stop};

/// Answers on this thread, without the compiler's process: in the app's tests there is no `dv` to
/// start.
#[cfg(feature = "test-support")]
pub fn query_here(backend: Backend, req: Request) -> Result<Results> {
    thread_local! {
        static COMPILER: std::cell::RefCell<typescript::TypeScript> = std::cell::RefCell::default();
    }
    backend.validate(&req)?;
    match backend {
        Backend::TypeScript => COMPILER.with_borrow_mut(|c| c.query(&req)),
        Backend::Local(server) => lsp::Lsp::new(server, None).query(&req),
    }
}

/// Places found at most.
pub const LIMIT: usize = 2000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Definition,
    /// With the definition.
    References,
}

/// What will be asked about: the compiler reads the projects of these files ahead of time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preparation {
    /// As in a [`Request`].
    pub root: PathBuf,
    pub rev: Option<String>,
    /// Relative to the repository's top level, the one in view first.
    pub paths: Vec<String>,
}

/// What to look up: a name in a line, as it is shown.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    /// The worktree, or any of the repository's for a revision.
    pub root: PathBuf,
    /// None: the working tree.
    pub rev: Option<String>,
    /// Relative to the repository's top level.
    pub path: String,
    /// One-based.
    pub line: u32,
    /// A byte of the name in `text`.
    pub column: usize,
    /// The line, without its end.
    pub text: String,
    pub symbol: String,
    pub action: Action,
}

impl Request {
    /// Whether the line is still in `text`, the file's.
    fn is_in(&self, text: &str) -> bool {
        let line = (self.line as usize).checked_sub(1).and_then(|n| text.split('\n').nth(n));
        line.is_some_and(|line| line.trim_end_matches('\r') == self.text.trim_end_matches('\r'))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Results {
    pub definitions: Vec<Hit>,
    /// Every other place that means the same, imports included.
    pub references: Vec<Hit>,
    /// Why there is no definition.
    pub note: Option<Note>,
    /// There are more than [`LIMIT`].
    pub more: bool,
    /// Some sources couldn't be searched for uses: they are too large.
    #[serde(default)]
    pub incomplete: bool,
}

/// Why a name has no definition that can be shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Note {
    /// It is in what this is, which isn't in the repository: a library, say.
    Outside(String),
    /// In a few words.
    Because(String),
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Note::Outside(owner) => write!(f, "Defined in {owner}"),
            Note::Because(why) => f.write_str(why),
        }
    }
}

/// Why a lookup failed, and what the server said about it, if it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub why: String,
    pub said: Option<String>,
}

impl Failure {
    /// What `error` tells.
    pub fn of(error: anyhow::Error) -> Failure {
        error.downcast().unwrap_or_else(|e| Failure { why: format!("{e:#}"), said: None })
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Failure {}

impl Results {
    /// Nothing was found, and why.
    pub fn none(why: &str) -> Results {
        Results { note: Some(Note::Because(why.to_owned())), ..Results::default() }
    }

    fn changed() -> Results {
        Results::none("This line has changed")
    }
}

trait Provider {
    fn query(&mut self, req: &Request) -> Result<Results>;

    /// Gets ready for lookups in `project`, a folder of the worktree `root`.
    fn start(&mut self, _root: &Path, _project: &Path) -> Result<()> {
        Ok(())
    }

    /// Does one part of it, counted from 0; whether there is another.
    fn prepare(&mut self, _: &Preparation, _part: usize) -> Result<bool> {
        Ok(false)
    }
}

/// How a language server is run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Server {
    /// As the protocol names the language: `rust`, `python`.
    pub language: String,
    pub extensions: Vec<String>,
    /// The name of a program or its path, never a shell's command line.
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// What it is told when it asks for its settings.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub settings: serde_json::Value,
    /// Files that a project's folder is known by; without any, it is the whole repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_files: Vec<String>,
}

impl Server {
    pub fn validate(&self) -> Result<()> {
        let valid = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+'));
        ensure!(valid(&self.language), "Not a language: {:?}", self.language);
        ensure!(!self.extensions.is_empty(), "No file extensions");
        if let Some(bad) = self.extensions.iter().find(|x| !valid(x)) {
            anyhow::bail!("Not a file extension: {bad:?}");
        }
        let command = Path::new(&self.command);
        let is_name = matches!(command.components().collect::<Vec<_>>()[..], [Component::Normal(_)]) && !self.command.ends_with('/');
        ensure!(
            (command.is_absolute() || is_name) && !self.command.chars().any(char::is_control),
            "Not a program's name or full path: {:?}",
            self.command
        );
        ensure!(self.args.iter().all(|s| !s.contains('\0')), "Not arguments");
        Ok(())
    }

    /// With the user's own arguments after these, and their settings over these.
    pub fn with(mut self, args: &[String], settings: &serde_json::Value) -> Server {
        self.args.extend_from_slice(args);
        put_over(&mut self.settings, settings);
        self
    }

    /// The folder to start the server for, for `path`: the outermost with one of the files a
    /// project is known by.
    fn project(&self, path: &str, exists: impl Fn(&str) -> bool) -> PathBuf {
        let mut folders: Vec<&Path> = Path::new(path).ancestors().skip(1).collect();
        folders.reverse();
        let is_project = |folder: &&Path| self.project_files.iter().any(|f| folder.join(f).to_str().is_some_and(&exists));
        folders.into_iter().find(is_project).unwrap_or(Path::new("")).to_owned()
    }

    /// Whether `commit` is what the server would read in the worktree `root`: it is checked out
    /// there, and nothing the server reads was changed since.
    pub fn sees(&self, root: &Path, commit: &str) -> Result<bool> {
        let repo = dv_core::Repo::new(root).offline();
        if dv_core::repo::resolve(&repo, "HEAD")?.as_deref() != Some(commit) {
            return Ok(false);
        }
        // Reading a project that has none writes one, which says what was read all the same.
        let is_left = |e: &dv_core::repo::StatusEntry| e.index == b'?' && extension(&e.path) == "lock";
        Ok(!dv_core::repo::status(root)?.iter().any(|e| !is_left(e) && (self.reads(&e.path) || e.orig_path.as_deref().is_some_and(|p| self.reads(p)))))
    }

    /// Whether a change of `path` can change answers.
    fn reads(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        self.matches(path) || self.project_files.iter().any(|f| f == name) || matches!(extension(path), "toml" | "mod" | "sum" | "work" | "lock")
    }

    pub fn matches(&self, path: &str) -> bool {
        let ext = extension(path);
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
    }
}

/// `new` over `old`: objects are put together, anything else takes the place of what was there.
fn put_over(old: &mut serde_json::Value, new: &serde_json::Value) {
    match (old, new) {
        (_, serde_json::Value::Null) => {}
        (serde_json::Value::Object(old), serde_json::Value::Object(new)) => new.iter().for_each(|(k, v)| put_over(old.entry(k).or_insert_with(|| serde_json::json!({})), v)),
        (old, new) => *old = new.clone(),
    }
}

fn extension(path: &str) -> &str {
    Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or_default()
}

pub fn bundled(path: &str) -> bool {
    matches!(extension(path).to_ascii_lowercase().as_str(), "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts")
}

/// A local server requires a separate, explicit decision by the caller for this working tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Backend {
    TypeScript,
    Local(Server),
}

impl Backend {
    fn validate(&self, req: &Request) -> Result<()> {
        ensure!(req.root.is_absolute() && !req.path.is_empty() && Path::new(&req.path).components().all(|c| matches!(c, Component::Normal(_))), "Invalid source path.");
        ensure!(req.line > 0 && req.column < req.text.len() && req.text.is_char_boundary(req.column) && !req.symbol.is_empty(), "Invalid source position.");
        match self {
            Self::TypeScript => ensure!(bundled(&req.path), "Unsupported TypeScript source."),
            Self::Local(server) => {
                ensure!(req.rev.is_none(), "Language servers can only read the working tree.");
                server.validate()?;
                ensure!(server.matches(&req.path), "No matching language server.");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_sees_a_commit_that_is_checked_out_unchanged() {
        use crate::testing::{Sandbox, commit_all, write};
        let sandbox = Sandbox::new();
        let root = sandbox.init("repo");
        write(&root, "a.py", b"x = 1\n");
        write(&root, "notes.txt", b"one\n");
        commit_all(&root, "one", 1_700_000_000);
        let commit = |rev: &str| dv_core::repo::resolve(&dv_core::Repo::new(&root), rev).unwrap().unwrap();
        let server = servers::Known::Ty.server(Path::new("/usr/bin/true"), Path::new("/tmp"));
        let first = commit("HEAD");
        assert!(server.sees(&root, &first).unwrap());
        // What the server doesn't read can be different.
        write(&root, "notes.txt", b"two\n");
        assert!(server.sees(&root, &first).unwrap());
        write(&root, "Cargo.lock", b"version = 4\n");
        assert!(server.sees(&root, &first).unwrap(), "a lock file that reading the project leaves");
        write(&root, "b.py", b"y = 2\n");
        assert!(!server.sees(&root, &first).unwrap(), "a new file it would read");
        commit_all(&root, "two", 1_700_000_100);
        assert!(!server.sees(&root, &first).unwrap(), "another commit is checked out");
        assert!(server.sees(&root, &commit("HEAD")).unwrap());
        write(&root, "Cargo.lock", b"version = 5\n");
        assert!(!server.sees(&root, &commit("HEAD")).unwrap(), "one of the repository's");
    }

    #[test]
    fn the_users_settings_go_over_the_apps() {
        use serde_json::json;
        let app = Server { args: vec!["server".into()], settings: json!({"cargo": {"targetDir": "/c"}, "lru": 64}), ..servers::Known::Ty.server(Path::new("/bin/ty"), Path::new("/c")) };
        let both = app.clone().with(&["-v".into()], &json!({"cargo": {"features": "all"}, "lru": {"capacity": 1}, "new": {"a": [1]}}));
        assert_eq!(both.args, ["server", "-v"]);
        assert_eq!(both.settings, json!({"cargo": {"targetDir": "/c", "features": "all"}, "lru": {"capacity": 1}, "new": {"a": [1]}}));
        assert_eq!(app.clone().with(&[], &serde_json::Value::Null), app);
    }

    #[test]
    fn server_must_match_the_working_tree_and_extension() {
        let mut req = Request {
            root: "/repo".into(), rev: Some("abc".into()), path: "src/a.PY".into(),
            line: 1, column: 0, text: "f()".into(), symbol: "f".into(), action: Action::Definition,
        };
        let backend = Backend::Local(servers::Known::Ty.server(Path::new("/usr/bin/true"), Path::new("/tmp")));
        assert!(backend.validate(&req).is_err());
        req.rev = None;
        assert!(backend.validate(&req).is_ok());
        req.path = "../a.py".into();
        assert!(backend.validate(&req).is_err());
        req.path = "a.tsx".into();
        assert!(backend.validate(&req).is_err());
        assert!(Backend::TypeScript.validate(&req).is_ok());
    }
}

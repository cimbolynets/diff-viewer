//! Lookups by a language server of the user's machine, which reads the working tree from disk and
//! may run what is in it.

mod document;
#[cfg(test)]
mod tests;
mod transport;

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use dv_core::Repo;
use dv_core::snapshot::Tree;
use dv_platform::{files, tools};
use serde_json::{Value, json};

use self::document::{Document, Encoding, Places, Position, Worktree};
use self::transport::Wire;
use crate::worker::What;
use crate::{Action, Backend, Failure, Generation, Provider, Request, Results, Server};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
/// Reading a project for the first time can mean building a part of it.
const READING_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const QUERY_TIMEOUT: Duration = Duration::from_secs(60);
/// The server noticed a change while it was looking: to be asked again.
const CONTENT_MODIFIED: i64 = -32801;
const SERVER_CANCELLED: i64 = -32802;
const SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(200);

/// Resolve an explicit absolute path or a bare name from known installation directories.
/// GUI launches need not inherit a login shell's PATH.
pub fn executable(command: &str) -> Option<PathBuf> {
    let path = Path::new(command);
    if path.is_absolute() {
        return files().program(path.parent()?, path.file_name()?.to_str()?);
    }
    if command.is_empty() || command.contains(std::path::is_separator) || matches!(command, "." | "..") {
        return None;
    }
    executables(command).next()
}

/// Every program called `name` in the known installation directories, the one used first.
pub fn executables(name: &str) -> impl Iterator<Item = PathBuf> + use<> {
    let name = name.to_owned();
    executable_dirs().into_iter().filter_map(move |dir| files().program(&dir, &name))
}

/// Whether `dir` is in a project's worktree. Package and version managers are clones too, and a
/// home directory can be one.
fn in_project(dir: &Path, home: Option<&Path>) -> bool {
    let holds_tools = |p: &Path| {
        let hidden = p.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(b"."));
        Some(p) == home || hidden && p.parent() == home || tools().is_package_manager(p)
    };
    dir.ancestors().any(|p| !holds_tools(p) && !matches!(p.join(".git").try_exists(), Ok(false)))
}

pub(crate) fn executable_dirs() -> Vec<PathBuf> {
    let home = env::home_dir().filter(|home| home.is_absolute());
    let mut dirs = tools().folders(home.as_deref());
    // Those of a shell the app was started from come after what is installed the usual way. A
    // project's own could be those of the repository looked at.
    let home = home.and_then(|home| home.canonicalize().ok());
    for dir in env::var_os("PATH").iter().flat_map(env::split_paths).filter(|d| d.is_absolute()) {
        if !dirs.contains(&dir) && dir.canonicalize().is_ok_and(|d| !in_project(&d, home.as_deref())) {
            dirs.push(dir);
        }
    }
    dirs
}

pub(crate) struct Lsp {
    server: Server,
    generation: Option<Generation>,
    session: Option<Session>,
    /// How long an answer may take.
    patience: Duration,
}

impl Lsp {
    pub(crate) fn new(server: Server, generation: Option<Generation>) -> Self {
        Self { server, session: None, generation, patience: QUERY_TIMEOUT }
    }
}

impl Lsp {
    /// The files the server reads, with their stamps.
    fn files(&self, root: &Path) -> Result<Files> {
        let tree = Tree::open(&Repo::new(root), None, |p| self.server.reads(p))?;
        let paths: Vec<String> = tree.paths().map(str::to_owned).collect();
        Ok(paths.into_iter().filter_map(|p| tree.stamp(&p).map(|s| (p, s))).collect())
    }
}

/// By path, with what tells their versions apart.
type Files = BTreeMap<String, String>;

impl Provider for Lsp {
    fn start(&mut self, root: &Path, project: &Path) -> Result<()> {
        let tree = Worktree::new(root)?;
        let on_disk = self.files(&tree.root)?;
        let mut session = Session::start(&tree, project, &self.server, self.generation)?;
        session.files = on_disk;
        session.wait_until_read()?;
        self.session = Some(session);
        Ok(())
    }

    fn query(&mut self, req: &Request) -> Result<Results> {
        ensure!(req.rev.is_none(), "Language servers can only query the working tree");
        let tree = Worktree::new(&req.root)?;
        let source = tree.document(Path::new(&req.path))?;
        if source.lone_cr {
            return Ok(Results::none("Unusual line ends"));
        }
        if !req.is_in(&source.text) {
            return Ok(Results::changed());
        }
        let on_disk = self.files(&tree.root)?;
        let project = tree.root.join(self.server.project(&req.path, |p| on_disk.contains_key(p)));
        // One that failed is started again by the next lookup.
        let mut session = match self.session.take().filter(|s| s.project == project && !(s.lags && s.files != on_disk)) {
            Some(mut session) => {
                session.tell_changes(&tree.root, &on_disk)?;
                session
            }
            None => Session::start(&tree, &project, &self.server, self.generation)?,
        };
        session.files = on_disk;
        if session.indexes && !self.server.project_files.iter().any(|f| project.join(f).exists()) {
            return Ok(Results::none(&format!("Needs {}", self.server.project_files.join(" or "))));
        }
        session.wait_until_read()?;
        let found = session.find(req, &tree, &source, Instant::now() + self.patience);
        let failed = session.failed.clone().map(|said| [Some(said).filter(|s| !s.is_empty()), session.wire.last_words()].into_iter().flatten().collect::<Vec<_>>().join("\n"));
        // A Rust project is read with cargo. Once that is installed, a server started since finds it.
        let needs_rust = failed.is_some() && self.server.language == "rust" && executable("cargo").is_none();
        // One that has read the project goes on, whatever became of a question.
        let goes_on = found.as_ref().err().is_none_or(|e| e.is::<Unanswered>());
        self.session = (goes_on && !needs_rust).then_some(session);
        let mut results = found?;
        if tree.document(Path::new(&req.path))?.text != source.text {
            return Ok(Results::changed());
        }
        if results.definitions.is_empty() && results.note.is_none() {
            if needs_rust {
                bail!("Needs Rust installed (cargo)");
            }
            if let Some(said) = failed {
                return Err(Failure { why: "The language server can't read this project".to_owned(), said: Some(said).filter(|s| !s.is_empty()) }.into());
            }
            results.note = Results::none("No definition found").note;
        }
        Ok(results)
    }
}

/// Why a server gave no answer, though it goes on.
#[derive(Debug)]
struct Unanswered(String);

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unanswered {}

/// What a server says, to be shown: some lines at most, each on its own.
fn tidy(said: &str) -> String {
    let lines = said.lines().map(|l| l.chars().take(240).map(|c| if c.is_control() { ' ' } else { c }).collect::<String>());
    let lines: Vec<String> = lines.map(|l| l.trim_end().to_owned()).filter(|l| !l.is_empty()).take(8).collect();
    lines.join("\n")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    Full,
    Incremental,
}

struct Session {
    wire: Wire,
    language: String,
    settings: Value,
    /// The folder the server was started for.
    project: PathBuf,
    /// As the server knows them.
    files: Files,
    /// It says when it has read the project, and hasn't yet.
    reading: bool,
    /// What it says of why it couldn't read the project, if it couldn't: then it finds nothing.
    failed: Option<String>,
    /// It answers from an index of the project, and says when that is complete if it is asked. With
    /// no project there is none, and what it says of a name's uses isn't true.
    indexes: bool,
    /// It answers before it has taken in what it is told of changed files: it is started again then.
    lags: bool,
    folder: Value,
    encoding: Encoding,
    open_close: bool,
    change: Change,
    open: Option<Document>,
    version: i32,
    initialized: bool,
}

impl Session {
    fn start(tree: &Worktree, project: &Path, server: &Server, generation: Option<Generation>) -> Result<Self> {
        let program = executable(&server.command).with_context(|| format!("{} isn't installed", server.command))?;
        ensure!(
            Path::new(&server.command).is_absolute() || !program.canonicalize()?.starts_with(&tree.root),
            "{} would run from the repository",
            server.command
        );
        let dirs = executable_dirs().into_iter().filter(|dir| dir.canonicalize().is_ok_and(|path| !path.starts_with(&tree.root)));
        let path = env::join_paths(dirs)?;
        let uri = url::Url::from_directory_path(project).map_err(|()| anyhow::anyhow!("Can't name {}", project.display()))?;
        let name = project.file_name().and_then(|name| name.to_str()).unwrap_or("workspace");
        // A folder for each project, where a server has to be told one to keep things in.
        let folder = project.display().to_string().trim_matches('/').replace('/', "-");
        let args: Vec<String> = server.args.iter().map(|a| a.replace("{project}", &folder)).collect();
        let what = What { backend: Backend::Local(server.clone()), root: tree.root.clone(), project: project.to_owned() };
        let is = |name: &str| program.file_name().is_some_and(|n| n == name);
        let mut session = Self {
            wire: Wire::start(&program, &args, what, &path, generation)?,
            language: server.language.clone(),
            settings: server.settings.clone(),
            project: project.to_owned(),
            files: Files::new(),
            reading: false,
            failed: None,
            indexes: is("sourcekit-lsp"),
            lags: is("lua-language-server"),
            folder: json!({ "uri": uri.as_str(), "name": name }),
            encoding: Encoding::Utf16,
            open_close: false,
            change: Change::None,
            open: None,
            version: 0,
            initialized: false,
        };
        note(session.wire.pid(), |busy| (busy.language, busy.with) = (server.language.clone(), Some("Starting")));
        let init = session.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "clientInfo": {"name": "Diff Viewer"},
                "rootUri": uri.as_str(),
                "workspaceFolders": [&session.folder],
                "initializationOptions": &session.settings,
                "capabilities": {
                    "general": {"positionEncodings": ["utf-8", "utf-16", "utf-32"]},
                    "workspace": {"configuration": true, "workspaceFolders": true, "didChangeWatchedFiles": {}},
                    "experimental": {"serverStatusNotification": true},
                    "textDocument": {"definition": {"linkSupport": true}},
                    "window": {"workDoneProgress": true}
                }
            }),
            Instant::now() + STARTUP_TIMEOUT,
        )?;
        let caps = init["capabilities"]
            .as_object()
            .context("Language server initialize result has no capabilities object")?;
        if let Some(encoding) = caps.get("positionEncoding") {
            session.encoding = match encoding.as_str() {
                Some("utf-8") => Encoding::Utf8,
                Some("utf-16") => Encoding::Utf16,
                Some("utf-32") => Encoding::Utf32,
                _ => bail!("The language server selected an unsupported position encoding"),
            };
        }
        let sync = caps.get("textDocumentSync").unwrap_or(&Value::Null);
        let mode = sync.as_u64().or_else(|| sync["change"].as_u64()).unwrap_or(0);
        session.change = match mode {
            1 => Change::Full,
            2 => Change::Incremental,
            _ => Change::None,
        };
        session.open_close = sync["openClose"].as_bool().unwrap_or(sync.is_number() && mode != 0);
        session.wire.notify("initialized", json!({}))?;
        session.initialized = true;
        // Until then it answers from what it has read so far.
        session.reading = init["serverInfo"]["name"] == "rust-analyzer";
        note(session.wire.pid(), |busy| busy.with = (session.reading || session.indexes).then_some("Reading the project"));
        Ok(session)
    }

    fn find(&mut self, req: &Request, tree: &Worktree, source: &Document, deadline: Instant) -> Result<Results> {
        let mut places = Places::new(tree, source, self.encoding, deadline);
        let mut results = Results::default();
        results.definitions = places.read(&self.navigate(req, Action::Definition, source, deadline)?)?;
        results.note = results.definitions.is_empty().then(|| places.note.take()).flatten();
        if req.action == Action::References {
            results.references = places.read(&self.navigate(req, Action::References, source, deadline)?)?;
        }
        results.more = places.more;
        Ok(results)
    }

    /// Servers leave watching the files to the editor.
    fn tell_changes(&mut self, root: &Path, now: &Files) -> Result<()> {
        const CREATED: u8 = 1;
        const CHANGED: u8 = 2;
        const DELETED: u8 = 3;
        let mut changes = Vec::new();
        let mut add = |path: &String, kind: u8| {
            if let Ok(uri) = url::Url::from_file_path(root.join(path)) {
                changes.push(json!({"uri": uri.as_str(), "type": kind}));
            }
        };
        for (path, stamp) in now {
            match self.files.get(path) {
                None => add(path, CREATED),
                Some(known) if known != stamp => add(path, CHANGED),
                Some(_) => {}
            }
        }
        self.files.keys().filter(|p| !now.contains_key(*p)).for_each(|p| add(p, DELETED));
        if !changes.is_empty() {
            self.wire.notify("workspace/didChangeWatchedFiles", json!({"changes": changes}))?;
        }
        Ok(())
    }

    /// Waits for a server that says when it has read the project.
    fn wait_until_read(&mut self) -> Result<()> {
        let deadline = Instant::now() + READING_TIMEOUT;
        while self.reading {
            let message = self.wire.receive(deadline)?.context("The language server took too long to read the project")?;
            self.handle(&message)?;
        }
        if self.indexes {
            self.request("workspace/synchronize", json!({"index": true}), deadline).context("No answer about its index")?;
        }
        note(self.wire.pid(), |busy| busy.with = None);
        Ok(())
    }

    fn navigate(&mut self, req: &Request, action: Action, source: &Document, deadline: Instant) -> Result<Value> {
        let position = source.position(req.line, req.column, self.encoding)?;
        self.sync(source)?;
        let mut params = json!({"textDocument": {"uri": source.uri}, "position": position});
        let method = match action {
            Action::Definition => "textDocument/definition",
            Action::References => {
                params["context"] = json!({"includeDeclaration": false});
                "textDocument/references"
            }
        };
        self.request(method, params, deadline)
    }

    fn sync(&mut self, source: &Document) -> Result<()> {
        if self.open.as_ref().is_some_and(|open| open.uri == source.uri && open.text == source.text) {
            return Ok(());
        }

        self.version = self.version.checked_add(1).context("Too many language server document updates")?;
        let previous = self.open.take();
        let same_file = previous.as_ref().filter(|open| open.uri == source.uri);
        if let (Some(open), Change::Full | Change::Incremental) = (same_file, self.change) {
            let mut change = json!({"text": &source.text});
            if self.change == Change::Incremental {
                change["range"] = json!({"start": Position::default(), "end": open.end(self.encoding)?});
            }
            self.wire.notify("textDocument/didChange", json!({
                "textDocument": {"uri": source.uri, "version": self.version},
                "contentChanges": [change]
            }))?;
        } else if self.open_close {
            if let Some(open) = previous {
                self.wire.notify("textDocument/didClose", json!({"textDocument": {"uri": open.uri}}))?;
            }
            // languageId is supplied by the approved server configuration.
            self.wire.notify("textDocument/didOpen", json!({
                "textDocument": {
                    "uri": source.uri,
                    "languageId": self.language,
                    "version": self.version,
                    "text": &source.text
                }
            }))?;
        }
        self.open = Some(source.clone());
        Ok(())
    }

    fn request(&mut self, method: &str, params: Value, deadline: Instant) -> Result<Value> {
        loop {
            let id = self.wire.request(method, params.clone())?;
            let reply = loop {
                let Some(message) = self.wire.receive(deadline)? else {
                    self.wire.notify("$/cancelRequest", json!({"id": id}))?;
                    return Err(Unanswered("The language server took too long".to_owned()).into());
                };
                if message["method"].is_string() {
                    self.handle(&message)?;
                } else if message["id"].as_u64() == Some(id) {
                    break message;
                }
            };
            let Some(error) = reply.get("error") else {
                return reply.get("result").cloned().context("The language server's answer has no result");
            };
            if matches!(error["code"].as_i64(), Some(CONTENT_MODIFIED | SERVER_CANCELLED)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let why = tidy(error["message"].as_str().unwrap_or("unknown error")).replace('\n', " ");
            return Err(Unanswered(format!("The language server can't answer: {why}")).into());
        }
    }

    /// Answers what the server asks, and takes in what it tells.
    fn handle(&mut self, message: &Value) -> Result<()> {
        let (method, id, params) = (message["method"].as_str().unwrap_or_default(), &message["id"], &message["params"]);
        if id.is_null() {
            if method == "experimental/serverStatus" {
                self.failed = (params["health"] == "error").then(|| tidy(params["message"].as_str().unwrap_or_default()));
                self.reading &= params["quiescent"] != true;
            }
            return Ok(());
        }
        let result = match method {
            "workspace/configuration" => {
                let items = params["items"].as_array().map_or(0, Vec::len);
                json!(vec![&self.settings; items])
            }
            "workspace/workspaceFolders" => json!([&self.folder]),
            "window/workDoneProgress/create" | "window/showMessageRequest" | "client/registerCapability" | "client/unregisterCapability"
            | "workspace/diagnostic/refresh" | "workspace/semanticTokens/refresh" | "workspace/inlayHint/refresh" | "workspace/codeLens/refresh" => Value::Null,
            // Nothing is ever written.
            "workspace/applyEdit" => json!({"applied": false}),
            _ => return self.wire.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Not supported"}})),
        };
        self.wire.send(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}

/// What a server is busy with, to show while waiting for it.
#[derive(Default)]
struct Busy {
    language: String,
    /// What it does as far as the app knows, when it says nothing itself.
    with: Option<&'static str>,
    /// What it says that it does, by what tells one from another, and how far it is.
    titles: BTreeMap<String, (String, Option<u64>)>,
    /// The one it told of last.
    latest: String,
}

impl Busy {
    fn says(&self) -> Option<String> {
        let Some((title, percent)) = self.titles.get(&self.latest).or_else(|| self.titles.values().next()) else { return self.with.map(str::to_owned) };
        Some(match percent {
            Some(percent) if *percent > 0 => format!("{title} {percent}%"),
            _ => title.clone(),
        })
    }
}

/// By process.
static BUSY: Mutex<BTreeMap<u32, Busy>> = Mutex::new(BTreeMap::new());

fn note(pid: u32, f: impl FnOnce(&mut Busy)) {
    f(BUSY.lock().unwrap().entry(pid).or_default());
}

/// What the server that answers for `backend` is busy with: "Indexing 43%".
pub fn progress(backend: &Backend) -> Option<String> {
    let Backend::Local(server) = backend else { return None };
    BUSY.lock().unwrap().values().filter(|b| b.language == server.language).find_map(Busy::says)
}

/// The same of the one that process `pid` is.
pub(crate) fn progress_of(pid: u32) -> Option<String> {
    BUSY.lock().unwrap().get(&pid)?.says()
}

/// Takes in a `$/progress` notification. Of those a server never ends, only so many are kept.
fn note_progress(pid: u32, params: &Value) {
    const MOST: usize = 50;
    const TITLE: usize = 80;
    let (token, value) = (params["token"].to_string(), &params["value"]);
    if token.len() > 200 {
        return;
    }
    // One that has ended is forgotten.
    let mut all = BUSY.lock().unwrap();
    let Some(busy) = all.get_mut(&pid) else { return };
    match value["kind"].as_str() {
        Some("begin") => {
            if let Some(title) = value["title"].as_str().filter(|t| !t.is_empty() && busy.titles.len() < MOST) {
                let title = title.chars().take(TITLE).map(|c| if c.is_control() { ' ' } else { c }).collect();
                busy.titles.insert(token.clone(), (title, value["percentage"].as_u64()));
            }
        }
        Some("end") => {
            busy.titles.remove(&token);
        }
        _ => {
            if let Some((_, percent)) = busy.titles.get_mut(&token) {
                *percent = value["percentage"].as_u64();
            }
        }
    }
    busy.latest = token;
}

impl Drop for Session {
    fn drop(&mut self) {
        BUSY.lock().unwrap().remove(&self.wire.pid());
        if !self.initialized {
            return;
        }
        let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
        if self.request("shutdown", Value::Null, deadline).is_ok()
            && self.wire.notify("exit", Value::Null).is_ok()
        {
            self.wire.wait_for_close(deadline);
        }
    }
}

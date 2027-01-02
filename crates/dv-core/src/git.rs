//! Read-only access to a repository through the `git` CLI.

use crate::model::FileStatus;
use dv_platform::{files, processes, tools};
use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// The first version of git that has all the app uses: `git merge-tree -X` is the last of it.
const NEEDED: (u32, u32) = (2, 43);

/// Why a git operation failed.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// git could not be started.
    #[error("failed to run git: {0}")]
    Spawn(#[from] std::io::Error),
    /// git exited with an unexpected status (or printed unexpected output).
    #[error("git {args} failed ({status}): {stderr}")]
    Failed { args: String, status: String, stderr: String },
    /// git lacks something that the app asks of it.
    #[error("git {major}.{minor} or newer is needed, and this is {0}", major = NEEDED.0, minor = NEEDED.1)]
    TooOld(String),
    /// A working-tree file could not be read.
    #[error("failed to read {}: {source}", path.display())]
    Read { path: PathBuf, source: std::io::Error },
    /// Fetching from this remote would only write local branches and tags.
    #[error("{0} is set up to fetch into local branches, not refs/remotes")]
    NoTracking(String),
    /// A snapshot's literal search pattern could not be compiled.
    #[error("could not search snapshot: {0}")]
    Search(#[from] regex::Error),
}

impl GitError {
    /// Why it failed, in a line: of git's own output, the first line that says why (not a hint
    /// or a warning), without its `fatal: ` or `error: `.
    pub fn reason(&self) -> String {
        let GitError::Failed { stderr, .. } = self else { return self.to_string() };
        let skipped = |l: &&str| l.is_empty() || l.starts_with("hint:") || l.starts_with("warning:");
        match stderr.lines().map(str::trim).find(|l| !skipped(l)) {
            Some(l) => l.strip_prefix("fatal: ").or_else(|| l.strip_prefix("error: ")).unwrap_or(l).to_owned(),
            None => self.to_string(),
        }
    }
}

/// Flags of every command that produces patches for `parse::parse` (`git diff`, `git log -p`):
/// one format, the same rename detection, hunks and file order regardless of the user's config.
pub(crate) const PATCH_ARGS: [&str; 8] = [
    "--no-color",
    "--no-ext-diff",
    "--find-renames",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--submodule=short",
    "--inter-hunk-context=0",
    "-O/dev/null",
];

/// Most files that git is told of besides those asked for, as it looks through all of them for each file
/// that changed.
const MOST_OTHERS: usize = 200;

/// Variables that point git at a repository (a hook has them), or change what paths mean:
/// git is told the repository with `-C` alone.
const REPO_ENV: [&str; 16] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_GRAFT_FILE",
    "GIT_SHALLOW_FILE",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// Object directories to read besides a repository's own.
const ALSO_READ: &str = "GIT_ALTERNATE_OBJECT_DIRECTORIES";

/// The app's own directory for the objects it has git make ([`Making`]).
static OBJECTS: OnceLock<PathBuf> = OnceLock::new();

/// Objects that git makes for the app go to `dir`, and are read from there. Until this is told,
/// none can be made.
pub fn keep_objects_in(dir: PathBuf) {
    // git is run in other folders.
    OBJECTS.set(std::path::absolute(&dir).unwrap_or(dir)).ok();
}

/// Removes the objects made more than a month ago.
pub fn prune_objects() {
    let old = Duration::from_secs(30 * 86_400);
    let files = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let Some(own) = OBJECTS.get() else { return };
    for path in files(own).into_iter().flat_map(|p| if p.is_dir() { files(&p) } else { vec![p] }) {
        let made = path.symlink_metadata().and_then(|m| m.modified());
        if made.is_ok_and(|t| t.elapsed().is_ok_and(|e| e > old)) {
            std::fs::remove_file(path).ok();
        }
    }
}

/// `dir` as an entry of [`ALSO_READ`]: quoted, as a `:` would end it.
fn entry(dir: &Path) -> OsString {
    let mut out = b"\"".to_vec();
    for &b in dir.as_os_str().as_encoded_bytes() {
        out.extend(matches!(b, b'"' | b'\\').then_some(b'\\'));
        out.push(b);
    }
    out.push(b'"');
    files().os_string(&out)
}

/// The new side of a diff.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Target {
    /// A revision: branch, remote-tracking ref, tag or sha.
    Rev(String),
    /// The working tree of `Repo::path()`: tracked changes (staged and unstaged) plus untracked files.
    WorkingTree,
}

/// What to compare: `base...target` (from their merge base) or `base..target` (direct).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffSpec {
    /// Old side: a revision.
    pub base: String,
    /// New side.
    pub target: Target,
    /// The revision that is wanted with its uncommitted files: the new side is the working tree while that is
    /// what is checked out there, else the revision.
    pub wip_of: Option<String>,
    /// Compare from the merge base of `base` and `target` (`...`) rather than `base` itself.
    pub merge_base: bool,
    /// Lines of context around changes.
    pub context: u32,
}

impl DiffSpec {
    /// `base...target` with 3 lines of context.
    pub fn merge_base(base: &str, target: &str) -> Self {
        DiffSpec { base: base.into(), target: Target::Rev(target.into()), wip_of: None, merge_base: true, context: 3 }
    }

    /// `base..target` with 3 lines of context.
    pub fn direct(base: &str, target: &str) -> Self {
        DiffSpec { base: base.into(), target: Target::Rev(target.into()), wip_of: None, merge_base: false, context: 3 }
    }

    /// `base` against the working tree, from their merge base (`merge_base`) or directly.
    pub fn working_tree(base: &str, merge_base: bool) -> Self {
        DiffSpec { base: base.into(), target: Target::WorkingTree, wip_of: None, merge_base, context: 3 }
    }

    /// The revision its old side is of.
    pub(crate) fn old_side(&self, repo: &Repo) -> Option<String> {
        let target = match &self.target {
            Target::Rev(t) => t,
            Target::WorkingTree => "HEAD",
        };
        if self.merge_base { crate::repo::merge_base(repo, &self.base, target).ok()? } else { Some(self.base.clone()) }
    }

    /// `base...target` / `base..target`; for the working tree only meant for logs.
    pub fn range(&self) -> String {
        let dots = if self.merge_base { "..." } else { ".." };
        match &self.target {
            Target::Rev(t) => format!("{}{dots}{t}", self.base),
            Target::WorkingTree => format!("{}{dots}(working tree)", self.base),
        }
    }
}

/// A repository (or a directory inside one) read through the git CLI.
#[derive(Clone, Debug)]
pub struct Repo {
    path: PathBuf,
    /// Git downloads nothing.
    offline: bool,
    /// What git said already, for what is read at once ([`Repo::for_one_read`]).
    said: Option<Arc<Said>>,
}

/// What git is asked for with one read after another, and says the same each time.
#[derive(Debug, Default)]
struct Said {
    toplevel: OnceLock<PathBuf>,
    /// By the pattern asked for.
    config: Mutex<HashMap<String, Vec<(String, String)>>>,
}

impl Repo {
    /// The repository containing `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Repo { path: path.into(), offline: false, said: None }
    }

    /// The same one for what is read of it at once: where its top level is and how it is set up is
    /// asked for once. Not to be kept: both can change.
    pub fn for_one_read(&self) -> Self {
        Repo { said: Some(Arc::default()), ..self.clone() }
    }

    /// Asks for the settings that a diff takes, before it is asked for.
    pub fn ask_settings(&self) {
        self.textconv_cache_off().ok();
    }

    /// The same one at its top level.
    pub(crate) fn at_top(&self) -> Result<Self, GitError> {
        Ok(Repo { path: self.toplevel()?, ..self.clone() })
    }

    /// The same one, without git downloading what a partial clone left out: for what isn't
    /// worth it. Commands that need that fail.
    pub fn offline(mut self) -> Self {
        self.offline = true;
        self
    }

    /// The path git runs in.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Runs git with settings that keep it read-only and its output parseable
    /// regardless of the user's config.
    pub fn run(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let out = self.exec(args, None)?;
        if !out.status.success() {
            return Err(failed(args, &out));
        }
        Ok(out.stdout)
    }

    /// [`Repo::run`], with `input` given to it.
    pub(crate) fn run_with(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>, GitError> {
        let out = self.exec(args, Some(input))?;
        if !out.status.success() {
            return Err(failed(args, &out));
        }
        Ok(out.stdout)
    }

    /// Like [`Repo::run`], but exit code `allowed` is an expected outcome (e.g. "not
    /// found") and yields `Ok(None)`.
    pub fn run_allowing(&self, args: &[&str], allowed: i32) -> Result<Option<Vec<u8>>, GitError> {
        self.answer(args, None, allowed)
    }

    /// [`Repo::run_allowing`], with `input` given to it.
    pub(crate) fn run_with_allowing(&self, args: &[&str], input: &[u8], allowed: i32) -> Result<Option<Vec<u8>>, GitError> {
        self.answer(args, Some(input), allowed)
    }

    fn answer(&self, args: &[&str], input: Option<&[u8]>, allowed: i32) -> Result<Option<Vec<u8>>, GitError> {
        let out = self.exec(args, input)?;
        match out.status.code() {
            Some(0) => Ok(Some(out.stdout)),
            Some(c) if c == allowed => Ok(None),
            _ => Err(failed(args, &out)),
        }
    }

    /// `name = value` of the config entries whose names match `pattern` (as `git config
    /// --get-regexp` reads it).
    fn config_matching(&self, pattern: &str) -> Result<Vec<(String, String)>, GitError> {
        let said = || self.said.as_ref().map(|s| s.config.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(found) = said().and_then(|s| s.get(pattern).cloned()) {
            return Ok(found);
        }
        // Exit 1: nothing matches.
        let out = self.run_allowing(&["config", "-z", "--get-regexp", pattern], 1)?.unwrap_or_default();
        let found: Vec<(String, String)> = out
            .split(|&b| b == 0)
            .filter(|e| !e.is_empty())
            .map(|e| {
                let e = String::from_utf8_lossy(e);
                let (k, v) = e.split_once('\n').unwrap_or((&e, ""));
                (k.to_owned(), v.to_owned())
            })
            .collect();
        if let Some(mut said) = said() {
            said.insert(pattern.to_owned(), found.clone());
        }
        Ok(found)
    }

    /// Overrides for drivers set to cache their text conversion: showing a diff would
    /// otherwise write the cache (`refs/notes/textconv/*`) into the repository. Read each
    /// time: one may be set up while the app runs.
    fn textconv_cache_off(&self) -> Result<Vec<String>, GitError> {
        let found = self.config_matching(r"^diff\..*\.cachetextconv$")?;
        Ok(found.into_iter().map(|(k, _)| format!("{k}=false")).collect())
    }

    fn command(&self, args: &[&str]) -> Result<Command, GitError> {
        let converts = matches!(args.first(), Some(&("diff" | "log" | "show"))) || args.contains(&"--textconv");
        let mut cmd = Command::new(tools().git());
        cmd.arg("-C")
            .arg(&self.path)
            .args([
                "-c", "core.quotePath=false",
                "-c", "color.ui=false",
                "-c", "diff.noprefix=false",
                "-c", "diff.mnemonicPrefix=false",
                "-c", "diff.relative=false",
                // `git diff` against the working tree otherwise rewrites the index to
                // refresh stat data, even with GIT_OPTIONAL_LOCKS=0. Stat-only changes
                // still produce no patch output.
                "-c", "diff.autoRefreshIndex=false",
                // It would start a daemon, and make files in `.git` for it.
                "-c", "core.fsmonitor=false",
                // What a partial clone lacks is fetched as it is read, and git may clean up after that:
                // the objects that are in the app's directory too would go from the repository.
                "-c", "maintenance.auto=false",
                "-c", "gc.auto=0",
            ]);
        if converts {
            for c in self.textconv_cache_off()? {
                cmd.arg("-c").arg(c);
            }
        }
        for name in REPO_ENV {
            cmd.env_remove(name);
        }
        if self.offline {
            // Before git 2.45 the first says nothing to it: with no protocol allowed, it can't either.
            cmd.env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "none");
        }
        // Not for a fetch: it leaves out what it finds there, which the repository would then lack.
        if args.first() != Some(&"fetch")
            && let Some(own) = OBJECTS.get().filter(|d| d.is_dir())
        {
            cmd.env(ALSO_READ, entry(own));
        }
        cmd.args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok(cmd)
    }

    fn exec(&self, args: &[&str], input: Option<&[u8]>) -> Result<Output, GitError> {
        output(self.command(args)?, input)
    }

    /// For commands that make objects of the repository's.
    pub(crate) fn making(&self) -> Result<Making, GitError> {
        static N: AtomicU32 = AtomicU32::new(0);
        let own = OBJECTS.get().ok_or_else(|| std::io::Error::other("no folder for objects"))?;
        dv_platform::files().create_private_folders(own)?;
        Ok(Making {
            git: Repo { path: own.clone(), offline: self.offline, said: None },
            git_dir: self.git_path(&["--git-dir"])?,
            objects: entry(&self.git_path(&["--git-path", "objects"])?),
            drivers: self.config_matching(r"^merge\..*\.driver$")?.into_iter().map(|(name, _)| format!("--config-env={name}={MERGE}")).collect(),
            index: own.join(format!("index-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))),
        })
    }

    /// A command that goes on while it is written to and read from.
    pub(crate) fn piped(&self, args: &[&str]) -> Result<Child, GitError> {
        let mut cmd = self.command(args)?;
        // It runs until it is let go.
        processes().own_descriptors_only(&mut cmd);
        Ok(cmd.stdin(Stdio::piped()).stderr(Stdio::null()).spawn()?)
    }

    /// Consume stdout incrementally. `Break` ends the command early; `Continue` checks its status.
    pub(crate) fn stream<T>(
        &self,
        args: &[&str],
        pipe_input: bool,
        read: impl FnOnce(Option<ChildStdin>, BufReader<ChildStdout>) -> Result<ControlFlow<T, T>, GitError>,
    ) -> Result<ControlFlow<T, T>, GitError> {
        let mut cmd = self.command(args)?;
        if pipe_input {
            // It runs until its input ends.
            processes().own_descriptors_only(&mut cmd).stdin(Stdio::piped());
        }
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        let mut stderr = child.stderr.take().expect("piped stderr");
        std::thread::scope(|s| {
            let errors = s.spawn(move || {
                let mut bytes = Vec::new();
                (&mut stderr).take(16 * 1024).read_to_end(&mut bytes)?;
                std::io::copy(&mut stderr, &mut std::io::sink())?;
                Ok::<_, std::io::Error>(bytes)
            });
            let result = read(stdin, stdout);
            if !matches!(&result, Ok(ControlFlow::Continue(_))) {
                let _ = child.kill();
            }
            let status = child.wait();
            let stderr = errors.join().expect("git stderr thread panicked");
            let result = result?;
            let status = status?;
            if result.is_continue() && !status.success() {
                return Err(failed(args, &Output { status, stderr: stderr?, stdout: Vec::new() }));
            }
            Ok(result)
        })
    }

    /// Raw patch for `spec`, in the format `parse::parse` expects.
    pub fn diff(&self, spec: &DiffSpec) -> Result<Vec<u8>, GitError> {
        self.with_untracked(spec, &[], || self.patches(spec, &self.sides(spec), &[]))
    }

    /// [`Repo::diff`] of `paths` alone: files, or folders with all that is in them, from the top level.
    /// Each patch is as the whole diff has it. Those of other files may be among them.
    pub fn diff_of(&self, spec: &DiffSpec, paths: &[String]) -> Result<Vec<u8>, GitError> {
        // A name that isn't UTF-8 is known here only by what stands in for it.
        if paths.iter().any(|p| p.is_empty() || p.contains(char::REPLACEMENT_CHARACTER)) {
            return self.diff(spec);
        }
        self.with_untracked(spec, paths, || self.patches_of(spec, paths))
    }

    /// [`Repo::diff_of`] without the untracked files.
    fn patches_of(&self, spec: &DiffSpec, paths: &[String]) -> Result<Vec<u8>, GitError> {
        let sides = self.sides(spec);
        let patches = self.patches(spec, &sides, paths)?;
        // Git pairs a file that is gone with a new one only among those it is given.
        let one_sided = |l: &[u8]| [&b"new file mode "[..], b"deleted file mode ", b"rename from "].iter().any(|h| l.starts_with(h));
        if !patches.split(|&b| b == b'\n').any(one_sided) {
            return Ok(patches);
        }
        let asked = |name: &str| paths.iter().any(|p| is_within(name, p));
        let ours = |(from, to): &(String, String)| asked(from) || asked(to);
        let renames: BTreeSet<_> = self.renames(&sides)?.into_iter().filter(ours).collect();
        let as_in_whole = |patches: &[u8]| {
            let files = crate::parse::parse(patches).map(|d| d.files).unwrap_or_default();
            let renamed = files.into_iter().filter(|f| f.status == FileStatus::Renamed).filter_map(|f| f.old_path.zip(f.new_path));
            renamed.filter(ours).collect::<BTreeSet<_>>() == renames
        };
        if as_in_whole(&patches) {
            return Ok(patches);
        }
        let others: Vec<String> = renames.iter().flat_map(|(from, to)| [from, to]).filter(|p| !asked(p)).cloned().collect();
        if (1..=MOST_OTHERS).contains(&others.len()) {
            let patches = self.patches(spec, &sides, &[paths, &others].concat())?;
            if as_in_whole(&patches) {
                return Ok(patches);
            }
        }
        self.patches(spec, &sides, &[])
    }

    /// What `tracked` gives, and the patches of the untracked files where `spec` is about the working
    /// tree: of `paths`, or all.
    fn with_untracked(&self, spec: &DiffSpec, paths: &[String], tracked: impl FnOnce() -> Result<Vec<u8>, GitError>) -> Result<Vec<u8>, GitError> {
        if spec.target != Target::WorkingTree {
            return tracked();
        }
        std::thread::scope(|s| {
            let untracked = s.spawn(|| self.untracked_patches(paths));
            let tracked = tracked();
            let untracked = untracked.join().expect("untracked patches thread panicked");
            let mut out = tracked?;
            out.extend(untracked?);
            Ok(out)
        })
    }

    /// What `git diff` is told to compare for `spec`.
    fn sides(&self, spec: &DiffSpec) -> Vec<String> {
        let end = "--end-of-options".to_owned();
        match &spec.target {
            Target::Rev(_) => vec![end, spec.range()],
            Target::WorkingTree => {
                // One of them where there are several, as `base...branch` does: git itself refuses
                // that here, and says there is none.
                let from = if spec.merge_base { crate::repo::merge_base(self, &spec.base, "HEAD").ok().flatten() } else { None };
                match from {
                    None if spec.merge_base => vec!["--merge-base".to_owned(), end, spec.base.clone()],
                    from => vec![end, from.unwrap_or_else(|| spec.base.clone())],
                }
            }
        }
    }

    /// The patches between `sides`, of `paths` or all; untracked files are in none.
    fn patches(&self, spec: &DiffSpec, sides: &[String], paths: &[String]) -> Result<Vec<u8>, GitError> {
        let u = format!("-U{}", spec.context);
        let only = pathspecs(paths);
        let mut args = vec!["diff"];
        args.extend(PATCH_ARGS);
        args.push(&u);
        args.extend(sides.iter().map(String::as_str));
        args.push("--");
        args.extend(only.iter().map(String::as_str));
        self.run(&args)
    }

    /// The files renamed between `sides`: the old path and the new one of each.
    fn renames(&self, sides: &[String]) -> Result<Vec<(String, String)>, GitError> {
        let mut args = vec!["diff"];
        args.extend(PATCH_ARGS);
        args.extend(["--name-status", "-z", "--diff-filter=R"]);
        args.extend(sides.iter().map(String::as_str));
        args.push("--");
        let out = self.run(&args)?;
        let name = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        // Records of `R<similarity> NUL <old> NUL <new> NUL`.
        let fields: Vec<&[u8]> = out.split(|&b| b == 0).collect();
        Ok(fields.as_chunks::<3>().0.iter().map(|[_, old, new]| (name(old), name(new))).collect())
    }

    /// Patches that add every untracked, non-ignored file (of `paths`, or all), as `git diff
    /// --no-index -- /dev/null <path>` prints them minus the `index` line. Files are read here
    /// rather than with one git process each; files that can't be read show as binary.
    fn untracked_patches(&self, paths: &[String]) -> Result<Vec<u8>, GitError> {
        let top = Repo::new(self.toplevel()?);
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
        let only = pathspecs(paths);
        args.extend(only.iter().map(String::as_str));
        let list = top.run(&args)?;
        // Entries ending in `/` are nested repositories.
        let paths: Vec<&[u8]> = list.split(|&b| b == 0).filter(|p| !p.is_empty() && !p.ends_with(b"/")).collect();
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let (attrs, big) = top.attributes(&paths)?;
        let patches: Vec<Vec<u8>> = paths
            .par_iter()
            .zip(attrs.par_iter())
            .map(|(p, attr)| {
                let own = || untracked_patch(top.path(), p, attr.diff, big).unwrap_or_default();
                // Only one git would convert is looked at here: `untracked_patch` reads the rest.
                let converted = (attr.converted || attr.filtered) && {
                    let full = top.path().join(files().os_string(p));
                    // A symlink is the path it holds: nothing to convert, and what it points at isn't opened.
                    let link = full.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
                    // A filter of binary files (Git LFS) takes a while, and says nothing here.
                    !link && (attr.converted || !starts_binary(&full))
                };
                if converted { top.converted_patch(p).unwrap_or_else(|_| own()) } else { own() }
            })
            .collect();
        Ok(patches.concat())
    }

    /// The patch that adds the file at `path` (relative to `self.path()`, the top level), as git
    /// itself makes it: with the conversions its attributes ask for.
    fn converted_patch(&self, path: &[u8]) -> Result<Vec<u8>, GitError> {
        let path = std::str::from_utf8(path).unwrap_or_default();
        let args = [&["diff"], &PATCH_ARGS[..], &["--no-index", "--", "/dev/null", path]].concat();
        let out = self.exec(&args, None)?;
        // Exit 1: they differ, as they should.
        if matches!(out.status.code(), Some(0 | 1)) { Ok(out.stdout) } else { Err(failed(&args, &out)) }
    }

    /// What the repository's settings say of how lines are matched for diffs, for [`compare_files`].
    pub(crate) fn diff_settings(&self) -> Result<Vec<String>, GitError> {
        Ok(self.config_matching(r"^diff\.(algorithm|indentheuristic)$")?.into_iter().map(|(k, v)| if v.is_empty() { k } else { format!("{k}={v}") }).collect())
    }

    /// Those of `paths` whose diffs show something else than git has of them: a text conversion.
    pub(crate) fn converted(&self, paths: &[&str]) -> Result<HashSet<String>, GitError> {
        let top = Repo::new(self.toplevel()?);
        let (attributes, _) = top.attributes(&paths.iter().map(|p| p.as_bytes()).collect::<Vec<_>>())?;
        Ok(paths.iter().zip(attributes).filter(|(_, a)| a.converted).map(|(p, _)| (*p).to_owned()).collect())
    }

    /// Top level of the worktree containing `self.path()`.
    pub fn toplevel(&self) -> Result<PathBuf, GitError> {
        let said = self.said.as_ref().map(|s| &s.toplevel);
        if let Some(top) = said.and_then(OnceLock::get) {
            return Ok(top.clone());
        }
        let top = self.git_path(&["--show-toplevel"])?;
        Ok(said.map_or(top.clone(), |s| s.get_or_init(|| top).clone()))
    }

    /// The one path `git rev-parse` prints for `what`, absolute.
    pub(crate) fn git_path(&self, what: &[&str]) -> Result<PathBuf, GitError> {
        let out = self.run(&[&["rev-parse", "--path-format=absolute"], what].concat())?;
        // One line break ends it; any other is the path's own.
        Ok(PathBuf::from(files().os_string(out.strip_suffix(b"\n").unwrap_or(&out))))
    }

    /// Bytes of `path` (relative to the repository top level) at revision `rev`, or in the
    /// working tree when `rev` is None. `Ok(None)` when it doesn't exist there (or is a
    /// directory or submodule, or is reached through a symlink). A symlink reads as its target
    /// path; a file a sparse checkout leaves out as it is in the index. A file that git converts
    /// for its diffs (a text conversion, another encoding, a filter) reads as they show it.
    pub fn read_file(&self, rev: Option<&str>, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        self.read_file_up_to(u64::MAX, rev, path)
    }

    /// [`Repo::read_file`], but `None` for one of more than `most` bytes: it isn't read.
    pub fn read_file_up_to(&self, most: u64, rev: Option<&str>, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        if !is_plain(path) {
            return Ok(None);
        }
        let Some(rev) = rev else {
            let top = self.toplevel()?;
            if through_symlink(&top, path) {
                return Ok(None);
            }
            let full = top.join(path);
            let Some(content) = read_worktree_file(&full, most)? else { return self.read_left_out(path) };
            if full.is_symlink() {
                return Ok(Some(content));
            }
            let top = Repo { path: top, ..self.clone() };
            let (attrs, _) = top.attributes(&[path.as_bytes()])?;
            if !attrs.first().is_some_and(|a| a.converted || a.filtered) {
                return Ok(Some(content));
            }
            return Ok(Some(added_text(&top.converted_patch(path.as_bytes())?).unwrap_or(content)));
        };
        let Some((object, link)) = self.blobs_at(rev, &[path])?.remove(path) else { return Ok(None) };
        if most < u64::MAX && String::from_utf8_lossy(&self.run(&["cat-file", "-s", &object])?).trim().parse().is_ok_and(|size: u64| size > most) {
            return Ok(None);
        }
        self.read_blob(&object, if link { None } else { Some(path) }).map(Some)
    }

    /// [`Repo::read_file`] of each of `paths`, by path, those that are there: with a few git
    /// processes, however many files they are.
    pub fn read_files(&self, rev: Option<&str>, paths: &[String]) -> Result<HashMap<String, Vec<u8>>, GitError> {
        self.read_files_up_to(u64::MAX, rev, paths)
    }

    /// [`Repo::read_files`], without those of more than `most` bytes: they aren't read.
    pub fn read_files_up_to(&self, most: u64, rev: Option<&str>, paths: &[String]) -> Result<HashMap<String, Vec<u8>>, GitError> {
        let mut found = HashMap::new();
        // Read one by one: what git converts.
        let mut alone: Vec<&str> = Vec::new();
        let plain: Vec<&str> = paths.iter().map(String::as_str).filter(|p| is_plain(p)).collect();
        match rev {
            _ if plain.len() < 2 => alone = plain,
            Some(rev) => {
                let blobs = self.blobs_at(rev, &plain)?;
                let none = blobs.is_empty() || self.config_matching(r"^diff\..*\.textconv$")?.is_empty();
                let converted = if none { Some(HashSet::new()) } else { self.converted(&plain).ok() };
                let mut reader = (!blobs.is_empty()).then(|| crate::snapshot::Blobs::open(self)).transpose()?;
                for (path, (object, _)) in &blobs {
                    let mut content = Vec::new();
                    let as_it_is = converted.as_ref().is_some_and(|c| !c.contains(path));
                    // Nor what is too large for that.
                    let read = as_it_is && reader.as_mut().is_some_and(|r| r.read(object, &mut content).unwrap_or(false));
                    if read {
                        if content.len() as u64 <= most {
                            found.insert(path.clone(), content);
                        }
                    } else {
                        alone.extend(plain.iter().find(|p| *p == path));
                    }
                }
            }
            None => {
                let top = self.at_top()?;
                let (mut read, mut missing) = (Vec::new(), HashSet::new());
                for path in plain.into_iter().filter(|p| !through_symlink(&top.path, p)) {
                    let full = top.path.join(path);
                    match read_worktree_file(&full, most)? {
                        Some(content) if full.is_symlink() => {
                            found.insert(path.to_owned(), content);
                        }
                        Some(content) => read.push((path, content)),
                        None => {
                            missing.insert(path);
                        }
                    }
                }
                let (attrs, _) = match read.is_empty() {
                    true => Default::default(),
                    false => top.attributes(&read.iter().map(|(p, _)| p.as_bytes()).collect::<Vec<_>>())?,
                };
                for ((path, content), a) in read.into_iter().zip(attrs) {
                    if a.converted || a.filtered {
                        alone.push(path);
                    } else {
                        found.insert(path.to_owned(), content);
                    }
                }
                if !missing.is_empty() {
                    // Those that a sparse checkout leaves out: `S SP <path>`.
                    let args = [&["--literal-pathspecs", "ls-files", "-z", "-t", "--"][..], &missing.iter().copied().collect::<Vec<_>>()].concat();
                    let out = top.run(&args)?;
                    let left_out = out.split(|&b| b == 0).filter_map(|r| std::str::from_utf8(r.strip_prefix(b"S ")?).ok());
                    alone.extend(left_out.filter_map(|p| missing.get(p)));
                }
            }
        }
        let read = |p: &&str| self.read_file_up_to(most, rev, p).transpose().map(|r| r.map(|content| ((*p).to_owned(), content)));
        found.extend(alone.par_iter().filter_map(read).collect::<Result<Vec<_>, _>>()?);
        Ok(found)
    }

    /// The files `paths` have at revision `rev`, by path: the object of each, and whether it is a
    /// symlink.
    fn blobs_at(&self, rev: &str, paths: &[&str]) -> Result<HashMap<String, (String, bool)>, GitError> {
        // ls-tree tells "missing" (no output) from a bad revision (an error) without parsing
        // messages; literal pathspecs from the top level match exactly these paths.
        let args = [&["--literal-pathspecs", "ls-tree", "-z", "--full-tree", "--end-of-options", rev, "--"], paths].concat();
        let out = self.run(&args)?;
        let asked: HashSet<&str> = paths.iter().copied().collect();
        // `<mode> SP <type> SP <object> TAB <path>` NUL-terminated.
        let blob = |rec: &[u8]| {
            let (meta, path) = std::str::from_utf8(rec).ok()?.split_once('\t')?;
            let mut meta = meta.split(' ');
            let (mode, kind, object) = (meta.next()?, meta.next()?, meta.next()?);
            // Of a folder named with a slash, what is in it is listed.
            (kind == "blob" && asked.contains(path)).then(|| (path.to_owned(), (object.to_owned(), mode == "120000")))
        };
        Ok(out.split(|&b| b == 0).filter_map(blob).collect())
    }

    /// The content of `blob`, as diffs show a file of it at `path`.
    pub(crate) fn read_blob(&self, blob: &str, path: Option<&str>) -> Result<Vec<u8>, GitError> {
        match path {
            Some(path) => self.run(&["cat-file", "--textconv", &format!("--path={path}"), blob]),
            None => self.run(&["cat-file", "blob", blob]),
        }
    }

    /// Bytes of a file that a sparse checkout leaves out of the working tree; `None` for one
    /// that is simply gone.
    fn read_left_out(&self, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        let top = Repo::new(self.toplevel()?);
        let out = top.run(&["--literal-pathspecs", "ls-files", "-z", "-t", "-s", "--", path])?;
        // `<tag> SP <mode> SP <object> SP <stage> TAB <path>` NUL-terminated; S: skip-worktree.
        let blob = out.split(|&b| b == 0).find_map(|rec| {
            let tab = rec.iter().position(|&b| b == b'\t')?;
            let mut meta = rec[..tab].split(|&b| b == b' ');
            let (tag, mode, object) = (meta.next()?, meta.next()?, meta.next()?);
            (tag == b"S" && mode.starts_with(b"1") && mode != b"160000" && &rec[tab + 1..] == path.as_bytes()).then_some((object, mode == b"120000"))
        });
        blob.map(|(b, link)| self.read_blob(&String::from_utf8_lossy(b), if link { None } else { Some(path) })).transpose()
    }

    /// Paths of every file of revision `rev`, or of the working tree when `rev` is None (tracked
    /// and untracked, without ignored ones), sorted. Submodules are left out.
    pub fn list_files(&self, rev: Option<&str>) -> Result<Vec<String>, GitError> {
        let text = |p: &[u8]| std::str::from_utf8(p).ok().map(str::to_owned);
        let Some(rev) = rev else {
            let top = Repo::new(self.toplevel()?);
            let out = top.run(&["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--deduplicate"])?;
            // The index also has files deleted since, and submodules (directories here).
            let mut linked: HashMap<String, bool> = HashMap::new();
            let mut is_file = |p: &String| {
                let dir = p.rsplit_once('/').map_or("", |(dir, _)| dir);
                let linked = match linked.get(dir) {
                    Some(&l) => l,
                    None => *linked.entry(dir.to_owned()).or_insert_with(|| through_symlink(top.path(), p)),
                };
                !linked && top.path().join(p).symlink_metadata().is_ok_and(|m| !m.is_dir())
            };
            let mut files: Vec<String> = out.split(|&b| b == 0).filter(|p| !p.is_empty()).filter_map(text).filter(|p| is_file(p)).collect();
            files.sort();
            return Ok(files);
        };
        let out = self.run(&["ls-tree", "-r", "-z", "--full-tree", "--end-of-options", rev])?;
        // `<mode> SP <type> SP <object> TAB <path>` NUL-terminated.
        Ok(out
            .split(|&b| b == 0)
            .filter_map(|rec| {
                let tab = rec.iter().position(|&b| b == b'\t')?;
                (rec[..tab].split(|&b| b == b' ').nth(1)? == b"blob").then(|| text(&rec[tab + 1..])).flatten()
            })
            .collect())
    }

    /// What the attributes of each path (relative to `self.path()`) say about its diffs, and the
    /// size from which files are compared as binary without a look.
    fn attributes(&self, paths: &[&[u8]]) -> Result<(Vec<Attributes>, u64), GitError> {
        let mut input = Vec::with_capacity(paths.iter().map(|p| p.len() + 1).sum());
        for p in paths {
            input.extend_from_slice(p);
            input.push(0);
        }
        let set = self.config_matching(r"^(diff\..*\.(textconv|binary)|filter\..*\.(clean|process)|core\.bigfilethreshold)$")?;
        // `diff.<driver>.binary` → `diff.<driver>`: the ones that do something.
        let configured: HashSet<&str> = set.iter().filter_map(|(k, _)| Some(k.rsplit_once('.')?.0)).collect();
        let does = |section: &str, value: &[u8]| configured.contains(&*format!("{section}.{}", String::from_utf8_lossy(value)));
        let big = set.iter().rev().find(|(k, _)| k == "core.bigfilethreshold").and_then(|(_, v)| size(v)).unwrap_or(BIG_FILE_THRESHOLD);
        let args = ["check-attr", "-z", "--stdin", "diff", "filter", "working-tree-encoding", "ident"];
        let out = self.exec(&args, Some(&input))?;
        if !out.status.success() {
            return Err(failed(&args, &out));
        }
        // Records of `<path> NUL <attribute> NUL <value> NUL`, four per input path, in order.
        let fields: Vec<&[u8]> = out.stdout.split(|&b| b == 0).collect();
        let attrs = paths
            .iter()
            .enumerate()
            .map(|(i, p)| match fields.get(i * 12..i * 12 + 12) {
                Some([path, _, diff, _, _, filter, _, _, encoding, _, _, ident]) if path == p => Attributes {
                    diff: match *diff {
                        b"set" => DiffAttr::Text,
                        b"unset" => DiffAttr::Binary,
                        _ => DiffAttr::Auto,
                    },
                    converted: does("diff", diff) || !matches!(*encoding, b"unspecified" | b"unset" | b"set") || *ident == b"set",
                    filtered: does("filter", filter),
                },
                _ => Attributes { diff: DiffAttr::Auto, converted: false, filtered: false },
            })
            .collect();
        Ok((attrs, big))
    }
}

/// The patch between two files in `dir`, a folder outside of any repository, as they are: with nothing
/// converted, whatever git's own settings say. `settings` are for this one.
pub(crate) fn compare_files(dir: &Path, [from, to]: [&str; 2], settings: &[String], args: &[&str]) -> Result<Vec<u8>, GitError> {
    let mut all = vec!["-c", "core.autocrlf=false", "-c", "core.attributesFile=/dev/null"];
    all.extend(settings.iter().flat_map(|s| ["-c", s.as_str()]));
    all.push("diff");
    all.extend(PATCH_ARGS);
    // That they are text is known.
    all.extend(["--no-textconv", "--text"]);
    all.extend(args);
    all.extend(["--no-index", "--", from, to]);
    let mut cmd = Repo::new(dir).command(&all)?;
    cmd.env("GIT_ATTR_NOSYSTEM", "1").env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap_or(dir));
    let out = output(cmd, None)?;
    // Exit 1: they differ.
    if matches!(out.status.code(), Some(0 | 1)) { Ok(out.stdout) } else { Err(failed(&all, &out)) }
}

/// Runs `cmd` to its end, with `input`.
fn output(mut cmd: Command, input: Option<&[u8]>) -> Result<Output, GitError> {
    let Some(input) = input else {
        return Ok(cmd.output()?);
    };
    cmd.stdin(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    // Write from another thread: git may fill the stdout pipe before it has read
    // all of its input.
    let out = std::thread::scope(|s| {
        let writer = s.spawn(move || stdin.write_all(input));
        let out = child.wait_with_output();
        // A write error (git exited early) shows up in the exit status.
        let _ = writer.join();
        out
    })?;
    Ok(out)
}

/// Git making objects from those of a repository: what is new goes to the app's own directory, and
/// nothing to the repository, where git only renews the time of what it would have made again. It
/// has an index of its own, and runs none of the repository's hooks, filters and merge drivers.
pub(crate) struct Making {
    git: Repo,
    git_dir: PathBuf,
    objects: OsString,
    index: PathBuf,
    /// Settings that have [`MERGE`] run instead of the repository's merge drivers.
    drivers: Vec<String>,
}

/// The variable with the command that merges a file as git itself does with `-X theirs`.
const MERGE: &str = "DV_MERGE";

impl Making {
    /// What `args` print; of a merge, also with conflicts.
    pub(crate) fn run(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, GitError> {
        const SET: [&str; 16] = [
            // The files' own attributes are looked for in the directory git runs in.
            "-c", "core.attributesFile=/dev/null",
            "-c", "core.hooksPath=/dev/null",
            "-c", "core.splitIndex=false",
            "-c", "core.sparseCheckout=false",
            "-c", "merge.renames=true",
            "-c", "merge.directoryRenames=true",
            "-c", "merge.default=text",
            "-c", "merge.renormalize=false",
        ];
        let drivers: Vec<&str> = self.drivers.iter().map(String::as_str).collect();
        let mut cmd = self.git.command(&[&SET, &*drivers, args].concat())?;
        cmd.env(MERGE, "git merge-file -q --theirs %A %O %B");
        // At the top of a working tree of its own: paths are relative to where git runs.
        cmd.env("GIT_DIR", &self.git_dir).env("GIT_WORK_TREE", self.git.path());
        cmd.env("GIT_INDEX_FILE", &self.index).env("GIT_OBJECT_DIRECTORY", self.git.path()).env(ALSO_READ, &self.objects);
        // The same commit each time it is made.
        for who in ["AUTHOR", "COMMITTER"] {
            cmd.env(format!("GIT_{who}_NAME"), "dv").env(format!("GIT_{who}_EMAIL"), "dv").env(format!("GIT_{who}_DATE"), "@0 +0000");
        }
        let out = output(cmd, input)?;
        let conflicts = args.first() == Some(&"merge-tree") && out.status.code() == Some(1);
        if out.status.success() || conflicts { Ok(out.stdout) } else { Err(failed(args, &out)) }
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        std::fs::remove_file(&self.index).ok();
    }
}

/// git's version if it is older than what is [`NEEDED`], as `git --version` says it (`git version
/// 2.39.5 (Apple Git-154)`).
fn too_old(says: &str) -> Option<String> {
    let version = says.trim().strip_prefix("git version ")?.split(' ').next()?;
    let mut parts = version.split('.').map_while(|p| p.parse::<u32>().ok());
    ((parts.next()?, parts.next()?) < NEEDED).then(|| version.to_owned())
}

fn failed(args: &[&str], out: &Output) -> GitError {
    // An option it doesn't know, or a field of a format.
    if out.status.code() == Some(129) || out.stderr.starts_with(b"fatal: unknown field name") {
        let says = Command::new(tools().git()).arg("--version").output();
        if let Some(version) = says.ok().and_then(|out| too_old(&String::from_utf8_lossy(&out.stdout))) {
            return GitError::TooOld(version);
        }
    }
    GitError::Failed {
        args: args.join(" "),
        status: out.status.to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
    }
}

/// Whether the file `path` is `wanted`, or lies in that folder (empty: the top one).
pub fn is_within(path: &str, wanted: &str) -> bool {
    wanted.is_empty() || path.strip_prefix(wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `paths` from the top level, as they are: a `*` in one is a `*`.
fn pathspecs(paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| format!(":(top,literal){p}")).collect()
}

/// Whether `path` is a plain relative one: nothing outside the worktree, no `.`/`..` tricks.
fn is_plain(path: &str) -> bool {
    !path.is_empty() && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Whether one of the folders of `path` (relative to `top`) is a symlink: what is there isn't
/// in the repository, and may be outside of it.
fn through_symlink(top: &Path, path: &str) -> bool {
    let folders = Path::new(path).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty());
    folders.into_iter().any(|p| top.join(p).symlink_metadata().is_ok_and(|m| m.is_symlink()))
}

/// A working-tree file's bytes (a symlink's target path); `None` if it is missing or not a file.
fn read_worktree_file(full: &Path, most: u64) -> Result<Option<Vec<u8>>, GitError> {
    let read = || -> std::io::Result<Option<Vec<u8>>> {
        let meta = std::fs::symlink_metadata(full)?;
        if meta.file_type().is_symlink() {
            Ok(Some(std::fs::read_link(full)?.into_os_string().into_encoded_bytes()))
        } else if meta.is_file() {
            // A pipe put there since would wait for a writer: only the file checked is read.
            read_regular(full, most)
        } else {
            Ok(None)
        }
    };
    match read() {
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(None),
        Err(source) => Err(GitError::Read { path: full.to_owned(), source }),
        Ok(content) => Ok(content),
    }
}

/// What a file's attributes say about its diffs.
#[derive(Clone, Copy, Debug)]
struct Attributes {
    diff: DiffAttr,
    /// Its diffs show something else than the file has: a driver's text conversion (or its word
    /// on what is binary), another encoding, `$Id$`.
    converted: bool,
    /// A filter changes it on its way into git.
    filtered: bool,
}

/// A size in git's settings: a number, or one with `k`, `m` or `g`.
fn size(value: &str) -> Option<u64> {
    let digits = value.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = match value[digits.len()..].to_ascii_lowercase().as_str() {
        "" => 0,
        "k" => 10,
        "m" => 20,
        "g" => 30,
        _ => return None,
    };
    digits.parse::<u64>().ok()?.checked_shl(unit)
}

/// Whether the file looks binary by its start, as git tells.
fn starts_binary(path: &Path) -> bool {
    let mut start = Vec::new();
    let read = open_regular(path).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, BINARY_PROBE as u64), &mut start));
    read.is_ok() && start.contains(&0)
}

/// The regular file at `path`, open to read: a symlink or anything else there (a pipe, which
/// would wait for a writer) fails instead.
fn open_regular(path: &Path) -> std::io::Result<std::fs::File> {
    // `path` is from the physical top level: a folder made a link since it was checked is refused
    // too, as the snapshot's reads refuse it.
    let file = files().open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    Ok(file)
}

/// The bytes of the regular file at `path`, read from it as opened ([`open_regular`]); `None` if there
/// are more than `most`.
fn read_regular(path: &Path, most: u64) -> std::io::Result<Option<Vec<u8>>> {
    let file = open_regular(path)?;
    if file.metadata()?.len() > most {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, most.saturating_add(1)), &mut bytes)?;
    Ok((bytes.len() as u64 <= most).then_some(bytes))
}

/// The content that `patch`, one new file's, adds; `None` for one that is binary.
fn added_text(patch: &[u8]) -> Option<Vec<u8>> {
    let diff = crate::parse::parse(patch).ok()?;
    let mut out = Vec::new();
    for l in &diff.lines {
        if l.kind == crate::model::LineKind::NoNewline {
            out.pop();
            continue;
        }
        out.extend_from_slice(diff.line_text(l).as_bytes());
        out.extend_from_slice(if l.cr { b"\r\n" } else { b"\n" });
    }
    (!diff.files.iter().any(|f| f.binary)).then_some(out)
}

/// How the `diff` gitattribute classifies a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffAttr {
    /// `diff`: always text.
    Text,
    /// `-diff` (or `binary`): always binary.
    Binary,
    /// Unspecified or a diff driver: decided by content.
    Auto,
}

/// git compares files larger than this (`core.bigFileThreshold`'s default) as binary
/// without looking at them.
const BIG_FILE_THRESHOLD: u64 = 512 << 20;
/// git looks for a NUL byte in this many leading bytes to detect binary content.
const BINARY_PROBE: usize = 8000;

/// Whether git takes `content` for binary, unless its attributes say.
pub fn is_binary(content: &[u8]) -> bool {
    content[..content.len().min(BINARY_PROBE)].contains(&0)
}

/// Reads `path`; with `probe`, only the start of a file that is binary by that.
fn read_probing(path: &Path, probe: bool) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut file = open_regular(path)?;
    let mut content = Vec::new();
    if probe {
        Read::take(&mut file, BINARY_PROBE as u64).read_to_end(&mut content)?;
        if content.contains(&0) {
            return Ok(content);
        }
    }
    file.read_to_end(&mut content)?;
    Ok(content)
}

/// The patch adding untracked file `path` (relative to `top`); `None` if it is gone or
/// isn't a regular file or symlink. A file that can't be read shows as binary.
fn untracked_patch(top: &Path, path: &[u8], attr: DiffAttr, big: u64) -> Option<Vec<u8>> {
    let full = top.join(files().os_string(path));
    let meta = std::fs::symlink_metadata(&full).ok()?;
    let (mode, content): (&str, Option<Vec<u8>>) = if meta.file_type().is_symlink() {
        ("120000", Some(std::fs::read_link(&full).ok()?.into_os_string().into_encoded_bytes()))
    } else if meta.is_file() {
        let mode = if files().owner_can_run(&meta) { "100755" } else { "100644" };
        // Content that would only be reported as binary isn't read.
        let binary = attr == DiffAttr::Binary || (attr == DiffAttr::Auto && meta.len() > big);
        if binary && meta.len() > 0 {
            (mode, None)
        } else {
            (mode, read_probing(&full, attr == DiffAttr::Auto).ok())
        }
    } else {
        return None;
    };

    let mut out = Vec::with_capacity(content.as_ref().map_or(0, Vec::len) + 2 * path.len() + 100);
    out.extend_from_slice(b"diff --git ");
    push_quoted(&mut out, b"a/", path);
    out.push(b' ');
    push_quoted(&mut out, b"b/", path);
    out.extend_from_slice(b"\nnew file mode ");
    out.extend_from_slice(mode.as_bytes());
    out.push(b'\n');

    // An empty file shows no content change, not even "Binary files ... differ".
    if content.as_ref().is_some_and(Vec::is_empty) {
        return Some(out);
    }
    let binary = match (attr, &content) {
        (_, None) | (DiffAttr::Binary, _) => true,
        (DiffAttr::Text, _) => false,
        (DiffAttr::Auto, Some(c)) => is_binary(c),
    };
    let content = content.unwrap_or_default();
    if binary {
        out.extend_from_slice(b"Binary files /dev/null and ");
        push_quoted(&mut out, b"b/", path);
        out.extend_from_slice(b" differ\n");
        return Some(out);
    }

    out.extend_from_slice(b"--- /dev/null\n+++ ");
    push_quoted(&mut out, b"b/", path);
    // git appends a tab to names containing a space (quoting leaves spaces alone).
    if path.contains(&b' ') {
        out.push(b'\t');
    }
    let body = content.strip_suffix(b"\n");
    let lines = body.unwrap_or(&content).split(|&b| b == b'\n');
    let count = lines.clone().count();
    if count == 1 {
        out.extend_from_slice(b"\n@@ -0,0 +1 @@\n");
    } else {
        out.extend_from_slice(format!("\n@@ -0,0 +1,{count} @@\n").as_bytes());
    }
    for line in lines {
        out.push(b'+');
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    if body.is_none() {
        out.extend_from_slice(b"\\ No newline at end of file\n");
    }
    Some(out)
}

/// Appends `prefix` + `path` as git prints names with `core.quotePath=false`: verbatim,
/// unless the path contains `"`, `\` or a control character; then C-quoted.
fn push_quoted(out: &mut Vec<u8>, prefix: &[u8], path: &[u8]) {
    let must_quote = |b: u8| b < 0x20 || b == b'"' || b == b'\\' || b == 0x7f;
    if !path.iter().any(|&b| must_quote(b)) {
        out.extend_from_slice(prefix);
        out.extend_from_slice(path);
        return;
    }
    out.push(b'"');
    out.extend_from_slice(prefix);
    for &b in path {
        let esc: &[u8] = match b {
            0x07 => b"\\a",
            0x08 => b"\\b",
            b'\t' => b"\\t",
            b'\n' => b"\\n",
            0x0b => b"\\v",
            0x0c => b"\\f",
            b'\r' => b"\\r",
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            b if must_quote(b) => {
                out.extend_from_slice(&[b'\\', b'0' + (b >> 6), b'0' + ((b >> 3) & 7), b'0' + (b & 7)]);
                continue;
            }
            b => {
                out.push(b);
                continue;
            }
        };
        out.extend_from_slice(esc);
    }
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_says_why_in_a_line() {
        let failed = |stderr: &str| GitError::Failed { args: "fetch origin".into(), status: "exit status: 128".into(), stderr: stderr.into() };
        let after = "fatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.";
        let cases = [
            (format!("fatal: '/x/r.git' does not appear to be a git repository\n{after}"), "'/x/r.git' does not appear to be a git repository"),
            (format!("git@github.com: Permission denied (publickey).\n{after}"), "git@github.com: Permission denied (publickey)."),
            ("warning: redirecting to https://h/r.git/\nfatal: unable to access 'https://h/r.git/': Could not resolve host: h".into(), "unable to access 'https://h/r.git/': Could not resolve host: h"),
            ("hint: see git help\nerror: cannot lock ref 'refs/remotes/origin/a'".into(), "cannot lock ref 'refs/remotes/origin/a'"),
        ];
        for (stderr, why) in cases {
            assert_eq!(failed(&stderr).reason(), why);
        }
        assert_eq!(failed("warning: only this").reason(), "git fetch origin failed (exit status: 128): warning: only this");
        assert_eq!(GitError::NoTracking("up".into()).reason(), "up is set up to fetch into local branches, not refs/remotes");
    }

    /// What is read of it later asks again.
    #[test]
    fn one_read_asks_for_settings_once() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo::new(dir.path());
        repo.run(&["init", "-q"]).unwrap();
        let set = |value: &str| repo.run(&["config", "diff.x.textconv", value]).unwrap();
        let said = |repo: &Repo| repo.config_matching(r"^diff\..*\.textconv$").unwrap().remove(0).1;
        set("one");
        let read = repo.for_one_read();
        assert_eq!((said(&read), read.toplevel().unwrap()), ("one".into(), dir.path().canonicalize().unwrap()));
        set("two");
        assert_eq!((said(&read), said(&read.at_top().unwrap()), said(&repo), said(&read.for_one_read())), ("one".into(), "one".into(), "two".into(), "two".into()));
        assert_eq!(read.toplevel().unwrap(), repo.toplevel().unwrap());
    }

    /// As when a folder became a link after it was checked: what it points at isn't read.
    #[test]
    fn a_file_through_a_linked_folder_isnt_read() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        std::fs::create_dir(top.join("real")).unwrap();
        std::fs::write(top.join("real/f"), "x").unwrap();
        std::os::unix::fs::symlink("real", top.join("link")).unwrap();
        assert_eq!(read_regular(&top.join("real/f"), 1).unwrap().unwrap(), b"x");
        assert!(read_regular(&top.join("link/f"), 1).is_err());
    }

    #[test]
    fn a_pipe_is_refused_without_waiting_for_a_writer() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(read_regular(&pipe, 1).is_err()).ok());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(true));
    }

    fn quoted(p: &[u8]) -> String {
        let mut out = Vec::new();
        push_quoted(&mut out, b"b/", p);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn quoting_matches_git() {
        assert_eq!(quoted("plain/ünï cödé.txt".as_bytes()), "b/plain/ünï cödé.txt");
        assert_eq!(quoted(b"q\"uote"), r#""b/q\"uote""#);
        assert_eq!(quoted(b"a\\b\tc\nd\x01e\x7ff\x1b"), r#""b/a\\b\tc\nd\001e\177f\033""#);
        assert_eq!(quoted(b"\x07\x08\x0b\x0c\r"), r#""b/\a\b\v\f\r""#);
    }

    #[test]
    fn untracked_patch_shapes() {
        // Physical, as git's top level is (the temporary folder is behind a link on macOS).
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("dv-core-untracked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("two"), "a\nb\n").unwrap();
        std::fs::write(dir.join("nonl"), "a").unwrap();
        std::fs::write(dir.join("bin"), b"\0").unwrap();
        let patch = |p: &str, attr| String::from_utf8(untracked_patch(&dir, p.as_bytes(), attr, BIG_FILE_THRESHOLD).unwrap()).unwrap();
        assert_eq!(
            patch("two", DiffAttr::Auto),
            "diff --git a/two b/two\nnew file mode 100644\n--- /dev/null\n+++ b/two\n@@ -0,0 +1,2 @@\n+a\n+b\n"
        );
        assert_eq!(
            patch("nonl", DiffAttr::Auto),
            "diff --git a/nonl b/nonl\nnew file mode 100644\n--- /dev/null\n+++ b/nonl\n@@ -0,0 +1 @@\n+a\n\\ No newline at end of file\n"
        );
        assert_eq!(
            patch("bin", DiffAttr::Auto),
            "diff --git a/bin b/bin\nnew file mode 100644\nBinary files /dev/null and b/bin differ\n"
        );
        assert_eq!(
            patch("two", DiffAttr::Binary),
            "diff --git a/two b/two\nnew file mode 100644\nBinary files /dev/null and b/two differ\n"
        );
        assert!(untracked_patch(&dir, b"missing", DiffAttr::Auto, BIG_FILE_THRESHOLD).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_git_that_is_too_old_is_known_by_its_version() {
        for (says, old) in [("git version 2.34.1\n", Some("2.34.1")), ("git version 2.39.5 (Apple Git-154)\n", Some("2.39.5")), ("git version 2.43.0", None), ("git version 3.0.rc1", None), ("hub 1", None)] {
            assert_eq!(too_old(says).as_deref(), old, "{says}");
        }
        assert_eq!(GitError::TooOld("2.34.1".into()).reason(), "git 2.43 or newer is needed, and this is 2.34.1");
    }
}

//! Read-only access to a repository through the `git` CLI.

use rayon::prelude::*;
use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, OnceLock};

/// Why a git operation failed.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// git could not be started.
    #[error("failed to run git: {0}")]
    Spawn(#[from] std::io::Error),
    /// git exited with an unexpected status (or printed unexpected output).
    #[error("git {args} failed ({status}): {stderr}")]
    Failed { args: String, status: String, stderr: String },
    /// A working-tree file could not be read.
    #[error("failed to read {}: {source}", path.display())]
    Read { path: PathBuf, source: std::io::Error },
}

/// Flags of every command that produces patches for `parse::parse` (`git diff`, `git log -p`):
/// one format and the same rename detection regardless of the user's config.
pub(crate) const PATCH_ARGS: [&str; 6] =
    ["--no-color", "--no-ext-diff", "--find-renames", "--src-prefix=a/", "--dst-prefix=b/", "--submodule=short"];

/// The new side of a diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A revision: branch, remote-tracking ref, tag or sha.
    Rev(String),
    /// The working tree of `Repo::path()`: tracked changes (staged and unstaged) plus untracked files.
    WorkingTree,
}

/// What to compare: `base...target` (from their merge base) or `base..target` (direct).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffSpec {
    /// Old side: a revision.
    pub base: String,
    /// New side.
    pub target: Target,
    /// Compare from the merge base of `base` and `target` (`...`) rather than `base` itself.
    pub merge_base: bool,
    /// Lines of context around changes.
    pub context: u32,
}

impl DiffSpec {
    /// `base...target` with 3 lines of context.
    pub fn merge_base(base: &str, target: &str) -> Self {
        DiffSpec { base: base.into(), target: Target::Rev(target.into()), merge_base: true, context: 3 }
    }

    /// `base..target` with 3 lines of context.
    pub fn direct(base: &str, target: &str) -> Self {
        DiffSpec { base: base.into(), target: Target::Rev(target.into()), merge_base: false, context: 3 }
    }

    /// `base` against the working tree, from their merge base (`merge_base`) or directly.
    pub fn working_tree(base: &str, merge_base: bool) -> Self {
        DiffSpec { base: base.into(), target: Target::WorkingTree, merge_base, context: 3 }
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
    /// `diff.<driver>.cachetextconv=false` for each driver set to cache (read once).
    no_textconv_cache: Arc<OnceLock<Vec<String>>>,
}

impl Repo {
    /// The repository containing `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Repo { path: path.into(), no_textconv_cache: Arc::default() }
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

    /// Like [`Repo::run`], but exit code `allowed` is an expected outcome (e.g. "not
    /// found") and yields `Ok(None)`.
    pub fn run_allowing(&self, args: &[&str], allowed: i32) -> Result<Option<Vec<u8>>, GitError> {
        let out = self.exec(args, None)?;
        match out.status.code() {
            Some(0) => Ok(Some(out.stdout)),
            Some(c) if c == allowed => Ok(None),
            _ => Err(failed(args, &out)),
        }
    }

    /// `name = value` of the config entries whose names match `pattern` (as `git config
    /// --get-regexp` reads it); `bool` gives the values as `true` or `false`.
    fn config_matching(&self, pattern: &str, bool: bool) -> Result<Vec<(String, String)>, GitError> {
        let mut args = vec!["config", "-z"];
        if bool {
            args.push("--type=bool");
        }
        args.extend(["--get-regexp", pattern]);
        // Exit 1: nothing matches.
        let out = self.run_allowing(&args, 1)?.unwrap_or_default();
        Ok(out
            .split(|&b| b == 0)
            .filter(|e| !e.is_empty())
            .map(|e| {
                let e = String::from_utf8_lossy(e);
                let (k, v) = e.split_once('\n').unwrap_or((&e, ""));
                (k.to_owned(), v.to_owned())
            })
            .collect())
    }

    /// Overrides for drivers set to cache their text conversion: showing a diff would
    /// otherwise write the cache (`refs/notes/textconv/*`) into the repository.
    fn textconv_cache_off(&self) -> &[String] {
        self.no_textconv_cache.get_or_init(|| {
            let found = self.config_matching(r"^diff\..*\.cachetextconv$", false).unwrap_or_default();
            found.into_iter().map(|(k, _)| format!("{k}=false")).collect()
        })
    }

    fn exec(&self, args: &[&str], input: Option<&[u8]>) -> Result<Output, GitError> {
        let patches = matches!(args.first(), Some(&("diff" | "log" | "show")));
        let mut cmd = Command::new("git");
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
            ]);
        if patches {
            for c in self.textconv_cache_off() {
                cmd.arg("-c").arg(c);
            }
        }
        cmd.args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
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

    /// Raw patch for `spec`, in the format `parse::parse` expects.
    pub fn diff(&self, spec: &DiffSpec) -> Result<Vec<u8>, GitError> {
        let u = format!("-U{}", spec.context);
        let range = spec.range();
        let mut args = vec!["diff"];
        args.extend(PATCH_ARGS);
        args.push(&u);
        match &spec.target {
            Target::Rev(_) => {
                args.extend(["--end-of-options", &range, "--"]);
                self.run(&args)
            }
            Target::WorkingTree => {
                if spec.merge_base {
                    args.push("--merge-base");
                }
                args.extend(["--end-of-options", &spec.base, "--"]);
                std::thread::scope(|s| {
                    let untracked = s.spawn(|| self.untracked_patches());
                    let tracked = self.run(&args);
                    let untracked = untracked.join().expect("untracked patches thread panicked");
                    let mut out = tracked?;
                    out.extend(untracked?);
                    Ok(out)
                })
            }
        }
    }

    /// Patches that add every untracked, non-ignored file, as `git diff --no-index --
    /// /dev/null <path>` prints them minus the `index` line. Files are read here rather
    /// than with one git process each; files that can't be read show as binary.
    fn untracked_patches(&self) -> Result<Vec<u8>, GitError> {
        let top = Repo::new(self.toplevel()?);
        let list = top.run(&["ls-files", "--others", "--exclude-standard", "-z"])?;
        // Entries ending in `/` are nested repositories.
        let paths: Vec<&[u8]> = list.split(|&b| b == 0).filter(|p| !p.is_empty() && !p.ends_with(b"/")).collect();
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let attrs = top.diff_attributes(&paths)?;
        let patches: Vec<Vec<u8>> = paths
            .par_iter()
            .zip(attrs.par_iter())
            .map(|(p, attr)| untracked_patch(top.path(), p, *attr).unwrap_or_default())
            .collect();
        Ok(patches.concat())
    }

    /// Top level of the worktree containing `self.path()`.
    fn toplevel(&self) -> Result<PathBuf, GitError> {
        let top = self.run(&["rev-parse", "--show-toplevel"])?;
        Ok(PathBuf::from(OsStr::from_bytes(top.strip_suffix(b"\n").unwrap_or(&top))))
    }

    /// Bytes of `path` (relative to the repository top level) at revision `rev`, or in the
    /// working tree when `rev` is None. `Ok(None)` when it doesn't exist there (or is a
    /// directory or submodule). A symlink reads as its target path, as diffs show it. No
    /// filters run: a revision gives the blob as stored, the working tree the file as on disk.
    pub fn read_file(&self, rev: Option<&str>, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        // Only plain relative paths: nothing outside the worktree, no `.`/`..` tricks.
        if path.is_empty() || !Path::new(path).components().all(|c| matches!(c, Component::Normal(_))) {
            return Ok(None);
        }
        let Some(rev) = rev else {
            return read_worktree_file(&self.toplevel()?.join(path));
        };
        // ls-tree tells "missing" (no output) from a bad revision (an error) without parsing
        // messages; literal pathspecs from the top level match exactly this path.
        let args = ["--literal-pathspecs", "ls-tree", "-z", "--full-tree", "--end-of-options", rev, "--", path];
        let out = self.run(&args)?;
        // `<mode> SP <type> SP <object> TAB <path>` NUL-terminated.
        let blob = out.split(|&b| b == 0).find_map(|rec| {
            let tab = rec.iter().position(|&b| b == b'\t')?;
            let mut meta = rec[..tab].split(|&b| b == b' ');
            let (_, kind, object) = (meta.next()?, meta.next()?, meta.next()?);
            (&rec[tab + 1..] == path.as_bytes() && kind == b"blob").then_some(object)
        });
        let Some(blob) = blob else {
            return Ok(None);
        };
        self.run(&["cat-file", "blob", &String::from_utf8_lossy(blob)]).map(Some)
    }

    /// Paths of every file of revision `rev`, or of the working tree when `rev` is None (tracked
    /// and untracked, without ignored ones), sorted. Submodules are left out.
    pub fn list_files(&self, rev: Option<&str>) -> Result<Vec<String>, GitError> {
        let text = |p: &[u8]| std::str::from_utf8(p).ok().map(str::to_owned);
        let Some(rev) = rev else {
            let top = Repo::new(self.toplevel()?);
            let out = top.run(&["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--deduplicate"])?;
            // The index also has files deleted since, and submodules (directories here).
            let is_file = |p: &String| top.path().join(p).symlink_metadata().is_ok_and(|m| !m.is_dir());
            let mut files: Vec<String> = out.split(|&b| b == 0).filter(|p| !p.is_empty()).filter_map(text).filter(is_file).collect();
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

    /// The `diff` attribute of each path (relative to `self.path()`), which decides
    /// whether git treats a file as binary.
    fn diff_attributes(&self, paths: &[&[u8]]) -> Result<Vec<DiffAttr>, GitError> {
        let mut input = Vec::with_capacity(paths.iter().map(|p| p.len() + 1).sum());
        for p in paths {
            input.extend_from_slice(p);
            input.push(0);
        }
        // Named diff drivers that declare their files binary.
        let binary_drivers: Vec<String> = self
            .config_matching(r"^diff\..*\.binary$", true)?
            .into_iter()
            .filter(|(_, v)| v == "true")
            .filter_map(|(k, _)| Some(k.strip_prefix("diff.")?.strip_suffix(".binary")?.to_owned()))
            .collect();
        let args = ["check-attr", "-z", "--stdin", "diff"];
        let out = self.exec(&args, Some(&input))?;
        if !out.status.success() {
            return Err(failed(&args, &out));
        }
        // Records of `<path> NUL diff NUL <value> NUL`, one per input path, in order.
        let fields: Vec<&[u8]> = out.stdout.split(|&b| b == 0).collect();
        Ok(paths
            .iter()
            .enumerate()
            .map(|(i, p)| match fields.get(i * 3..i * 3 + 3) {
                Some([path, _, value]) if path == p => match *value {
                    b"set" => DiffAttr::Text,
                    b"unset" => DiffAttr::Binary,
                    b"unspecified" => DiffAttr::Auto,
                    driver if binary_drivers.iter().any(|d| d.as_bytes() == driver) => DiffAttr::Binary,
                    _ => DiffAttr::Auto,
                },
                _ => DiffAttr::Auto,
            })
            .collect())
    }
}

fn failed(args: &[&str], out: &Output) -> GitError {
    GitError::Failed {
        args: args.join(" "),
        status: out.status.to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
    }
}

/// A working-tree file's bytes (a symlink's target path); `None` if it is missing or not a file.
fn read_worktree_file(full: &Path) -> Result<Option<Vec<u8>>, GitError> {
    let read = || -> std::io::Result<Option<Vec<u8>>> {
        let meta = std::fs::symlink_metadata(full)?;
        if meta.file_type().is_symlink() {
            Ok(Some(std::fs::read_link(full)?.into_os_string().into_vec()))
        } else if meta.is_file() {
            std::fs::read(full).map(Some)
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

/// How the `diff` gitattribute classifies a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffAttr {
    /// `diff`: always text.
    Text,
    /// `-diff` (or `binary`): always binary.
    Binary,
    /// Unspecified or a diff driver (not declared binary): decided by content.
    Auto,
}

/// git compares files larger than this (`core.bigFileThreshold`'s default) as binary
/// without looking at them.
const BIG_FILE_THRESHOLD: u64 = 512 << 20;
/// git looks for a NUL byte in this many leading bytes to detect binary content.
const BINARY_PROBE: usize = 8000;

/// The patch adding untracked file `path` (relative to `top`); `None` if it is gone or
/// isn't a regular file or symlink. A file that can't be read shows as binary.
fn untracked_patch(top: &Path, path: &[u8], attr: DiffAttr) -> Option<Vec<u8>> {
    let full = top.join(OsStr::from_bytes(path));
    let meta = std::fs::symlink_metadata(&full).ok()?;
    let (mode, content): (&str, Option<Vec<u8>>) = if meta.file_type().is_symlink() {
        ("120000", Some(std::fs::read_link(&full).ok()?.into_os_string().into_vec()))
    } else if meta.is_file() {
        let mode = if meta.permissions().mode() & 0o100 != 0 { "100755" } else { "100644" };
        // Content that would only be reported as binary isn't read.
        let binary = attr == DiffAttr::Binary || (attr == DiffAttr::Auto && meta.len() > BIG_FILE_THRESHOLD);
        if binary && meta.len() > 0 {
            (mode, None)
        } else {
            (mode, std::fs::read(&full).ok())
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
        (DiffAttr::Auto, Some(c)) => c[..c.len().min(BINARY_PROBE)].contains(&0),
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
        let dir = std::env::temp_dir().join(format!("dv-core-untracked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("two"), "a\nb\n").unwrap();
        std::fs::write(dir.join("nonl"), "a").unwrap();
        std::fs::write(dir.join("bin"), b"\0").unwrap();
        let patch = |p: &str, attr| String::from_utf8(untracked_patch(&dir, p.as_bytes(), attr).unwrap()).unwrap();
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
        assert!(untracked_patch(&dir, b"missing", DiffAttr::Auto).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

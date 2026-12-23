//! The commands behind [`crate::run`]: preparing an open request, and the queries.

use crate::Env;
use crate::args::{CompareOpts, DiffArgs, FilesArgs, InfoArgs, LogArgs, Name, OpenArgs, SearchArgs};
use crate::ink::Ink;
use crate::json;
use crate::request::{self, Compare, ResolveError, Resolved, git_message, preset_list, preset_name};
use dv_core::compare::Subject;
use dv_core::git::is_within;
use dv_core::model::{Diff, FileDiff, FileStatus, LineKind};
use dv_core::repo::{self, Head};
use dv_core::search::{self, SearchOptions};
use dv_core::tree::FileTree;
use dv_core::{Card, DiffDocument, GitError, Repo, RepoInfo, Target};
use serde::Serialize;
use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Why a command failed.
pub(crate) enum Failure {
    /// Exit 1 with this message.
    Error(String),
    /// Exit 2: the message and the command, whose usage is told.
    Usage(String, Name),
    /// Writing the output failed.
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Failure {
        Failure::Io(e)
    }
}

impl From<String> for Failure {
    fn from(e: String) -> Failure {
        Failure::Error(e)
    }
}

impl From<ResolveError> for Failure {
    fn from(e: ResolveError) -> Failure {
        Failure::Error(e.0)
    }
}

pub(crate) type Out<'a> = &'a mut dyn Write;

/// The directory PATH names (default: the working directory) and its repository.
pub(crate) struct Located {
    dir: PathBuf,
    /// PATH itself when it names a file.
    file: Option<PathBuf>,
    pub(crate) info: RepoInfo,
}

pub(crate) fn locate(path: Option<&Path>, env: &Env, allow_file: bool) -> Result<Located, Failure> {
    let given = path.unwrap_or(Path::new("."));
    let joined = env.cwd.join(given);
    let not_found = |e: io::Error| match e.kind() {
        io::ErrorKind::NotFound => format!("no such file or directory: {}", given.display()),
        _ => format!("{}: {e}", given.display()),
    };
    // A symlink (to a file, or dangling) is the changed file itself, not what it points to.
    let link = allow_file && joined.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) && !joined.is_dir();
    let canonical = match (link, joined.parent(), joined.file_name()) {
        (true, Some(parent), Some(name)) => parent.canonicalize().map_err(not_found)?.join(name),
        _ => joined.canonicalize().map_err(not_found)?,
    };
    let (dir, file) = if !link && canonical.is_dir() {
        (canonical, None)
    } else if allow_file && let Some(parent) = canonical.parent() {
        (parent.to_owned(), Some(canonical))
    } else {
        return Err(format!("not a directory: {}", given.display()).into());
    };
    let info = RepoInfo::load(&dir).map_err(|e| repo_error(&e, &dir))?;
    Ok(Located { dir, file, info })
}

pub(crate) fn repo_error(e: &GitError, dir: &Path) -> String {
    let msg = git_message(e);
    if msg.contains("not a git repository") { format!("not a git repository: {}", dir.display()) } else { msg }
}

/// The request `dv open` hands over, checked against the repository.
pub(crate) fn open_request(a: &OpenArgs, env: &Env) -> Result<crate::OpenRequest, Failure> {
    let loc = locate(a.path.as_deref(), env, true).map_err(|f| match (f, a.path.as_deref().and_then(Path::to_str)) {
        // `dv coments`: a command it doesn't have, more likely than a path.
        (Failure::Error(e), Some(p)) if e.starts_with("no such file") && p.bytes().all(|b| b.is_ascii_lowercase()) => {
            Failure::Error(format!("no command, file or directory {p} (see dv help)"))
        }
        (f, _) => f,
    })?;
    // Without options the app picks; otherwise check them here so errors reach the caller.
    let compare = if a.compare == CompareOpts::default() {
        Compare::Default
    } else {
        let subject = request::subject(&loc.info, a.compare.branch.as_deref())?;
        let compare = a.compare.compare(&subject);
        check_refs(&loc.info, &compare.resolve(&subject)?)?;
        compare
    };
    let file = match (&a.file, &loc.file) {
        (Some(f), _) => Some(repo_path(f, &loc.info.root)?),
        (None, Some(p)) => Some(repo_path(&p.to_string_lossy(), &loc.info.root)?),
        (None, None) => None,
    };
    if a.line.is_some() && file.is_none() {
        return Err(Failure::Error("--line needs --file".into()));
    }
    Ok(crate::OpenRequest {
        path: Some(loc.dir),
        branch: a.compare.branch.clone(),
        compare,
        file,
        line: a.line,
        new_tab: a.new_tab,
    })
}

/// `f` as a path relative to the worktree root: absolute paths inside it are made
/// relative; `./` and trailing slashes are dropped; `.` is the root itself (empty); `..`
/// is refused.
pub(crate) fn repo_path(f: &str, root: &Path) -> Result<String, Failure> {
    let p = Path::new(f);
    if p.is_absolute() {
        // The root is a real path; resolve symlinks in `f` (its parent, if it's gone).
        let resolved = p.canonicalize().ok().or_else(|| {
            let parent = p.parent()?.canonicalize().ok()?;
            Some(parent.join(p.file_name()?))
        });
        let rel = p.strip_prefix(root).ok().or_else(|| resolved.as_deref()?.strip_prefix(root).ok());
        return match rel {
            Some(r) => Ok(as_in_git(&plain(&r.to_string_lossy()), root)),
            None => Err(Failure::Error(format!("not in the repository: {f}"))),
        };
    }
    if p.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(Failure::Error(format!("not in the repository: {f}")));
    }
    let s = plain(f);
    Ok(if s.is_empty() { s } else { as_in_git(&s, root) })
}

/// Relative path `f` without its `.` and empty components: `./src//a/` is `src/a`, and `.` is
/// empty.
fn plain(f: &str) -> String {
    f.split('/').filter(|c| !c.is_empty() && *c != ".").collect::<Vec<_>>().join("/")
}

/// `path` spelled as git has it: macOS gives accented names out decomposed, and git keeps them
/// composed.
fn as_in_git(path: &str, root: &Path) -> String {
    if path.is_ascii() {
        return path.to_owned();
    }
    let args = ["--literal-pathspecs", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", path];
    let out = Repo::new(root).run(&args).unwrap_or_default();
    // For a folder, the files in it.
    let first = String::from_utf8_lossy(out.split(|&b| b == 0).next().unwrap_or_default()).into_owned();
    let found: Vec<&str> = first.split('/').take(path.split('/').count()).collect();
    if first.is_empty() { path.to_owned() } else { found.join("/") }
}

/// Explicit refs must exist (presets only offer refs that do).
pub(crate) fn check_refs(info: &RepoInfo, r: &Resolved) -> Result<(), Failure> {
    if r.comparison.is_some() {
        return Ok(());
    }
    let repo = Repo::new(&info.root);
    let target = match &r.spec.target {
        Target::Rev(t) => Some(t.as_str()),
        Target::WorkingTree => None,
    };
    for rev in std::iter::once(r.spec.base.as_str()).chain(target) {
        if repo::resolve(&repo, rev).map_err(|e| git_message(&e))?.is_none() {
            return Err(Failure::Error(format!("unknown revision: {rev}")));
        }
    }
    Ok(())
}

/// A query's repository, subject and comparison.
struct Query {
    info: RepoInfo,
    subject: Subject,
    resolved: Resolved,
}

impl Query {
    fn new(path: Option<&Path>, opts: &CompareOpts, env: &Env) -> Result<Query, Failure> {
        let info = locate(path, env, false)?.info;
        let subject = request::subject(&info, opts.branch.as_deref())?;
        let resolved = opts.compare(&subject).resolve(&subject)?;
        check_refs(&info, &resolved)?;
        Ok(Query { info, subject, resolved })
    }

    /// The raw patch and its parse.
    fn load(&self) -> Result<(Vec<u8>, Diff), Failure> {
        self.parsed(Repo::new(&self.info.root).diff(&self.resolved.spec))
    }

    /// [`Query::load`] of `paths`; other files may be among them.
    fn load_of(&self, paths: &[String]) -> Result<(Vec<u8>, Diff), Failure> {
        self.parsed(Repo::new(&self.info.root).diff_of(&self.resolved.spec, paths))
    }

    fn parsed(&self, raw: Result<Vec<u8>, GitError>) -> Result<(Vec<u8>, Diff), Failure> {
        let raw = raw.map_err(|e| git_message(&e))?;
        let diff = dv_core::parse::parse(&raw).map_err(|e| format!("cannot parse the diff: {e}"))?;
        Ok((raw, diff))
    }

    fn comparison(&self) -> json::Comparison {
        let spec = &self.resolved.spec;
        json::Comparison {
            branch: self.subject.branch.clone(),
            preset: self.resolved.comparison.map(|c| c.preset),
            range: self.resolved.label.clone(),
            base: spec.base.clone(),
            target: match &spec.target {
                Target::Rev(t) => Some(t.clone()),
                Target::WorkingTree => None,
            },
            merge_base: spec.merge_base,
        }
    }
}

pub(crate) fn write_json(out: Out, env: &Env, value: &impl Serialize) -> Result<(), Failure> {
    let written = if env.stdout_is_terminal {
        serde_json::to_writer_pretty(&mut *out, value)
    } else {
        serde_json::to_writer(&mut *out, value)
    };
    written.map_err(io::Error::from)?;
    out.write_all(b"\n")?;
    Ok(())
}

fn lossy(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// A path as text output shows it: verbatim, or C-quoted like git when it contains
/// control characters, `"` or `\`.
fn quote(p: &str) -> Cow<'_, str> {
    if !p.chars().any(|c| c.is_control() || c == '"' || c == '\\') {
        return Cow::Borrowed(p);
    }
    let mut s = String::with_capacity(p.len() + 2);
    s.push('"');
    for c in p.chars() {
        match c {
            '\t' => s.push_str("\\t"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            c if c.is_control() => {
                for b in c.to_string().bytes() {
                    let _ = write!(s, "\\{b:03o}");
                }
            }
            c => s.push(c),
        }
    }
    s.push('"');
    Cow::Owned(s)
}

fn nonzero(n: u32) -> Option<u32> {
    (n != 0).then_some(n)
}

/// Files in tree order (as the app lists them).
fn tree_order(diff: &Diff) -> Vec<usize> {
    FileTree::build(diff).file_order(diff)
}

fn card_name(c: Card) -> &'static str {
    match c {
        Card::Binary => "binary",
        Card::Lockfile => "lockfile",
        Card::Generated => "generated",
        Card::Deleted => "deleted",
        Card::Large => "large",
        Card::NoContent => "no-content",
    }
}

fn line_kind(k: LineKind) -> &'static str {
    match k {
        LineKind::Context => "context",
        LineKind::Added => "added",
        LineKind::Removed => "removed",
        LineKind::NoNewline => "no-newline",
    }
}

/// Source of a rename or copy.
fn renamed_from(f: &FileDiff) -> Option<&str> {
    match f.status {
        FileStatus::Renamed | FileStatus::Copied => f.old_path.as_deref(),
        _ => None,
    }
}

fn file_json(diff: &Diff, i: usize) -> json::File {
    let f = &diff.files[i];
    json::File {
        status: f.status.letter().to_string(),
        path: f.path().to_owned(),
        old_path: renamed_from(f).map(str::to_owned),
        additions: f.additions,
        deletions: f.deletions,
        binary: f.binary,
        card: dv_core::doc::card_for(diff, i).map(card_name),
        old_mode: f.old_mode.clone(),
        new_mode: f.new_mode.clone(),
    }
}

pub(crate) fn files(a: &FilesArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let q = Query::new(a.path.as_deref(), &a.compare, env)?;
    let (_, diff) = q.load()?;
    let files: Vec<json::File> = tree_order(&diff).into_iter().map(|i| file_json(&diff, i)).collect();
    let totals = json::Totals { files: files.len(), additions: diff.additions(), deletions: diff.deletions() };
    if a.json {
        return write_json(out, env, &json::Files { comparison: q.comparison(), files, totals });
    }
    let ink = env.ink;
    let counts: Vec<(String, String)> = files
        .iter()
        .map(|f| {
            if f.binary {
                ("-".to_owned(), "-".to_owned())
            } else {
                (format!("+{}", f.additions), format!("-{}", f.deletions))
            }
        })
        .collect();
    let wa = counts.iter().map(|c| c.0.len()).max().unwrap_or(0);
    let wd = counts.iter().map(|c| c.1.len()).max().unwrap_or(0);
    for (f, (adds, dels)) in files.iter().zip(&counts) {
        let status = match f.status.as_str() {
            "A" => ink.green("A"),
            "D" => ink.red("D"),
            other => ink.yellow(other),
        };
        let mut line = format!("{status} {} {}  ", ink.green(format!("{adds:>wa$}")), ink.red(format!("{dels:>wd$}")));
        if let Some(old) = &f.old_path {
            line.push_str(&quote(old));
            line.push_str(" => ");
        }
        line.push_str(&quote(&f.path));
        let tag = match f.card {
            // The status letter says it.
            Some("deleted") | None => None,
            Some("no-content") => match (&f.old_mode, &f.new_mode) {
                (Some(a), Some(b)) if a != b => Some(format!("mode {a} → {b}")),
                _ => None,
            },
            Some(card) => Some(card.to_owned()),
        };
        if let Some(tag) = tag {
            let _ = write!(line, "  {}", ink.dim(format!("[{tag}]")));
        }
        writeln!(out, "{line}")?;
    }
    let noun = if totals.files == 1 { "file" } else { "files" };
    let (adds, dels) = (ink.green(format!("+{}", totals.additions)), ink.red(format!("-{}", totals.deletions)));
    writeln!(out, "{} {noun}  {adds} {dels}  {}", totals.files, ink.dim(format!("({})", q.resolved.label)))?;
    Ok(())
}

/// Whether `f` is `wanted` or lies in directory `wanted` (empty: the whole repository).
fn matches_path(f: &FileDiff, wanted: &str) -> bool {
    [f.old_path.as_deref(), f.new_path.as_deref()].into_iter().flatten().any(|p| is_within(p, wanted))
}

/// The raw patch split into one section per `diff --git` header.
fn sections(raw: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut pos = 0;
    for line in raw.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b"diff --git ") {
            starts.push(pos);
        }
        pos += line.len();
    }
    starts.iter().enumerate().map(|(k, &s)| &raw[s..starts.get(k + 1).copied().unwrap_or(raw.len())]).collect()
}

pub(crate) fn diff(a: &DiffArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let q = Query::new(a.path.as_deref(), &a.compare, env)?;
    let wanted = a.files.iter().map(|f| repo_path(f, &q.info.root)).collect::<Result<Vec<_>, _>>()?;
    let (raw, diff) = if wanted.is_empty() { q.load()? } else { q.load_of(&wanted)? };
    let keep: Option<Vec<bool>> = if wanted.is_empty() {
        None
    } else {
        let mut keep = vec![false; diff.files.len()];
        let mut missing = Vec::new();
        for (given, wanted) in a.files.iter().zip(&wanted) {
            let mut hit = false;
            for (k, f) in diff.files.iter().enumerate() {
                if matches_path(f, wanted) {
                    keep[k] = true;
                    hit = true;
                }
            }
            if !hit {
                missing.push(given.as_str());
            }
        }
        if !missing.is_empty() {
            return Err(Failure::Error(format!("not in the diff ({}): {}", q.resolved.label, missing.join(", "))));
        }
        Some(keep)
    };
    let kept = |i: usize| keep.as_ref().is_none_or(|k| k[i]);
    if a.json {
        let files = tree_order(&diff).into_iter().filter(|&i| kept(i)).map(|i| diff_file_json(&diff, i)).collect();
        return write_json(out, env, &json::Diff { comparison: q.comparison(), files });
    }
    if keep.is_none() {
        return Ok(write_patch(out, &raw, env.ink)?);
    }
    let sections = sections(&raw);
    if sections.len() != diff.files.len() {
        return Err(Failure::Error("cannot split the patch into files".into()));
    }
    for (i, section) in sections.into_iter().enumerate() {
        if kept(i) {
            write_patch(out, section, env.ink)?;
        }
    }
    Ok(())
}

/// Writes a patch, coloured as git does.
fn write_patch(out: Out, patch: &[u8], ink: Ink) -> io::Result<()> {
    if !ink.0 {
        return out.write_all(patch);
    }
    // Lines of the hunk that are still to come, on each side: what they start with says what they
    // are, as `--- a` is a line removed in one.
    let mut left = (0, 0);
    for line in patch.split_inclusive(|&b| b == b'\n') {
        let (text, end) = line.strip_suffix(b"\n").map_or((line, &b""[..]), |l| (l, b"\n"));
        let code = match text.first() {
            Some(b'+') if left.1 > 0 => {
                left.1 -= 1;
                "32"
            }
            Some(b'-') if left.0 > 0 => {
                left.0 -= 1;
                "31"
            }
            Some(b'\\') => "",
            _ if left != (0, 0) => {
                left = (left.0 - 1.min(left.0), left.1 - 1.min(left.1));
                ""
            }
            _ => match hunk_counts(text) {
                Some(counts) => {
                    left = counts;
                    "36"
                }
                None => "1",
            },
        };
        if code.is_empty() || text.is_empty() {
            out.write_all(line)?;
        } else {
            write!(out, "\x1b[{code}m")?;
            out.write_all(text)?;
            out.write_all(b"\x1b[0m")?;
            out.write_all(end)?;
        }
    }
    Ok(())
}

/// How many lines a hunk has on each side, by its header.
fn hunk_counts(line: &[u8]) -> Option<(u32, u32)> {
    let ranges = std::str::from_utf8(line.strip_prefix(b"@@ -")?.split(|&b| b == b'@').next()?).ok()?;
    let (old, new) = ranges.trim_end().split_once(" +")?;
    let count = |r: &str| r.split_once(',').map_or(Some(1), |(_, n)| n.parse().ok());
    Some((count(old)?, count(new)?))
}

fn diff_file_json(diff: &Diff, i: usize) -> json::DiffFile<'_> {
    let endings = diff.mixed_endings(i);
    let hunks = diff.files[i]
        .hunks
        .iter()
        .map(|h| json::Hunk {
            old_start: h.old_start,
            old_count: h.old_count,
            new_start: h.new_start,
            new_count: h.new_count,
            section: diff.str_at(&h.section),
            lines: h
                .lines
                .clone()
                .map(|li| {
                    let l = &diff.lines[li as usize];
                    json::Line {
                        kind: line_kind(l.kind),
                        old_line: nonzero(l.old_no),
                        new_line: nonzero(l.new_no),
                        text: diff.line_text(l),
                        cr: endings && l.cr,
                    }
                })
                .collect(),
        })
        .collect();
    json::DiffFile { file: file_json(diff, i), hunks }
}

pub(crate) fn log(a: &LogArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let q = Query::new(a.path.as_deref(), &a.compare, env)?;
    let spec = &q.resolved.spec;
    let repo = Repo::new(&q.info.root);
    let target = match &spec.target {
        Target::Rev(t) => t.as_str(),
        Target::WorkingTree => "HEAD",
    };
    let resolve = |rev: &str| -> Result<String, Failure> {
        repo::resolve(&repo, rev).map_err(|e| git_message(&e))?.ok_or_else(|| Failure::Error(format!("unknown revision: {rev}")))
    };
    let (base, target) = (resolve(&spec.base)?, resolve(target)?);
    let list = dv_core::commits::list(&repo, &base, &target).map_err(|e| git_message(&e))?;
    let unpushed = dv_core::commits::unpushed(&repo, &base, &target).map_err(|e| git_message(&e))?;
    let commits: Vec<json::Commit> = list
        .into_iter()
        .map(|c| json::Commit {
            unpushed: unpushed.as_ref().map(|u| u.contains(&c.sha)),
            additions: c.files.iter().map(|f| f.additions as u64).sum(),
            deletions: c.files.iter().map(|f| f.deletions as u64).sum(),
            files: c
                .files
                .into_iter()
                .map(|f| json::CommitFile {
                    status: f.status.letter().to_string(),
                    path: f.path,
                    old_path: f.old_path,
                    additions: f.additions,
                    deletions: f.deletions,
                    binary: f.binary,
                })
                .collect(),
            sha: c.sha,
            parents: c.parents,
            author: c.author,
            time: c.time,
            subject: c.subject,
        })
        .collect();
    if a.json {
        return write_json(out, env, &json::Log { comparison: q.comparison(), commits });
    }
    let ink = env.ink;
    let counts: Vec<(String, String)> = commits.iter().map(|c| (format!("+{}", c.additions), format!("-{}", c.deletions))).collect();
    let wa = counts.iter().map(|c| c.0.len()).max().unwrap_or(0);
    let wd = counts.iter().map(|c| c.1.len()).max().unwrap_or(0);
    for (c, (adds, dels)) in commits.iter().zip(&counts) {
        let tag = if c.unpushed == Some(true) { format!("  {}", ink.dim("[unpushed]")) } else { String::new() };
        let (adds, dels) = (ink.green(format!("{adds:>wa$}")), ink.red(format!("{dels:>wd$}")));
        writeln!(out, "{}  {adds} {dels}  {}{tag}", ink.yellow(&c.sha[..c.sha.len().min(7)]), c.subject)?;
    }
    let n = commits.len();
    writeln!(out, "{n} {}  {}", if n == 1 { "commit" } else { "commits" }, ink.dim(format!("({})", q.resolved.label)))?;
    Ok(())
}

pub(crate) fn search(a: &SearchArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let opts = SearchOptions { case_sensitive: a.case_sensitive, regex: a.regex, ..SearchOptions::default() };
    // A bad pattern is reported before anything is loaded.
    if let Err(e) = search::search(&DiffDocument::new(Diff::default()), &a.query, opts) {
        return Err(Failure::Usage(format!("invalid regex: {e}"), Name::Search));
    }
    let q = Query::new(a.path.as_deref(), &a.compare, env)?;
    let (_, diff) = q.load()?;
    let doc = DiffDocument::new(diff);
    let found = search::search(&doc, &a.query, opts)
        .map_err(|e| Failure::Usage(format!("invalid regex: {e}"), Name::Search))?;
    let d = &doc.diff;
    let mut matches = Vec::with_capacity(found.matches.len());
    for fm in &found.files {
        let f = &d.files[fm.file as usize];
        for m in &found.matches[fm.start as usize..(fm.start + fm.count) as usize] {
            let line = &d.lines[m.line as usize];
            let text = d.line_text(line);
            let part = around_match(text, m.start as usize..m.end as usize);
            matches.push(json::Match {
                path: f.path(),
                old_path: renamed_from(f),
                kind: line_kind(line.kind),
                old_line: nonzero(line.old_no),
                new_line: nonzero(line.new_no),
                column: m.start + 1,
                start: m.start - part.start as u32,
                end: m.end - part.start as u32,
                text: &text[part.clone()],
                cut: part.len() < text.len(),
                cut_after: part.end < text.len(),
            });
        }
    }
    if a.json {
        return write_json(
            out,
            env,
            &json::Search {
                comparison: q.comparison(),
                query: a.query.clone(),
                regex: a.regex,
                case_sensitive: a.case_sensitive,
                matches,
            },
        );
    }
    let ink = env.ink;
    for m in &matches {
        // Removed lines are on the old side: its path and line numbers.
        let (path, line, marker) = match m.kind {
            "removed" => (m.old_path.unwrap_or(m.path), m.old_line, '-'),
            "added" => (m.path, m.new_line, '+'),
            _ => (m.path, m.new_line, ' '),
        };
        // The part of a long line starts after its beginning if the match is further on in it.
        let before = if m.column > m.start + 1 { "…" } else { "" };
        let after = if m.cut_after { "…" } else { "" };
        let marker = match marker {
            '+' => ink.green(marker),
            '-' => ink.red(marker),
            _ => marker.to_string(),
        };
        let (start, end) = (m.start as usize, m.end as usize);
        let text = format!("{}{}{}", &m.text[..start], ink.found(&m.text[start..end]), &m.text[end..]);
        let place = ink.dim(format!(":{}:{}:", line.unwrap_or(0), m.column));
        writeln!(out, "{}{place} {marker}{before}{text}{after}", ink.cyan(quote(path)))?;
    }
    Ok(())
}

/// Bytes of a long line given on either side of a match.
const AROUND_MATCH: usize = 200;

/// The part of a line to give with a match in it: all of it, unless the line is longer than
/// the app shows (a minified file can have thousands of matches in one).
fn around_match(text: &str, m: std::ops::Range<usize>) -> std::ops::Range<usize> {
    if text.len() <= dv_core::doc::MAX_DISPLAY_BYTES {
        return 0..text.len();
    }
    text.ceil_char_boundary(m.start.saturating_sub(AROUND_MATCH))..text.floor_char_boundary(m.end + AROUND_MATCH)
}

fn head_json(h: &Head) -> json::Head {
    match h {
        Head::Branch(name) => json::Head::Branch { name: name.clone() },
        Head::Detached(sha) => json::Head::Detached { sha: sha.clone() },
        Head::Unborn(name) => json::Head::Unborn { name: name.clone() },
    }
}

fn head_label(h: &Head) -> String {
    match h {
        Head::Branch(name) => name.clone(),
        Head::Detached(sha) => format!("detached {}", &sha[..sha.len().min(12)]),
        Head::Unborn(name) => format!("{name} (unborn)"),
    }
}

/// `↑1 ↓2`, `=` when even.
fn ahead_behind(ahead: u32, behind: u32) -> String {
    match (ahead, behind) {
        (0, 0) => "=".to_owned(),
        (a, 0) => format!("↑{a}"),
        (0, b) => format!("↓{b}"),
        (a, b) => format!("↑{a} ↓{b}"),
    }
}

/// Rows of cells, columns padded to their widest cell, trailing space trimmed. The first one marks
/// the current row.
fn write_table(out: Out, rows: &[Vec<String>], ink: Ink) -> io::Result<()> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> =
        (0..cols).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0)).collect();
    for r in rows {
        let mut line = String::new();
        for (c, cell) in r.iter().enumerate() {
            let sep = match c {
                0 => "",
                1 => " ",
                _ => "  ",
            };
            let _ = write!(line, "{sep}{cell:<w$}", w = widths[c]);
        }
        let line = line.trim_end();
        writeln!(out, "{}", if r.first().is_some_and(|c| c == "*") { ink.green(line) } else { line.to_owned() })?;
    }
    Ok(())
}

/// Most `git status` processes run at once: repositories with many worktrees (agents
/// create dozens) would otherwise start one per worktree in a single burst.
const STATUS_JOBS: usize = 8;

/// Number of `git status` entries of each worktree; None where it can't be read.
fn dirty_counts(worktrees: &[dv_core::Worktree]) -> Vec<Option<usize>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let counts: Vec<std::sync::OnceLock<Option<usize>>> = worktrees.iter().map(|_| Default::default()).collect();
    std::thread::scope(|s| {
        for _ in 0..STATUS_JOBS.min(worktrees.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(w) = worktrees.get(i) else { break };
                    let n = if w.prunable { None } else { repo::status(&w.path).ok().map(|e| e.len()) };
                    let _ = counts[i].set(n);
                }
            });
        }
    });
    counts.into_iter().map(|c| c.into_inner().flatten()).collect()
}

pub(crate) fn info(a: &InfoArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let info = locate(a.path.as_deref(), env, false)?.info;
    let subject = request::subject(&info, a.branch.as_deref())?;
    let dirty = dirty_counts(&info.worktrees);
    let default = subject.default_preset();
    if a.json {
        let j = json::Info {
            name: info.name.clone(),
            root: lossy(&info.root),
            main_root: lossy(&info.main_root),
            head: head_json(&info.head),
            remotes: info.remotes.clone(),
            remote: info.remote.clone(),
            base: info.base.clone(),
            branch: subject.branch.clone(),
            presets: subject.available.clone(),
            default_preset: default,
            branches: info
                .branches
                .iter()
                .map(|b| json::Branch {
                    name: b.name.clone(),
                    sha: b.sha.clone(),
                    time: b.time,
                    upstream: b.upstream.clone(),
                    upstream_gone: b.upstream_gone,
                    ahead_upstream: b.ahead_upstream,
                    behind_upstream: b.behind_upstream,
                    ahead_base: b.ahead_base,
                    behind_base: b.behind_base,
                    worktree: b.worktree.as_deref().map(lossy),
                })
                .collect(),
            worktrees: info
                .worktrees
                .iter()
                .zip(&dirty)
                .map(|(w, &dirty)| json::Worktree {
                    path: lossy(&w.path),
                    head: head_json(&w.head),
                    main: w.is_main,
                    locked: w.locked,
                    prunable: w.prunable,
                    dirty,
                })
                .collect(),
        };
        return write_json(out, env, &j);
    }

    let ink = env.ink;
    let or_dash = |s: Option<&str>| s.unwrap_or("-").to_owned();
    let mut fields = vec![
        ("repo", info.name.clone()),
        ("root", quote(&lossy(&info.root)).into_owned()),
        ("head", head_label(&info.head)),
        ("remote", or_dash(info.remote.as_deref())),
        ("base", or_dash(info.base.as_deref())),
    ];
    if a.branch.is_some() {
        fields.push(("branch", subject.branch.clone()));
    }
    let presets = if subject.available.is_empty() { "-".to_owned() } else { preset_list(&subject.available) };
    fields.push(("presets", presets));
    fields.push(("default", or_dash(default.map(preset_name))));
    for (k, v) in fields {
        writeln!(out, "{} {v}", ink.dim(format!("{k:<8}")))?;
    }

    if !info.branches.is_empty() {
        writeln!(out, "\n{}", ink.bold("branches"))?;
        let rows: Vec<Vec<String>> = info
            .branches
            .iter()
            .map(|b| {
                let current = info.head == Head::Branch(b.name.clone());
                let upstream = match &b.upstream {
                    None => "-".to_owned(),
                    Some(u) if b.upstream_gone => format!("{u} gone"),
                    Some(u) => format!("{u} {}", ahead_behind(b.ahead_upstream, b.behind_upstream)),
                };
                let base = match info.base {
                    Some(_) => format!("base {}", ahead_behind(b.ahead_base, b.behind_base)),
                    None => "-".to_owned(),
                };
                let worktree = b.worktree.as_deref().map(|p| quote(&lossy(p)).into_owned()).unwrap_or_default();
                vec![if current { "*" } else { " " }.to_owned(), b.name.clone(), upstream, base, worktree]
            })
            .collect();
        write_table(out, &rows, ink)?;
    }

    if !info.worktrees.is_empty() {
        writeln!(out, "\n{}", ink.bold("worktrees"))?;
        let rows: Vec<Vec<String>> = info
            .worktrees
            .iter()
            .zip(&dirty)
            .map(|(w, dirty)| {
                let mut state = match dirty {
                    Some(0) => "clean".to_owned(),
                    Some(n) => format!("{n} dirty"),
                    None => "?".to_owned(),
                };
                for (flag, name) in [(w.locked, "locked"), (w.prunable, "prunable")] {
                    if flag {
                        state.push(' ');
                        state.push_str(name);
                    }
                }
                let current = if w.path == info.root { "*" } else { " " };
                vec![current.to_owned(), quote(&lossy(&w.path)).into_owned(), head_label(&w.head), state]
            })
            .collect();
        write_table(out, &rows, ink)?;
    }
    Ok(())
}

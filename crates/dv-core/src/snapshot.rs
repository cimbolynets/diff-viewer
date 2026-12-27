//! The raw UTF-8 text files of a worktree or a Git tree, without running content filters:
//! all of them in turn ([`visit`], [`occurrences`]), or the ones asked for ([`Tree`]).

use crate::{GitError, Repo};
use dv_platform::Facts;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::ControlFlow::{self, Break, Continue};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout};
use std::sync::LazyLock;

const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const BATCH_SIZE: usize = 128;
const MAX_HITS: usize = 20_000;
const MAX_HIT_BYTES: usize = 16 * 1024 * 1024;

/// Visit wanted regular text files by repository-relative path. `None` reads tracked and
/// nonignored untracked worktree files; `Some` reads the named Git tree. Symlinks and binary
/// content (a NUL or invalid UTF-8) are excluded. The return value reports unavailable or
/// oversized sources encountered before completion, or before the callback returned `false`.
pub fn visit(
    repo: &Repo,
    rev: Option<&str>,
    include: impl Fn(&str) -> bool,
    visit: impl FnMut(&str, &str) -> bool,
) -> Result<bool, GitError> {
    let repo = repo.clone().offline();
    let result = match rev {
        Some(rev) => visit_revision(&repo, rev, include, visit)?,
        None => visit_worktree(&repo, include, visit)?,
    };
    Ok(match result {
        Continue(incomplete) | Break(incomplete) => incomplete,
    })
}

fn visit_worktree(
    repo: &Repo,
    include: impl Fn(&str) -> bool,
    mut visit: impl FnMut(&str, &str) -> bool,
) -> Result<ControlFlow<bool, bool>, GitError> {
    let root = repo.toplevel()?;
    let top = Repo::new(&root).offline();
    top.stream(&LIST_WORKTREE, false, |_, paths| {
        let mut incomplete = false;
        let mut bytes = Vec::new();
        for path in paths.split(0) {
            let path = path?;
            // Embedded untracked repositories are listed as directories, with a trailing slash.
            if path.ends_with(b"/") {
                continue;
            }
            let Ok(path) = std::str::from_utf8(&path) else {
                incomplete = true;
                continue;
            };
            if !include(path) {
                continue;
            }
            match worktree_file(&root, path, &mut bytes) {
                Ok(Source::Read) => {
                    if text(&bytes).is_some_and(|s| !visit(path, s)) {
                        return Ok(Break(incomplete));
                    }
                }
                Ok(Source::Excluded) => {}
                Ok(Source::Unavailable) | Err(_) => incomplete = true,
            }
        }
        Ok(Continue(incomplete))
    })
}

/// The working tree's files: tracked, and untracked but not ignored.
const LIST_WORKTREE: [&str; 8] =
    ["-c", "core.fsmonitor=false", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--deduplicate"];

enum Source {
    Read,
    Excluded,
    Unavailable,
}

fn worktree_file(root: &Path, path: &str, bytes: &mut Vec<u8>) -> io::Result<Source> {
    let mut full = root.to_path_buf();
    let mut components = Path::new(path).components().peekable();
    while let Some(Component::Normal(name)) = components.next() {
        full.push(name);
        let meta = full.symlink_metadata()?;
        if meta.is_symlink() {
            return Ok(Source::Excluded);
        }
        if components.peek().is_some() {
            if !meta.is_dir() {
                return Ok(Source::Unavailable);
            }
            continue;
        }
        if !meta.is_file() {
            return Ok(Source::Excluded);
        }
        if meta.len() > MAX_FILE_BYTES as u64 {
            return Ok(Source::Unavailable);
        }
        let file = dv_platform::files().open(&full)?;
        if !file.metadata()?.is_file() {
            return Ok(Source::Excluded);
        }
        bytes.clear();
        file.take(MAX_FILE_BYTES as u64 + 1).read_to_end(bytes)?;
        return Ok(if bytes.len() <= MAX_FILE_BYTES { Source::Read } else { Source::Unavailable });
    }
    Ok(Source::Excluded)
}

/// The regular files of revision `rev`.
fn list_revision(rev: &str) -> [&str; 6] {
    ["ls-tree", "-r", "-z", "--full-tree", "--end-of-options", rev]
}

struct Blob {
    path: String,
    oid: String,
}

enum Entry {
    File(Blob),
    /// A link, a submodule.
    Other,
    /// Its path isn't UTF-8.
    Unnamed,
}

impl Entry {
    /// From `<mode> SP <type> SP <object> TAB <path>`.
    fn parse(record: &[u8]) -> Result<Entry, GitError> {
        let Ok(record) = std::str::from_utf8(record) else { return Ok(Entry::Unnamed) };
        let (meta, path) = record.split_once('\t').ok_or_else(invalid_git_output)?;
        let oid = meta.strip_prefix("100644 blob ").or_else(|| meta.strip_prefix("100755 blob "));
        Ok(oid.map_or(Entry::Other, |oid| Entry::File(Blob { path: path.to_owned(), oid: oid.to_owned() })))
    }
}

fn visit_revision(
    repo: &Repo,
    rev: &str,
    include: impl Fn(&str) -> bool,
    mut visit: impl FnMut(&str, &str) -> bool,
) -> Result<ControlFlow<bool, bool>, GitError> {
    repo.stream(&list_revision(rev), false, |_, tree| {
        repo.stream(&["cat-file", "--batch-command", "--buffer"], true, |stdin, mut stdout| {
            let mut stdin = stdin.expect("piped stdin");
            let mut tree = tree.split(0);
            let mut incomplete = false;
            let mut bytes = Vec::new();
            loop {
                let mut blobs = Vec::new();
                while blobs.len() < BATCH_SIZE {
                    let Some(record) = tree.next().transpose()? else { break };
                    match Entry::parse(&record)? {
                        Entry::File(blob) if include(&blob.path) => blobs.push(blob),
                        Entry::File(_) | Entry::Other => {}
                        Entry::Unnamed => incomplete = true,
                    }
                }
                if blobs.is_empty() {
                    return Ok(Continue(incomplete));
                }

                // Ask for sizes before requesting any contents. Only hexadecimal object IDs
                // enter this protocol, so even paths with newlines need no escaping.
                for blob in &blobs {
                    writeln!(stdin, "info {}", blob.oid)?;
                }
                writeln!(stdin, "flush")?;
                let mut wanted = Vec::new();
                for blob in &blobs {
                    match blob_size(&mut stdout, &blob.oid)? {
                        Some(size) if size <= MAX_FILE_BYTES => wanted.push((blob, size)),
                        _ => incomplete = true,
                    }
                }
                for (blob, _) in &wanted {
                    writeln!(stdin, "contents {}", blob.oid)?;
                }
                writeln!(stdin, "flush")?;
                for (blob, size) in wanted {
                    match blob_size(&mut stdout, &blob.oid)? {
                        Some(actual) if actual == size => {}
                        Some(_) => return Err(invalid_git_output()),
                        None => {
                            incomplete = true;
                            continue;
                        }
                    }
                    bytes.resize(size + 1, 0);
                    stdout.read_exact(&mut bytes)?;
                    if bytes.pop() != Some(b'\n') {
                        return Err(invalid_git_output());
                    }
                    if text(&bytes).is_some_and(|s| !visit(&blob.path, s)) {
                        return Ok(Break(incomplete));
                    }
                }
            }
        })
    })
}

fn blob_size(stdout: &mut impl BufRead, oid: &str) -> Result<Option<usize>, GitError> {
    let mut header = String::new();
    stdout.read_line(&mut header)?;
    let details = header.strip_suffix('\n')
        .and_then(|s| s.strip_prefix(oid))
        .ok_or_else(invalid_git_output)?;
    if details == " missing" {
        return Ok(None);
    }
    let size = details.strip_prefix(" blob ")
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid_git_output)?;
    Ok(Some(size))
}

/// The blob an object name named, and its size, from the header git gave for it: none if there
/// is no such object, or it isn't a blob.
fn named_blob(stdout: &mut impl BufRead) -> Result<Option<(String, usize)>, GitError> {
    let mut header = String::new();
    stdout.read_line(&mut header)?;
    let header = header.strip_suffix('\n').ok_or_else(invalid_git_output)?;
    // `<name> missing`: the name is as it was given, spaces and all.
    if header.ends_with(" missing") || header.ends_with(" ambiguous") {
        return Ok(None);
    }
    let mut fields = header.split(' ');
    let (Some(oid), Some(kind), Some(size), None) = (fields.next(), fields.next(), fields.next(), fields.next()) else {
        return Err(invalid_git_output());
    };
    let size = size.parse().map_err(|_| invalid_git_output())?;
    if oid.is_empty() || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid_git_output());
    }
    Ok((kind == "blob").then(|| (oid.to_owned(), size)))
}

fn invalid_git_output() -> GitError {
    GitError::Failed {
        args: "reading snapshot".into(),
        status: "unexpected output".into(),
        stderr: String::new(),
    }
}

fn text(bytes: &[u8]) -> Option<&str> {
    if bytes.contains(&0) { None } else { std::str::from_utf8(bytes).ok() }
}

/// The files of one version, listed at once and read when asked for.
pub struct Tree {
    /// The repository's top level, for the working tree.
    root: PathBuf,
    /// By path, with the object of each in a revision.
    files: BTreeMap<String, Option<String>>,
    blobs: Option<Blobs>,
}

impl Tree {
    /// The wanted files of revision `rev`, or of the working tree.
    pub fn open(repo: &Repo, rev: Option<&str>, include: impl Fn(&str) -> bool) -> Result<Tree, GitError> {
        let repo = repo.clone().offline();
        let Some(rev) = rev else {
            let root = repo.toplevel()?;
            let out = Repo::new(&root).offline().run(&LIST_WORKTREE)?;
            let paths = out.split(|&b| b == 0).filter_map(|p| std::str::from_utf8(p).ok());
            let files = paths.filter(|p| !p.is_empty() && !p.ends_with('/') && include(p)).map(|p| (p.to_owned(), None)).collect();
            return Ok(Tree { root, files, blobs: None });
        };
        let out = repo.run(&list_revision(rev))?;
        let mut files = BTreeMap::new();
        for record in out.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            if let Entry::File(blob) = Entry::parse(record)?
                && include(&blob.path)
            {
                files.insert(blob.path, Some(blob.oid));
            }
        }
        Ok(Tree { root: PathBuf::new(), files, blobs: Some(Blobs::open(&repo)?) })
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// The text of `path`; `None` if it isn't text, is too large, or is gone by now.
    pub fn read(&mut self, path: &str) -> Option<String> {
        let mut bytes = Vec::new();
        match (self.files.get(path)?, &mut self.blobs) {
            (Some(oid), Some(blobs)) => blobs.read(oid, &mut bytes).ok().filter(|&whole| whole)?,
            _ => matches!(worktree_file(&self.root, path, &mut bytes), Ok(Source::Read)).then_some(true)?,
        };
        text(&bytes)?;
        String::from_utf8(bytes).ok()
    }

    /// Differs whenever the text of `path` does.
    pub fn stamp(&self, path: &str) -> Option<String> {
        match self.files.get(path)? {
            Some(oid) => Some(oid.clone()),
            None => stamp(&self.root.join(path)),
        }
    }
}

/// Files of one version read by path, as they are asked for: none is listed. A revision's are
/// read through a git process, started when this is opened (which can be before the paths are
/// known).
pub struct Texts {
    /// The repository's top level, for the working tree.
    root: PathBuf,
    /// The revision, and what its files are read through (none once that failed).
    rev: Option<(String, Option<Blobs>)>,
}

impl Texts {
    pub fn open(repo: &Repo, rev: Option<&str>) -> Result<Texts, GitError> {
        let repo = repo.clone().offline();
        Ok(match rev {
            None => Texts { root: repo.toplevel()?, rev: None },
            Some(rev) => Texts { root: PathBuf::new(), rev: Some((rev.to_owned(), Some(Blobs::open(&repo)?))) },
        })
    }

    /// The texts of `paths`, by path: those that are text and can be read, without content
    /// filters.
    pub fn read(&mut self, paths: &[&str]) -> HashMap<String, String> {
        let mut texts = HashMap::new();
        let mut bytes = Vec::new();
        // Plain relative paths, that git's batch input can carry.
        let plain = |p: &str| !p.is_empty() && !p.contains('\n') && Path::new(p).components().all(|c| matches!(c, Component::Normal(_)));
        for &path in paths.iter().filter(|p| plain(p)) {
            let read = match &mut self.rev {
                Some((rev, blobs)) => match blobs.as_mut().map(|b| b.read_named(&format!("{rev}:{path}"), &mut bytes)) {
                    Some(Ok(read)) => read.is_some(),
                    Some(Err(_)) => {
                        // What git says next can't be told from the rest of this answer.
                        *blobs = None;
                        false
                    }
                    None => false,
                },
                None => matches!(worktree_file(&self.root, path, &mut bytes), Ok(Source::Read)),
            };
            if read && text(&bytes).is_some() {
                texts.insert(path.to_owned(), String::from_utf8(std::mem::take(&mut bytes)).expect("checked"));
            }
        }
        texts
    }
}

/// What tells one version of a file on disk from another without reading it.
pub fn stamp(path: &Path) -> Option<String> {
    path.metadata().ok().as_ref().map(stamp_of)
}

/// The same of a link itself, not of what it leads to.
pub(crate) fn link_stamp(path: &Path) -> Option<String> {
    path.symlink_metadata().ok().as_ref().map(stamp_of)
}

fn stamp_of(m: &std::fs::Metadata) -> String {
    let Facts { number, modified, changed } = dv_platform::files().facts(m);
    format!("{number}.{}.{}.{}.{}.{}", m.len(), modified.0, modified.1, changed.0, changed.1)
}

/// A git process that objects are read from one at a time.
pub(crate) struct Blobs {
    process: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Blobs {
    pub(crate) fn open(repo: &Repo) -> Result<Blobs, GitError> {
        let mut process = repo.piped(&["cat-file", "--batch-command"])?;
        let stdin = process.stdin.take().expect("piped stdin");
        let stdout = BufReader::new(process.stdout.take().expect("piped stdout"));
        Ok(Blobs { process, stdin, stdout })
    }

    /// Reads `oid` into `bytes`; false if it is missing or too large.
    pub(crate) fn read(&mut self, oid: &str, bytes: &mut Vec<u8>) -> Result<bool, GitError> {
        writeln!(self.stdin, "info {oid}")?;
        if blob_size(&mut self.stdout, oid)?.is_none_or(|size| size > MAX_FILE_BYTES) {
            return Ok(false);
        }
        self.contents(oid, bytes)
    }

    /// Reads the blob `name` names (such as `rev:path`) into `bytes`, and says which it is; none if
    /// there is none, it is another kind of object, or is too large.
    pub(crate) fn read_named(&mut self, name: &str, bytes: &mut Vec<u8>) -> Result<Option<String>, GitError> {
        writeln!(self.stdin, "info {name}")?;
        match named_blob(&mut self.stdout)? {
            Some((oid, size)) if size <= MAX_FILE_BYTES => Ok(self.contents(&oid, bytes)?.then_some(oid)),
            _ => Ok(None),
        }
    }

    /// Reads blob `oid`, known to be one, into `bytes`.
    fn contents(&mut self, oid: &str, bytes: &mut Vec<u8>) -> Result<bool, GitError> {
        writeln!(self.stdin, "contents {oid}")?;
        let Some(size) = blob_size(&mut self.stdout, oid)? else { return Ok(false) };
        bytes.resize(size + 1, 0);
        self.stdout.read_exact(bytes)?;
        bytes.pop();
        Ok(true)
    }
}

impl Drop for Blobs {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrences {
    pub hits: Vec<Hit>,
    /// Another match exists beyond the requested limit or the result's memory budget.
    pub more: bool,
    /// Wanted sources could not be searched.
    pub incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub path: String,
    /// One-based line number.
    pub line: u32,
    /// Inclusive UTF-8 byte column.
    pub start: usize,
    /// Exclusive UTF-8 byte column.
    pub end: usize,
    /// Entire line without its line terminator.
    pub text: String,
}

/// Searches each line of the files to `include` for what `matcher` finds in it (see
/// [`crate::search::matcher`]), while `wanted`. Whole-word mode treats Unicode word characters, including `_`, and JavaScript's `$`
/// as identifier characters.
pub fn occurrences(
    repo: &Repo,
    rev: Option<&str>,
    matcher: &Regex,
    whole_word: bool,
    limit: usize,
    include: impl Fn(&str) -> bool,
    wanted: impl Fn() -> bool,
) -> Result<Occurrences, GitError> {
    let mut result = Occurrences::default();
    let limit = limit.min(MAX_HITS);
    let mut bytes_left = MAX_HIT_BYTES;
    result.incomplete = visit(repo, rev, include, |path, text| {
        for (index, line) in text.lines().enumerate() {
            let mut from = 0;
            while let Some(m) = matcher.find_at(line, from) {
                if !wanted() {
                    return false;
                }
                let (start, end) = (m.start(), m.end());
                if start == end || whole_word && !whole(line, start, end) {
                    // A rejected span can overlap with a later, valid occurrence.
                    let Some(c) = line[start..].chars().next() else { break };
                    from = start + c.len_utf8();
                    continue;
                }
                let size = path.len() + line.len();
                if result.hits.len() == limit || size > bytes_left {
                    result.more = true;
                    return false;
                }
                bytes_left -= size;
                result.hits.push(Hit {
                    path: path.to_owned(),
                    line: index as u32 + 1,
                    start,
                    end,
                    text: line.to_owned(),
                });
                from = end;
            }
        }
        wanted()
    })?;
    Ok(result)
}

fn whole(line: &str, start: usize, end: usize) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A[\w$]\z").expect("valid word pattern"));
    let identifier = |c: char| WORD.is_match(c.encode_utf8(&mut [0; 4]));
    !line[..start].chars().next_back().is_some_and(identifier)
        && !line[end..].chars().next().is_some_and(identifier)
}

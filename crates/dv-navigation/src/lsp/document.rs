use std::collections::HashSet;
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::{Hit, LIMIT};

const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;

pub(super) struct Worktree {
    pub root: PathBuf,
    directory: File,
}

impl Worktree {
    pub fn new(root: &Path) -> Result<Self> {
        let root = root.canonicalize().context("Cannot resolve the working-tree directory")?;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&root)
            .context("Cannot open the working-tree directory")?;
        Ok(Self { root, directory })
    }

    pub fn document(&self, path: &Path) -> Result<Document> {
        ensure!(
            path.components().next().is_some() && path.components().all(|c| matches!(c, Component::Normal(_))),
            "Language server navigation requires a repository-relative file path"
        );
        self.read(&self.root.join(path))
    }

    fn location(&self, uri: &str) -> Result<Document> {
        let url = Url::parse(uri)?;
        ensure!(
            url.scheme() == "file" && url.host().is_none() && url.query().is_none() && url.fragment().is_none(),
            "Language server location is not a local file URL"
        );
        let path = url.to_file_path().map_err(|()| anyhow::anyhow!("Invalid file URL"))?;
        self.read(&path)
    }

    fn read(&self, path: &Path) -> Result<Document> {
        let canonical = path.canonicalize().context("Cannot resolve the working-tree file")?;
        let relative = canonical.strip_prefix(&self.root).context("File is outside the working tree")?;
        let path = relative.to_str().context("Working-tree path is not UTF-8")?.to_owned();
        let uri = Url::from_file_path(&canonical)
            .map_err(|()| anyhow::anyhow!("Cannot represent the working-tree path as a file URL"))?;
        let file = open_beneath(&self.directory, relative).context("Cannot open the working-tree file")?;
        let metadata = file.metadata()?;
        ensure!(metadata.is_file(), "Language server locations require a regular file");
        ensure!(metadata.len() <= MAX_FILE_BYTES as u64, "Working-tree file is too large for navigation");
        let mut text = String::new();
        file.take(MAX_FILE_BYTES as u64 + 1).read_to_string(&mut text)
            .context("Working-tree file is not readable UTF-8 text")?;
        ensure!(text.len() <= MAX_FILE_BYTES && !text.contains('\0'), "Working-tree file is not a supported text document");
        let mut lines = vec![0];
        let mut lone_cr = false;
        for (byte, _) in text.match_indices(['\r', '\n']) {
            if text.as_bytes()[byte] == b'\r' {
                lone_cr |= text.as_bytes().get(byte + 1) != Some(&b'\n');
                continue;
            }
            lines.push((byte + 1) as u32);
        }
        Ok(Document { path, uri: uri.into(), text, lines, lone_cr })
    }
}

// Canonicalization permits symlinks within the repository. Open the canonical
// components relative to the already-open root, without following a symlink
// that replaced any component after canonicalization. O_NONBLOCK prevents a
// FIFO substituted at the leaf from blocking before we can verify its type.
fn open_beneath(root: &File, relative: &Path) -> io::Result<File> {
    let mut parts = relative.components().peekable();
    let mut parent = root.try_clone()?;
    while let Some(Component::Normal(part)) = parts.next() {
        let part = CString::new(part.as_bytes())?;
        let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK;
        if parts.peek().is_some() {
            flags |= libc::O_DIRECTORY;
        }
        // SAFETY: parent and part are live for the call, and no create flag needs a mode.
        let fd = unsafe { libc::openat(parent.as_raw_fd(), part.as_ptr(), flags) };
        if fd == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a successful openat returns a new descriptor owned by this function.
        parent = unsafe { File::from_raw_fd(fd) };
    }
    Ok(parent)
}

#[derive(Clone)]
pub(super) struct Document {
    pub uri: String,
    pub text: String,
    /// LSP starts another line here, Git doesn't.
    pub lone_cr: bool,
    path: String,
    lines: Vec<u32>,
}

#[derive(Clone, Copy)]
pub(super) enum Encoding {
    Utf8,
    Utf16,
    Utf32,
}

impl Encoding {
    fn units(self, c: char) -> usize {
        match self {
            Self::Utf8 => c.len_utf8(),
            Self::Utf16 => c.len_utf16(),
            Self::Utf32 => 1,
        }
    }

    fn offset(self, line: &str, units: u32) -> Option<usize> {
        if matches!(self, Self::Utf8) {
            let byte = units as usize;
            return line.is_char_boundary(byte).then_some(byte);
        }
        let units = units as usize;
        let mut count = 0;
        for (byte, c) in line.char_indices() {
            if count == units {
                return Some(byte);
            }
            count += self.units(c);
            if count > units {
                return None;
            }
        }
        (count == units).then_some(line.len())
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub(super) struct Position {
    line: u32,
    character: u32,
}

impl Document {
    pub fn position(&self, line: u32, byte: usize, encoding: Encoding) -> Result<Position> {
        let line = line.checked_sub(1).context("Document line numbers start at one")?;
        let prefix = self.line(line).and_then(|line| line.get(..byte))
            .context("Invalid source position for language server")?;
        let character = prefix.chars().map(|c| encoding.units(c)).sum::<usize>() as u32;
        Ok(Position { line, character })
    }

    pub fn end(&self, encoding: Encoding) -> Result<Position> {
        let count = self.lines.len() as u32;
        let line = self.line(count - 1).expect("a document always has its first line");
        self.position(count, line.len(), encoding)
    }

    fn line(&self, line: u32) -> Option<&str> {
        let line = line as usize;
        let start = *self.lines.get(line)? as usize;
        let end = self.lines.get(line + 1).map_or(self.text.len(), |end| *end as usize);
        Some(self.text[start..end].trim_end_matches(['\r', '\n']))
    }

    fn hit(&self, range: Range, encoding: Encoding) -> Option<Hit> {
        if range.end < range.start {
            return None;
        }
        let text = self.line(range.start.line)?;
        if text.len() > 64 * 1024 {
            return None;
        }
        let start = encoding.offset(text, range.start.character)?;
        let end_line = self.line(range.end.line)?;
        let end = encoding.offset(end_line, range.end.character)?;
        let end = if range.start.line == range.end.line { end } else { text.len() };
        Some(Hit { path: self.path.clone(), line: range.start.line + 1, start, end, text: text.to_owned() })
    }
}

#[derive(Clone, Copy, Deserialize)]
struct Range {
    start: Position,
    end: Position,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Location<'a> {
    Link {
        #[serde(rename = "targetUri")]
        uri: &'a str,
        #[serde(rename = "targetSelectionRange")]
        range: Range,
    },
    Plain { uri: &'a str, range: Range },
}

/// Reads the places in a server's answers, each once.
pub(super) struct Places<'a> {
    tree: &'a Worktree,
    source: &'a Document,
    encoding: Encoding,
    deadline: Instant,
    seen: HashSet<(String, u32, usize)>,
    /// Where what isn't in the repository is.
    pub outside: Option<String>,
    pub more: bool,
}

impl<'a> Places<'a> {
    pub fn new(tree: &'a Worktree, source: &'a Document, encoding: Encoding, deadline: Instant) -> Self {
        Places { tree, source, encoding, deadline, seen: HashSet::new(), outside: None, more: false }
    }

    pub fn read(&mut self, reply: &Value) -> Result<Vec<Hit>> {
        let locations = match reply {
            Value::Array(values) => values.as_slice(),
            Value::Null => &[],
            Value::Object(_) => std::slice::from_ref(reply),
            _ => anyhow::bail!("The language server's answer isn't a list of places"),
        };
        let mut hits = Vec::new();
        // A server lists the places of a file together.
        let mut last: Option<(&str, Option<Document>)> = None;
        for location in locations {
            if Instant::now() >= self.deadline || hits.len() == LIMIT {
                self.more = true;
                break;
            }
            let Ok(Location::Link { uri, range } | Location::Plain { uri, range }) = Location::deserialize(location) else { continue };
            let doc = if uri == self.source.uri {
                Some(self.source)
            } else {
                if last.as_ref().is_none_or(|(previous, _)| *previous != uri) {
                    last = Some((uri, self.tree.location(uri).ok()));
                }
                last.as_ref().and_then(|(_, doc)| doc.as_ref())
            };
            let Some(doc) = doc else {
                self.outside = Some(format!("Defined in {}", owner(uri)));
                continue;
            };
            if doc.lone_cr {
                self.outside = Some("Unusual line ends".into());
                continue;
            }
            if let Some(hit) = doc.hit(range, self.encoding)
                && self.seen.insert((hit.path.clone(), hit.line, hit.start))
            {
                hits.push(hit);
            }
        }
        Ok(hits)
    }
}

/// What a file outside the repository belongs to: a crate, a module, a package.
fn owner(uri: &str) -> String {
    let path = Url::parse(uri).ok().map(|u| percent_decoded(u.path())).unwrap_or_else(|| uri.to_owned());
    let after = |mark: &str| path.split_once(mark).map(|(_, rest)| rest);
    let first = |rest: &str| rest.split('/').next().unwrap_or(rest).to_owned();
    if let Some(rest) = after("/registry/src/").and_then(|r| r.split_once('/')) {
        return first(rest.1);
    }
    if let Some(rest) = after("/rust/library/").or_else(|| after("/site-packages/")) {
        return first(rest).trim_end_matches(".py").to_owned();
    }
    if let Some(rest) = after("/pkg/mod/") {
        let end = rest.find('@').and_then(|at| rest[at..].find('/').map(|n| at + n)).unwrap_or(rest.len());
        return rest[..end].to_owned();
    }
    let file = path.rsplit('/').next().unwrap_or(&path);
    file.to_owned()
}

fn percent_decoded(path: &str) -> String {
    Url::parse(&format!("file://{path}"))
        .ok()
        .and_then(|u| u.to_file_path().ok())
        .map_or_else(|| path.to_owned(), |p| p.display().to_string())
}

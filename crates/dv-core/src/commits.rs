//! The commits of a range, with their changed files and their individual patches.
//!
//! Every `git log` here shares one revision walk and one set of diff options, so [`list`],
//! [`patches`] and [`DiffDocument::load_commit`](crate::DiffDocument::load_commit) see the
//! same commits in the same order and diff them the same way: merges against their first
//! parent, root commits against the empty tree, renames detected.

use crate::doc::LoadError;
use crate::git::{GitError, PATCH_ARGS, Repo};
use crate::model::{Diff, FileStatus};
use crate::parse;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

/// One commit of a range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// Full object name: what the commit is known by.
    pub sha: Arc<str>,
    /// Parent shas; `files` compare against the first. Empty for a root commit.
    pub parents: Vec<String>,
    /// Author name, `.mailmap` applied.
    pub author: String,
    /// Author time, Unix seconds.
    pub time: i64,
    /// Subject line (`%s`: the message's first paragraph on one line).
    pub subject: String,
    /// Changed files against the first parent (a root commit: the empty tree), in git's order.
    pub files: Vec<CommitFile>,
}

/// The start of a sha, as it is shown.
pub fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

/// A file changed by a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    /// Path after the commit (for a deletion: the deleted path).
    pub path: String,
    /// Path before a rename or copy.
    pub old_path: Option<String>,
    /// A type change (e.g. file → symlink) is `Modified` here; its patch shows a deletion and an addition.
    pub status: FileStatus,
    /// Lines added (0 for binary files).
    pub additions: u32,
    /// Lines deleted (0 for binary files).
    pub deletions: u32,
    /// Binary content: no line counts.
    pub binary: bool,
}

/// Walk and diff options of every `git log` here. Signatures and notes would add output
/// between commits; `--root` and `--diff-merges` override `log.showRoot`/`log.diffMerges`.
const LOG_ARGS: [&str; 6] =
    ["log", "--no-show-signature", "--no-notes", "--encoding=UTF-8", "--root", "--diff-merges=first-parent"];

/// Commits reachable from `target` but not from `base` (`git log base..target`), newest first.
/// Pass shas rather than moving refs to get the same commits from [`patches`].
pub fn list(repo: &Repo, base: &str, target: &str) -> Result<Vec<Commit>, GitError> {
    log(repo, &[], &format!("{base}..{target}"))
}

/// [`list`] without the files of each, which are not read: git compares nothing for it, and is done
/// many times sooner. [`read_files`] has them.
pub fn heads(repo: &Repo, base: &str, target: &str) -> Result<Vec<Commit>, GitError> {
    let mut args = LOG_ARGS.to_vec();
    let range = format!("{base}..{target}");
    // Asked how to compare merges, git shows their patches else.
    args.extend(["--no-patch", "-z", FORMAT, "--end-of-options", &range, "--"]);
    let out = repo.run(&args)?;
    parsed(&args, &out)
}

/// Reads the files of `commits`, which are of [`heads`].
pub fn read_files<'a>(repo: &Repo, commits: impl IntoIterator<Item = &'a mut Commit>) -> Result<(), GitError> {
    let mut commits: Vec<_> = commits.into_iter().collect();
    if commits.is_empty() {
        return Ok(());
    }
    let input: String = commits.iter().flat_map(|c| [&c.sha, "\n"]).collect();
    let mut args = LOG_ARGS.to_vec();
    args.extend(PATCH_ARGS);
    args.extend(["-z", "--raw", "--numstat", FORMAT, "--no-walk=unsorted", "--stdin"]);
    let out = repo.run_with(&args, input.as_bytes())?;
    let mut files: HashMap<Arc<str>, Vec<CommitFile>> = parsed(&args, &out)?.into_iter().map(|c| (c.sha, c.files)).collect();
    for c in &mut commits {
        c.files = files.remove(&c.sha).unwrap_or_default();
    }
    Ok(())
}

/// The last `n` commits of `rev`, newest first.
pub fn latest(repo: &Repo, rev: &str, n: usize) -> Result<Vec<Commit>, GitError> {
    log(repo, &[&format!("--max-count={n}")], rev)
}

/// A commit is NUL + NUL-separated fields + NUL (`-z` ends each header with NUL), then, when it
/// changes anything and that is asked for, "\n" and its NUL-terminated raw and numstat records.
const FORMAT: &str = "--format=%x00%H%x00%P%x00%aN%x00%at%x00%s";

fn log(repo: &Repo, extra: &[&str], range: &str) -> Result<Vec<Commit>, GitError> {
    let mut args = LOG_ARGS.to_vec();
    args.extend(PATCH_ARGS);
    args.extend(["-z", "--raw", "--numstat", FORMAT]);
    args.extend(extra);
    args.extend(["--end-of-options", range, "--"]);
    let out = repo.run(&args)?;
    parsed(&args, &out)
}

fn parsed(args: &[&str], out: &[u8]) -> Result<Vec<Commit>, GitError> {
    parse_log(out).ok_or_else(|| GitError::Failed {
        args: args.join(" "),
        status: "exit status: 0".into(),
        stderr: "unexpected output".into(),
    })
}

/// A commit that a text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// Full object name.
    pub sha: String,
    /// Its first parent; none: a root commit.
    pub parent: Option<String>,
    /// The first line of its message.
    pub subject: String,
}

/// The commits that `names` are, by name: each a hash or the start of one (`6960e94`), and what
/// may come after it (`6960e94^`, `6960e94~2`). Those that are none, or of several, are left out.
pub fn named(repo: &Repo, names: &[String]) -> Result<HashMap<String, Named>, GitError> {
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    let lines = |of: &mut dyn Iterator<Item = &str>| of.map(|n| format!("{n}\n")).collect::<String>();
    // A partial clone would ask its remote for one it doesn't have.
    let repo = repo.clone().offline();
    let asked: Vec<String> = names.iter().map(|n| format!("{n}^{{commit}}")).collect();
    let out = repo.run_with(&["cat-file", "--batch-check"], lines(&mut asked.iter().map(String::as_str)).as_bytes())?;
    let out = String::from_utf8_lossy(&out);
    // A line for each: `<sha> commit <size>`, or why there is none.
    let is_commit = |line: &str| line.split_once(" commit ").map(|(sha, _)| sha.to_owned()).filter(|sha| sha.bytes().all(|b| b.is_ascii_hexdigit()));
    let shas: Vec<(&String, String)> = names
        .iter()
        .zip(out.lines())
        .filter_map(|(name, line)| Some((name, is_commit(line)?)))
        // A branch can be called like the start of a hash.
        .filter(|(name, sha)| name.contains(['^', '~']) || sha.starts_with(&name.to_ascii_lowercase()))
        .collect();
    if shas.is_empty() {
        return Ok(HashMap::new());
    }
    // As the list of commits has them: a shallow clone's last has no parent, say.
    let args = ["log", "--stdin", "--no-walk=unsorted", "--no-show-signature", "--no-notes", "--encoding=UTF-8", "-z", "--format=%H%x00%P%x00%s"];
    let out = repo.run_with(&args, lines(&mut shas.iter().map(|(_, sha)| sha.as_str())).as_bytes())?;
    let out = String::from_utf8_lossy(&out);
    let fields: Vec<&str> = out.split('\0').collect();
    let known: HashMap<&str, Named> = fields
        .as_chunks()
        .0
        .iter()
        .map(|&[sha, parents, subject]| (sha, Named { sha: sha.to_owned(), parent: parents.split_whitespace().next().map(str::to_owned), subject: subject.to_owned() }))
        .collect();
    Ok(shas.into_iter().filter_map(|(name, sha)| Some((name.clone(), known.get(sha.as_str())?.clone()))).collect())
}

/// Commits of `base..target` that no remote-tracking ref contains; `None` when the
/// repository has no remotes (nothing to have pushed to).
pub fn unpushed(repo: &Repo, base: &str, target: &str) -> Result<Option<std::collections::HashSet<String>>, GitError> {
    if repo.run(&["remote"])?.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let range = format!("{base}..{target}");
    // `--not --remotes --not`: exclude everything on a remote, then back to normal for the range.
    let out = repo.run(&["rev-list", "--not", "--remotes", "--not", "--end-of-options", &range])?;
    Ok(Some(String::from_utf8_lossy(&out).lines().map(str::to_owned).collect()))
}

/// The diff of each commit of [`list`], by its sha, from a single `git log -p` run, with
/// `context` lines of context.
pub fn patches(repo: &Repo, base: &str, target: &str, context: u32) -> Result<Vec<(Arc<str>, Diff)>, LoadError> {
    let range = format!("{base}..{target}");
    let out = log_patches(repo, &[], &range, context)?;
    let diffs = split_patches(&out).par_iter().map(|(sha, p)| Ok((String::from_utf8_lossy(sha).into(), parse::parse(p)?))).collect::<Result<Vec<_>, LoadError>>()?;
    Ok(diffs)
}

/// `git log -p` output for `rev` (with `extra` walk options): per commit a line of NUL + sha,
/// then its patch in the format `parse::parse` reads.
pub(crate) fn log_patches(repo: &Repo, extra: &[&str], rev: &str, context: u32) -> Result<Vec<u8>, GitError> {
    let u = format!("-U{context}");
    let mut args = LOG_ARGS.to_vec();
    args.extend(PATCH_ARGS);
    args.extend(["-p", &u, "--format=%x00%H"]);
    args.extend(extra);
    args.extend(["--end-of-options", rev, "--"]);
    repo.run(&args)
}

/// The sha and the patch of each commit in [`log_patches`] output. Its header is the only kind of
/// line that starts with NUL: patch lines start with a marker (` `, `+`, `-`, `\`) or a keyword.
pub(crate) fn split_patches(out: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut starts = Vec::new();
    let mut from = 0;
    while let Some(p) = out[from..].iter().position(|&b| b == 0) {
        let at = from + p;
        if at == 0 || out[at - 1] == b'\n' {
            starts.push(at);
        }
        from = at + 1;
    }
    starts
        .iter()
        .enumerate()
        .map(|(k, &start)| {
            let chunk = &out[start..starts.get(k + 1).copied().unwrap_or(out.len())];
            let header = chunk.iter().position(|&b| b == b'\n').unwrap_or(chunk.len());
            (&chunk[1..header], chunk.get(header + 1..).unwrap_or_default())
        })
        .collect()
}

/// Reads NUL-terminated fields.
struct Fields<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Fields<'a> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    /// Bytes up to the next NUL, which is consumed.
    fn next(&mut self) -> Option<&'a [u8]> {
        let rest = &self.s[self.i..];
        let n = rest.iter().position(|&b| b == 0)?;
        self.i += n + 1;
        Some(&rest[..n])
    }

    fn text(&mut self) -> Option<String> {
        self.next().map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

/// Parses `git log` output in [`FORMAT`]; `None` if it isn't shaped as expected.
fn parse_log(out: &[u8]) -> Option<Vec<Commit>> {
    let mut f = Fields { s: out, i: 0 };
    let mut commits = Vec::new();
    loop {
        while f.peek() == Some(0) {
            f.i += 1;
        }
        if f.peek().is_none() {
            return Some(commits);
        }
        let sha = f.text()?;
        let parents = f.text()?.split(' ').filter(|p| !p.is_empty()).map(str::to_owned).collect();
        let author = f.text()?;
        let time = std::str::from_utf8(f.next()?).ok()?.parse().ok()?;
        let subject = f.text()?;
        let mut files = Vec::new();
        if f.peek() == Some(b'\n') {
            f.i += 1;
            // Raw: `:<old mode> <new mode> <old object> <new object> <status>[score]` NUL
            // path NUL, plus the new path NUL for renames and copies.
            while f.peek() == Some(b':') {
                let letter = *f.next()?.rsplit(|&b| b == b' ').next()?.first()?;
                let first = f.text()?;
                let (path, old_path) = match letter {
                    b'R' | b'C' => (f.text()?, Some(first)),
                    _ => (first, None),
                };
                let status = match letter {
                    b'A' => FileStatus::Added,
                    b'D' => FileStatus::Deleted,
                    b'R' => FileStatus::Renamed,
                    b'C' => FileStatus::Copied,
                    _ => FileStatus::Modified,
                };
                files.push(CommitFile { path, old_path, status, additions: 0, deletions: 0, binary: false });
            }
            // Numstat, same order: `<added> TAB <deleted> TAB` then path NUL, or for renames and
            // copies NUL old NUL new NUL; `-` counts for binary files.
            let mut k = 0;
            while f.peek().is_some_and(|b| b.is_ascii_digit() || b == b'-') {
                let mut parts = f.next()?.splitn(3, |&b| b == b'\t');
                let (added, deleted, path) = (parts.next()?, parts.next()?, parts.next()?);
                let path = if path.is_empty() {
                    f.next()?;
                    f.next()?
                } else {
                    path
                };
                // Compared as the raw paths were read (lossily, when not UTF-8).
                let path = String::from_utf8_lossy(path);
                let at = if files.get(k).is_some_and(|c: &CommitFile| c.path == path) {
                    Some(k)
                } else {
                    files.iter().position(|c| c.path == path)
                };
                if let Some(c) = at.map(|i| &mut files[i]) {
                    if added == b"-" {
                        c.binary = true;
                    } else {
                        c.additions = std::str::from_utf8(added).ok()?.parse().ok()?;
                        c.deletions = std::str::from_utf8(deleted).ok()?.parse().ok()?;
                    }
                }
                k += 1;
            }
        }
        commits.push(Commit { sha: sha.into(), parents, author, time, subject, files });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_raw_and_numstat_records() {
        let out = b"\0aaa\0p1 p2\0Ann\x00100\0merge\0\n:100644 100644 1 2 M\0a\tb.txt\0:100644 100644 3 4 R090\0old\0new\0:000000 100644 0 5 A\0bin\0\
1\t2\ta\tb.txt\0\
3\t0\t\0old\0new\0\
-\t-\tbin\0\
\0bbb\0\0Bob\0-5\0empty\0";
        let commits = parse_log(out).unwrap();
        assert_eq!(commits.len(), 2);
        let c = &commits[0];
        assert_eq!((&*c.sha, c.parents.len(), c.author.as_str(), c.time), ("aaa", 2, "Ann", 100));
        let file = |path: &str, old: Option<&str>, status, additions, deletions, binary| CommitFile {
            path: path.into(),
            old_path: old.map(Into::into),
            status,
            additions,
            deletions,
            binary,
        };
        assert_eq!(
            c.files,
            vec![
                file("a\tb.txt", None, FileStatus::Modified, 1, 2, false),
                file("new", Some("old"), FileStatus::Renamed, 3, 0, false),
                file("bin", None, FileStatus::Added, 0, 0, true),
            ]
        );
        let c = &commits[1];
        assert_eq!((c.parents.len(), c.time, c.subject.as_str(), c.files.len()), (0, -5, "empty", 0));
        assert!(parse_log(b"\0aaa\0\0Ann\0not a time\0s\0").is_none());
        assert_eq!(parse_log(b""), Some(Vec::new()));
    }

    #[test]
    fn counts_files_whose_names_are_not_utf8() {
        let out = b"\0aaa\0\0Ann\x00100\0s\0\n:000000 100644 0 1 A\0x\xff.txt\0:000000 100644 0 2 A\0y\xfe.bin\0\
10\t0\tx\xff.txt\0\
-\t-\ty\xfe.bin\0";
        let commits = parse_log(out).unwrap();
        let f = &commits[0].files;
        assert_eq!((f[0].additions, f[0].binary), (10, false));
        assert!(f[1].binary);
    }

    #[test]
    fn splits_patches_at_header_lines_only() {
        let out = b"\0aaa\n\ndiff --git a/x b/x\n+a\0b\n\0bbb\n\0ccc\n\ndiff --git a/y b/y\n";
        let parts = split_patches(out);
        let of = |sha: &'static str, patch: &'static str| (sha.as_bytes(), patch.as_bytes());
        assert_eq!(parts, [of("aaa", "\ndiff --git a/x b/x\n+a\0b\n"), of("bbb", ""), of("ccc", "\ndiff --git a/y b/y\n")]);
        assert!(split_patches(b"").is_empty());
    }
}

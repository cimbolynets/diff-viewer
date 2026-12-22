//! `--json` output: one document per command on stdout, pretty-printed when stdout is a
//! terminal. Field names are stable. Paths are strings: repository paths are relative to
//! the worktree root; non-UTF-8 bytes in paths and line text are replaced with U+FFFD.
//! Absent values are `null`. Enum values are kebab-case: presets as `--preset` takes them,
//! cards `binary`, `lockfile`, `generated`, `deleted`, `large`, `no-content`, line kinds
//! `context`, `added`, `removed`, `no-newline`.

use dv_core::compare::Preset;
use serde::Serialize;

/// `dv info --json`.
#[derive(Clone, Debug, Serialize)]
pub struct Info {
    /// Display name: the main worktree's directory name.
    pub name: String,
    /// Top level of the worktree containing PATH.
    pub root: String,
    /// The main worktree.
    pub main_root: String,
    /// HEAD of `root`.
    pub head: Head,
    pub remotes: Vec<String>,
    /// The remote compared with; null without remotes.
    pub remote: Option<String>,
    /// Base branch (short local name); null when none was detected.
    pub base: Option<String>,
    /// The branch the presets are for: `--branch`, else the checked-out one (`HEAD` when detached).
    pub branch: String,
    /// Presets whose refs exist for `branch`, in the app's order.
    pub presets: Vec<Preset>,
    /// What `dv files` etc. use without compare options; null when nothing can be compared.
    pub default_preset: Option<Preset>,
    /// Local branches, newest tip first.
    pub branches: Vec<Branch>,
    /// Main worktree first.
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Head {
    Branch {
        name: String,
    },
    Detached {
        sha: String,
    },
    /// A branch without commits.
    Unborn {
        name: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Branch {
    pub name: String,
    pub sha: String,
    /// Committer date of the tip, Unix seconds.
    pub time: i64,
    /// e.g. `origin/feat`; null when none is configured.
    pub upstream: Option<String>,
    /// The upstream is configured but its ref is gone.
    pub upstream_gone: bool,
    pub ahead_upstream: u32,
    pub behind_upstream: u32,
    /// Against the base branch (local if it exists, else remote); 0 without a base.
    pub ahead_base: u32,
    pub behind_base: u32,
    /// Worktree that has it checked out.
    pub worktree: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Worktree {
    pub path: String,
    pub head: Head,
    /// The main worktree.
    pub main: bool,
    pub locked: bool,
    /// Its directory is gone.
    pub prunable: bool,
    /// Changed and untracked files (`git status` entries); null when it can't be read.
    pub dirty: Option<usize>,
}

/// What was compared; part of `files`, `diff` and `search` output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Comparison {
    /// The reviewed branch (`HEAD` when detached).
    pub branch: String,
    /// The preset; null for `--base`.
    pub preset: Option<Preset>,
    /// `base...target` (from the merge base) or `base..target`; `working tree` as target.
    pub range: String,
    pub base: String,
    /// null = the working tree (tracked changes plus untracked files).
    pub target: Option<String>,
    pub merge_base: bool,
}

/// One changed file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct File {
    /// `A`, `M`, `D`, `R` or `C`.
    pub status: String,
    /// New path; the old one for a deletion.
    pub path: String,
    /// Source of a rename or copy, else null.
    pub old_path: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
    /// How the app collapses it: `binary`, `lockfile`, `generated`, `deleted`, `large`,
    /// `no-content` (mode change, or rename without content changes); null when shown.
    pub card: Option<&'static str>,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub files: usize,
    pub additions: u64,
    pub deletions: u64,
}

/// `dv files --json`. Files in tree order (folders first, then names).
#[derive(Clone, Debug, Serialize)]
pub struct Files {
    pub comparison: Comparison,
    pub files: Vec<File>,
    pub totals: Totals,
}

/// `dv log --json`. Commits newest first, as `git log` lists them.
#[derive(Clone, Debug, Serialize)]
pub struct Log {
    pub comparison: Comparison,
    pub commits: Vec<Commit>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    /// Author time, Unix seconds.
    pub time: i64,
    pub subject: String,
    /// On no remote-tracking branch; null when the repository has no remotes.
    pub unpushed: Option<bool>,
    pub additions: u64,
    pub deletions: u64,
    /// Against the first parent, in git's order.
    pub files: Vec<CommitFile>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommitFile {
    /// `A`, `M` (also a change of type, such as a file made a link), `D`, `R` or `C`.
    pub status: String,
    pub path: String,
    pub old_path: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
}

/// `dv diff --json`. Files in tree order.
#[derive(Clone, Debug, Serialize)]
pub struct Diff<'a> {
    pub comparison: Comparison,
    pub files: Vec<DiffFile<'a>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiffFile<'a> {
    #[serde(flatten)]
    pub file: File,
    pub hunks: Vec<Hunk<'a>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hunk<'a> {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    /// Heading after the `@@` (e.g. the enclosing function); may be empty.
    pub section: &'a str,
    pub lines: Vec<Line<'a>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Line<'a> {
    /// `context`, `added`, `removed`, or `no-newline` (git's marker for the line before).
    pub kind: &'static str,
    /// 1-based; null on the side the line isn't on.
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    /// Without the leading `+`/`-`/space.
    pub text: &'a str,
    /// The line ends with CRLF; only said in files where that differs between changed lines.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cr: bool,
}

/// `dv search --json`. Matches in display order: by file (tree order), then line.
#[derive(Clone, Debug, Serialize)]
pub struct Search<'a> {
    pub comparison: Comparison,
    pub query: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub matches: Vec<Match<'a>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Match<'a> {
    /// The file's path (new path; the old one for a deletion).
    pub path: &'a str,
    /// Source of a rename or copy, else null.
    pub old_path: Option<&'a str>,
    /// `context`, `added` or `removed`.
    pub kind: &'static str,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    /// 1-based byte column of the match (like `git grep --column`).
    pub column: u32,
    /// Byte range of the match in `text`.
    pub start: u32,
    pub end: u32,
    /// The line; of one over 1,000 bytes, the part around the match.
    pub text: &'a str,
    /// Whether `text` is only a part of the line.
    pub cut: bool,
    /// Whether the line goes on after `text`.
    #[serde(skip)]
    pub cut_after: bool,
}

/// `dv agents --json`, by name.
#[derive(Clone, Debug, Serialize)]
pub struct Agents {
    pub agents: Vec<Agent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Agent {
    pub name: String,
    /// The app's copy of its avatar.
    pub avatar: Option<std::path::PathBuf>,
}

/// `dv comments --json`, by number.
#[derive(Clone, Debug, Serialize)]
pub struct Comments {
    pub branch: String,
    /// How many there are of each on the branch, listed here or not: without those of `agents`,
    /// unless they are asked for.
    pub open: usize,
    pub resolved: usize,
    /// Open ones that agents began, and the user hasn't answered.
    pub agents: usize,
    pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Comment {
    /// Its number, for `dv reply` and `dv resolve`.
    pub id: u32,
    /// Null while it is open.
    pub resolved: Option<CommentResolved>,
    /// The file's path now (a renamed file's new one).
    pub path: String,
    /// `new`, or `old`: on a line as it was before the changes.
    pub side: &'static str,
    /// The commented lines now; null when they or the file are gone.
    pub start: Option<u32>,
    pub end: Option<u32>,
    /// What happened to them since: `none`, `line-changed`, `line-removed` or `file-removed`.
    pub change: &'static str,
    /// The lines now, with one around them; empty when gone.
    pub lines: Vec<CommentLine>,
    /// What was commented on.
    pub written: CommentWritten,
    /// The comment, then the replies.
    pub messages: Vec<CommentMessage>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommentResolved {
    /// `user`, or the agent's name.
    pub by: String,
    /// Unix seconds.
    pub time: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommentLine {
    pub line: u32,
    /// A commented line, not one around them.
    pub commented: bool,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommentWritten {
    /// The commit reviewed (for uncommitted code the last one before it).
    pub commit: String,
    pub path: String,
    pub start: u32,
    pub end: u32,
    pub lines: Vec<CommentLine>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommentMessage {
    /// `user`, or the agent's name.
    pub author: String,
    pub text: String,
    /// Unix seconds.
    pub time: i64,
}

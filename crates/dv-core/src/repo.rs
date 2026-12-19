//! What the app shows about a repository besides diffs: worktrees, branches, remotes and
//! the base branch, plus status, merge bases and revision lookup. All of it reads only,
//! except [`fetch`].

use crate::git::{GitError, Repo};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    /// On a branch (short name).
    Branch(String),
    /// Detached at a commit (full sha).
    Detached(String),
    /// On a branch that has no commits yet (short name).
    Unborn(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: Head,
    /// The repository's main worktree (not a linked one).
    pub is_main: bool,
    pub locked: bool,
    /// Its directory is gone; `git worktree prune` would remove it.
    pub prunable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// Short name, e.g. `feat/x`.
    pub name: String,
    pub sha: String,
    /// Committer date of the tip, Unix seconds.
    pub time: i64,
    /// Short name of the configured upstream, e.g. `origin/feat/x`.
    pub upstream: Option<String>,
    /// The upstream is configured but its ref no longer exists.
    pub upstream_gone: bool,
    pub ahead_upstream: u32,
    pub behind_upstream: u32,
    /// Commits ahead of / behind [`RepoInfo::base_ref`]; 0 when there is no base.
    pub ahead_base: u32,
    pub behind_base: u32,
    /// The worktree that has this branch checked out.
    pub worktree: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoInfo {
    /// Top level of the worktree containing the opened path.
    pub root: PathBuf,
    /// The main worktree (for a bare repository with linked worktrees: the bare repository).
    pub main_root: PathBuf,
    /// Display name: the main worktree's directory name.
    pub name: String,
    /// HEAD of `root`.
    pub head: Head,
    /// Sorted by name.
    pub remotes: Vec<String>,
    /// The remote to compare with: the current branch's upstream remote, else `origin`,
    /// else the first remote.
    pub remote: Option<String>,
    /// Short name of the base branch, e.g. `main`: what `<remote>/HEAD` points to, else
    /// the first of [`BASE_CANDIDATES`] that exists locally or on `remote`.
    pub base: Option<String>,
    /// Local branches, newest tip first (then by name).
    pub branches: Vec<Branch>,
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusEntry {
    /// Path relative to the worktree root.
    pub path: String,
    /// Source of a rename or copy.
    pub orig_path: Option<String>,
    /// `X` of `git status --porcelain`: the index against HEAD (`?` for untracked).
    pub index: u8,
    /// `Y`: the working tree against the index (`?` for untracked).
    pub worktree: u8,
}

/// Base branch names tried in order when the remote's HEAD doesn't name one.
pub const BASE_CANDIDATES: [&str; 4] = ["main", "master", "trunk", "develop"];

/// Local branches with their upstream state, `<remote>/HEAD` symrefs and the remote
/// refs among [`BASE_CANDIDATES`].
const REFS_FORMAT: &str = "--format=%(refname)%00%(symref)%00%(HEAD)%00%(upstream:remotename)%00%(objectname)\
    %00%(committerdate:unix)%00%(upstream)%00%(upstream:track,nobracket)";

impl RepoInfo {
    /// Reads the repository containing `path` (any directory inside a main or linked
    /// worktree). Runs four git processes in parallel, then, when there is a base
    /// branch, one more for the branches' ahead/behind counts against it.
    ///
    /// Worktrees are in git's order: the main one first, then linked ones by path.
    pub fn load(path: &Path) -> Result<RepoInfo, GitError> {
        let repo = Repo::new(path);
        let candidates: Vec<String> = BASE_CANDIDATES.iter().map(|c| format!("refs/remotes/*/{c}")).collect();
        let mut refs_args = vec!["for-each-ref", REFS_FORMAT, "refs/heads/", "refs/remotes/*/HEAD"];
        refs_args.extend(candidates.iter().map(String::as_str));
        let (top, worktrees, remotes, refs) = std::thread::scope(|s| {
            let top = s.spawn(|| {
                repo.run(&["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir"])
            });
            let worktrees = s.spawn(|| repo.run(&["worktree", "list", "--porcelain", "-z"]));
            let remotes = s.spawn(|| repo.run(&["remote"]));
            let refs = repo.run(&refs_args);
            let join = "git thread panicked";
            (top.join().expect(join), worktrees.join().expect(join), remotes.join().expect(join), refs)
        });
        let top = top?;
        let top: Vec<&[u8]> = top.split(|&b| b == b'\n').collect();
        let root = path_from(top[0]);
        let in_main_worktree = top.get(1) == top.get(2);
        let mut listed = parse_worktrees(&worktrees?);
        let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
        let root_canonical = canonical(&root);
        let mut current = listed.iter().position(|w| w.path == root || canonical(&w.path) == root_canonical);
        // git lists the main worktree as the git directory's parent, which is wrong for
        // submodules and `--separate-git-dir` checkouts.
        if current.is_none() && in_main_worktree && listed.first().is_some_and(|w| !w.bare) {
            listed[0].path = root.clone();
            current = Some(0);
        }
        let remotes: Vec<String> = remotes?.split(|&b| b == b'\n').filter(|l| !l.is_empty()).map(lossy).collect();
        let Refs { mut branches, upstream_remote, remote_heads, remote_refs } = Refs::parse(&refs?);

        let remote = upstream_remote
            .filter(|r| remotes.contains(r))
            .or_else(|| remotes.iter().find(|r| *r == "origin").cloned())
            .or_else(|| remotes.first().cloned());
        let local: HashSet<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        let on_remote = |name: &str| remote.as_ref().is_some_and(|r| remote_refs.contains(&format!("{r}/{name}")));
        let base = remote
            .as_ref()
            .and_then(|r| remote_heads.get(r).cloned())
            .or_else(|| BASE_CANDIDATES.iter().find(|c| local.contains(**c) || on_remote(c)).map(|c| c.to_string()));
        let base_full = base.as_ref().map(|b| match &remote {
            Some(r) if !local.contains(b.as_str()) => format!("refs/remotes/{r}/{b}"),
            _ => format!("refs/heads/{b}"),
        });
        drop(local);

        // `)` would end the atom; no real base branch has one.
        if let Some(base_full) = base_full.filter(|b| !b.contains(')')) {
            let counts = ahead_behind(&repo, &base_full)?;
            for b in &mut branches {
                (b.ahead_base, b.behind_base) = counts.get(&b.name).copied().unwrap_or_default();
            }
        }
        let checked_out: HashMap<&str, &Path> = listed
            .iter()
            .rev()
            .filter_map(|w| match &w.head {
                Some(Head::Branch(b)) => Some((b.as_str(), w.path.as_path())),
                _ => None,
            })
            .collect();
        for b in &mut branches {
            b.worktree = checked_out.get(b.name.as_str()).map(|p| p.to_path_buf());
        }
        branches.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));

        let head = match current.and_then(|i| listed[i].head.clone()) {
            Some(h) => h,
            None => read_head(&repo)?,
        };
        let main_root = listed.first().map_or_else(|| root.clone(), |w| w.path.clone());
        let name = repo_name(&main_root, listed.first().is_some_and(|w| w.bare));
        let worktrees = listed
            .into_iter()
            .enumerate()
            .filter_map(|(i, w)| {
                Some(Worktree { path: w.path, head: w.head?, is_main: i == 0, locked: w.locked, prunable: w.prunable })
            })
            .collect();
        Ok(RepoInfo { root, main_root, name, head, remotes, remote, base, branches, worktrees })
    }

    /// The ref to compare branches with: the local base branch if it exists, else
    /// `<remote>/<base>`.
    pub fn base_ref(&self) -> Option<String> {
        let base = self.base.as_ref()?;
        if self.branches.iter().any(|b| &b.name == base) {
            return Some(base.clone());
        }
        Some(match &self.remote {
            Some(r) => format!("{r}/{base}"),
            None => base.clone(),
        })
    }
}

/// The ref listing of [`REFS_FORMAT`], parsed.
#[derive(Default)]
struct Refs {
    /// Without base counts and worktrees, unsorted.
    branches: Vec<Branch>,
    /// Remote of the current branch's upstream (`.` for a local upstream).
    upstream_remote: Option<String>,
    /// Remote name → branch its `HEAD` points to. A dangling `HEAD` isn't listed.
    remote_heads: HashMap<String, String>,
    /// Existing `<remote>/<candidate>` refs.
    remote_refs: HashSet<String>,
}

impl Refs {
    fn parse(out: &[u8]) -> Refs {
        let mut refs = Refs::default();
        for line in out.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
            let f: Vec<String> = line.split(|&b| b == 0).map(lossy).collect();
            let [refname, symref, head, upstream_remote, sha, time, upstream, track] = &f[..] else { continue };
            if let Some(name) = refname.strip_prefix("refs/heads/") {
                if head == "*" && !upstream_remote.is_empty() {
                    refs.upstream_remote = Some(upstream_remote.clone());
                }
                let (mut ahead_upstream, mut behind_upstream) = (0, 0);
                for part in track.split(", ") {
                    if let Some(n) = part.strip_prefix("ahead ") {
                        ahead_upstream = n.parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix("behind ") {
                        behind_upstream = n.parse().unwrap_or(0);
                    }
                }
                refs.branches.push(Branch {
                    name: name.to_owned(),
                    sha: sha.clone(),
                    time: time.parse().unwrap_or(0),
                    upstream: (!upstream.is_empty()).then(|| short_ref(upstream)),
                    upstream_gone: track == "gone",
                    ahead_upstream,
                    behind_upstream,
                    ahead_base: 0,
                    behind_base: 0,
                    worktree: None,
                });
            } else if let Some(rest) = refname.strip_prefix("refs/remotes/") {
                if let Some(remote) = rest.strip_suffix("/HEAD").filter(|_| !symref.is_empty()) {
                    if let Some(target) = symref.strip_prefix(&format!("refs/remotes/{remote}/")) {
                        refs.remote_heads.insert(remote.to_owned(), target.to_owned());
                    }
                } else {
                    refs.remote_refs.insert(rest.to_owned());
                }
            }
        }
        refs
    }
}

/// Commits each local branch is ahead of and behind `base` (a full ref name), by short
/// name. One `for-each-ref` call; without a commit-graph file git walks the whole
/// history once for it.
fn ahead_behind(repo: &Repo, base: &str) -> Result<HashMap<String, (u32, u32)>, GitError> {
    let format = format!("--format=%(refname)%00%(ahead-behind:{base})");
    let out = repo.run(&["for-each-ref", &format, "refs/heads/"])?;
    Ok(out
        .split(|&b| b == b'\n')
        .filter_map(|line| {
            let line = std::str::from_utf8(line).ok()?;
            let (refname, counts) = line.split_once('\0')?;
            let (a, b) = counts.split_once(' ')?;
            Some((short_ref(refname), (a.parse().ok()?, b.parse().ok()?)))
        })
        .collect())
}

/// One `worktree list --porcelain` entry. `head` is `None` for a bare repository.
struct ListedWorktree {
    path: PathBuf,
    head: Option<Head>,
    bare: bool,
    locked: bool,
    prunable: bool,
}

/// Parses `git worktree list --porcelain -z`: NUL-terminated `key[ value]` fields,
/// records separated by an empty field.
fn parse_worktrees(out: &[u8]) -> Vec<ListedWorktree> {
    let mut list = Vec::new();
    for record in out.split(|&b| b == 0).collect::<Vec<_>>().split(|f| f.is_empty()) {
        let (mut path, mut sha, mut branch) = (None, None, None);
        let (mut bare, mut locked, mut prunable) = (false, false, false);
        for field in record {
            let (key, value) = match field.iter().position(|&b| b == b' ') {
                Some(i) => (&field[..i], &field[i + 1..]),
                None => (&field[..], &[][..]),
            };
            match key {
                b"worktree" => path = Some(path_from(value)),
                b"HEAD" => sha = Some(lossy(value)),
                b"branch" => branch = Some(short_ref(&lossy(value))),
                b"bare" => bare = true,
                b"locked" => locked = true,
                b"prunable" => prunable = true,
                _ => {}
            }
        }
        let Some(path) = path else { continue };
        let head = match (branch, sha) {
            (Some(b), Some(s)) if s.bytes().all(|c| c == b'0') => Some(Head::Unborn(b)),
            (Some(b), _) => Some(Head::Branch(b)),
            (None, Some(s)) => Some(Head::Detached(s)),
            (None, None) => None,
        };
        list.push(ListedWorktree { path, head, bare, locked, prunable });
    }
    list
}

/// HEAD read directly, for when the worktree list doesn't show the opened worktree.
fn read_head(repo: &Repo) -> Result<Head, GitError> {
    let symref = repo.run_allowing(&["symbolic-ref", "-q", "HEAD"], 1)?;
    let sha = repo.run_allowing(&["rev-parse", "-q", "--verify", "HEAD"], 1)?;
    let text = |b: Vec<u8>| lossy(trim_newline(&b));
    Ok(match (symref.map(text), sha.map(text)) {
        (Some(r), Some(_)) => Head::Branch(short_ref(&r)),
        (Some(r), None) => Head::Unborn(short_ref(&r)),
        (None, sha) => Head::Detached(sha.unwrap_or_default()),
    })
}

/// The main worktree's directory name; for a bare repository without its `.git` suffix
/// (or the parent's name for a hidden one such as `.bare`).
fn repo_name(main_root: &Path, bare: bool) -> String {
    let file = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = file(main_root);
    if !bare {
        return name;
    }
    match name.strip_suffix(".git").unwrap_or(&name) {
        n if n.is_empty() || n.starts_with('.') => main_root.parent().map(file).unwrap_or(name),
        n => n.to_owned(),
    }
}

/// `refs/heads/x` → `x`, `refs/remotes/origin/x` → `origin/x`.
fn short_ref(r: &str) -> String {
    r.strip_prefix("refs/heads/").or_else(|| r.strip_prefix("refs/remotes/")).unwrap_or(r).to_owned()
}

/// Entries of `git status --porcelain=v1 -z --untracked-files=all` for the worktree
/// containing `worktree`, in git's order (by path). Paths are relative to its root.
pub fn status(worktree: &Path) -> Result<Vec<StatusEntry>, GitError> {
    let out = Repo::new(worktree).run(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--renames"])?;
    let mut fields = out.split(|&b| b == 0);
    let mut entries = Vec::new();
    while let Some(f) = fields.next() {
        if f.len() < 4 {
            continue;
        }
        let (index, worktree) = (f[0], f[1]);
        // A rename or copy is followed by its source path.
        let orig_path = if matches!(index, b'R' | b'C') || matches!(worktree, b'R' | b'C') {
            fields.next().map(lossy)
        } else {
            None
        };
        entries.push(StatusEntry { path: lossy(&f[3..]), orig_path, index, worktree });
    }
    Ok(entries)
}

/// Best common ancestor of `a` and `b`; `None` when their histories are unrelated.
pub fn merge_base(repo: &Repo, a: &str, b: &str) -> Result<Option<String>, GitError> {
    Ok(repo.run_allowing(&["merge-base", "--end-of-options", a, b], 1)?.map(|o| lossy(trim_newline(&o))))
}

/// Full sha of the commit `rev` names (tags peeled); `None` if there is none.
pub fn resolve(repo: &Repo, rev: &str) -> Result<Option<String>, GitError> {
    let commit = format!("{rev}^{{commit}}");
    Ok(repo.run_allowing(&["rev-parse", "--verify", "-q", "--end-of-options", &commit], 1)?.map(|o| lossy(trim_newline(&o))))
}

/// What kind of ref a [`RefEntry`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

/// A branch or tag that a comparison can name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefEntry {
    /// Short name: `main`, `origin/main`, `v1.0.0`.
    pub name: String,
    pub kind: RefKind,
    /// Commit (or annotated tag) time, Unix seconds.
    pub time: i64,
}

/// Local and remote branches and tags, newest first (remotes' `HEAD` left out).
pub fn list_refs(repo: &Repo) -> Result<Vec<RefEntry>, GitError> {
    let out = repo.run(&["for-each-ref", "--format=%(refname)%00%(creatordate:unix)", "refs/heads", "refs/remotes", "refs/tags"])?;
    let mut refs: Vec<RefEntry> = lossy(&out)
        .lines()
        .filter_map(|l| {
            let (full, time) = l.split_once('\0')?;
            let (kind, name) = if let Some(n) = full.strip_prefix("refs/heads/") {
                (RefKind::Local, n)
            } else if let Some(n) = full.strip_prefix("refs/remotes/") {
                (RefKind::Remote, n)
            } else {
                (RefKind::Tag, full.strip_prefix("refs/tags/")?)
            };
            if kind == RefKind::Remote && (name.ends_with("/HEAD") || !name.contains('/')) {
                return None;
            }
            Some(RefEntry { name: name.to_owned(), kind, time: time.trim().parse().unwrap_or(0) })
        })
        .collect();
    refs.sort_by(|a, b| b.time.cmp(&a.time).then(a.kind.cmp(&b.kind)).then_with(|| a.name.cmp(&b.name)));
    Ok(refs)
}

/// `git fetch --prune <remote>`: the only operation here that writes to the repository.
/// It updates `remote`'s remote-tracking refs (removing those deleted on the remote) and,
/// as git does by default, adds tags that point into the fetched history and writes
/// `FETCH_HEAD` (whose time [`fetched_at`] reports). It leaves the index, working tree,
/// local branches and tags alone (even with `fetch.pruneTags`) and skips automatic
/// maintenance and submodules. Never prompts for credentials (fails instead).
pub fn fetch(repo: &Repo, remote: &str) -> Result<(), GitError> {
    repo.run(&[
        "fetch",
        "--prune",
        "--no-prune-tags",
        "--no-auto-maintenance",
        "--no-recurse-submodules",
        "--end-of-options",
        remote,
    ])?;
    Ok(())
}

/// When the repository was last fetched: the time of `FETCH_HEAD`, the main worktree's or
/// this one's (each worktree has its own), whichever is later.
pub fn fetched_at(repo: &Repo) -> Option<std::time::SystemTime> {
    let out = repo.run(&["rev-parse", "--path-format=absolute", "--git-common-dir", "--git-path", "FETCH_HEAD"]).ok()?;
    let mut lines = out.split(|&b| b == b'\n').filter(|l| !l.is_empty());
    let common = path_from(lines.next()?).join("FETCH_HEAD");
    let own = lines.next().map(path_from);
    [Some(common), own].into_iter().flatten().filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).max()
}

fn trim_newline(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\n").unwrap_or(b)
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn path_from(b: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(b))
}

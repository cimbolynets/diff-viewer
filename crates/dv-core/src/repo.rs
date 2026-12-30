//! What the app shows about a repository besides diffs: worktrees, branches, remotes and
//! the base branch, plus status, merge bases and revision lookup. All of it reads only,
//! except [`fetch`].

use crate::git::{DiffSpec, GitError, Repo, Target};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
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
    /// What git takes for this branch and nothing else: its name, or `heads/feat/x` when a
    /// tag, say, has the same.
    pub rev: String,
    pub sha: String,
    /// Committer date of the tip, Unix seconds.
    pub time: i64,
    /// Short name of the configured upstream, e.g. `origin/feat/x`.
    pub upstream: Option<String>,
    /// The remote of the upstream, as git has it (its short name can be `remotes/…`).
    pub upstream_remote: Option<String>,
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
    /// git's own name of that worktree, unique in the repository; none for the main one.
    pub linked: Option<String>,
    /// The main worktree. For a bare repository, and where git doesn't record which directory it
    /// is (`--separate-git-dir`, seen from a linked worktree), the git directory.
    pub main_root: PathBuf,
    /// The git directory all worktrees share: the same from each of them.
    pub common_dir: PathBuf,
    /// Identity of the common Git directory, shared by linked worktrees.
    pub identity: Option<String>,
    /// Display name: the main worktree's directory name.
    pub name: String,
    /// HEAD of `root`: during a rebase the branch it is of, as that of the other worktrees.
    pub head: Head,
    /// `root` is in the middle of a rebase: its branch is still where it was before, HEAD isn't.
    pub rebasing: bool,
    /// Sorted by name.
    pub remotes: Vec<String>,
    /// The URL each remote is fetched from, as git uses it (`insteadOf` applied).
    pub fetch_urls: Vec<(String, String)>,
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
    %00%(committerdate:unix)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(refname:short)";

impl RepoInfo {
    /// Reads the repository containing `path` (any directory inside a main or linked
    /// worktree). Runs five git processes in parallel, then, when there is a base
    /// branch, one more for the branches' ahead/behind counts against it.
    ///
    /// Worktrees are in git's order: the main one first, then linked ones by path.
    pub fn load(path: &Path) -> Result<RepoInfo, GitError> {
        let repo = Repo::new(path).offline();
        let candidates: Vec<String> = BASE_CANDIDATES.iter().map(|c| format!("refs/remotes/*/{c}")).collect();
        let mut refs_args = vec!["for-each-ref", REFS_FORMAT, "refs/heads/", "refs/remotes/*/HEAD"];
        refs_args.extend(candidates.iter().map(String::as_str));
        let (root, git_dirs, worktrees, remotes, refs) = std::thread::scope(|s| {
            let root = s.spawn(|| repo.toplevel());
            let git_dirs = s.spawn(|| {
                let common = repo.git_path(&["--git-common-dir"])?;
                Ok::<_, GitError>((repo.git_path(&["--git-dir"])?, common))
            });
            let worktrees = s.spawn(|| repo.run(&["worktree", "list", "--porcelain", "-z"]));
            let remotes = s.spawn(|| repo.run(&["remote", "-v"]));
            let refs = repo.run(&refs_args);
            let join = "git thread panicked";
            (root.join().expect(join), git_dirs.join().expect(join), worktrees.join().expect(join), remotes.join().expect(join), refs)
        });
        let (root, (git_dir, common_dir)) = (root?, git_dirs?);
        let linked = (git_dir != common_dir).then(|| file_name(&git_dir));
        let mut listed = parse_worktrees(&worktrees?);
        let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
        let root_canonical = canonical(&root);
        let mut current = listed.iter().position(|w| w.path == root || canonical(&w.path) == root_canonical);
        // git lists the main worktree as the git directory's parent, which is wrong for
        // submodules and `--separate-git-dir` checkouts.
        let mut nowhere = None;
        if current.is_none() && linked.is_none() && listed.first().is_some_and(|w| !w.bare) {
            listed[0].path = root.clone();
            current = Some(0);
        } else if linked.is_some() && listed.first().is_some_and(|w| !w.bare && !w.path.join(".git").exists()) {
            match recorded_worktree(&repo, &common_dir)? {
                Some(path) => listed[0].path = path,
                None => {
                    nowhere = Some(listed.remove(0).path);
                    current = current.and_then(|i| i.checked_sub(1));
                }
            }
        }
        let mut rebasing = false;
        for (i, w) in listed.iter_mut().enumerate().filter(|(_, w)| matches!(w.head, Some(Head::Detached(_)))) {
            if let Some(r) = git_dir_of(&w.path).as_deref().and_then(rebased) {
                w.head = Some(Head::Branch(short_ref(&r)));
                rebasing |= current == Some(i);
            }
        }
        let (remotes, fetch_urls) = parse_remotes(&remotes?);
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
        drop(local);

        // `)` would end the atom: such a branch goes by its commit.
        let counted = match base_ref(base.as_deref(), remote.as_deref(), &branches) {
            Some(b) if b.contains(')') => resolve(&repo, &b)?,
            b => b,
        };
        if let Some(counted) = counted {
            let counts = ahead_behind(&repo, &counted)?;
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
        let no_main = nowhere.is_some();
        let bare = no_main || listed.first().is_some_and(|w| w.bare);
        let main_root = nowhere.or_else(|| listed.first().map(|w| w.path.clone())).unwrap_or_else(|| root.clone());
        let name = repo_name(&main_root, bare);
        let common_dir = canonical(&common_dir);
        let worktrees = listed
            .into_iter()
            .enumerate()
            .filter_map(|(i, w)| {
                Some(Worktree { path: w.path, head: w.head?, is_main: i == 0 && !no_main, locked: w.locked, prunable: w.prunable })
            })
            .collect();
        let identity = directory_identity(&common_dir);
        Ok(RepoInfo { root, linked, main_root, common_dir, identity, name, head, rebasing, remotes, fetch_urls, remote, base, branches, worktrees })
    }

    pub fn id(&self) -> RepositoryId {
        RepositoryId::new(self.identity.clone(), &self.common_dir)
    }

    /// The ref to compare branches with, in full: the local base branch if it exists, else
    /// the remote's.
    pub fn base_ref(&self) -> Option<String> {
        base_ref(self.base.as_deref(), self.remote.as_deref(), &self.branches)
    }
}

/// The main worktree as the repository's own settings have it (a submodule's do).
fn recorded_worktree(repo: &Repo, common_dir: &Path) -> Result<Option<PathBuf>, GitError> {
    let config = common_dir.join("config");
    let Some(config) = config.to_str() else { return Ok(None) };
    let found = repo.run_allowing(&["config", "-z", "--file", config, "--get", "core.worktree"], 1)?;
    let path = found.and_then(|v| common_dir.join(path_from(v.strip_suffix(b"\0")?)).canonicalize().ok());
    Ok(path.filter(|p| p.join(".git").exists()))
}

fn base_ref(base: Option<&str>, remote: Option<&str>, branches: &[Branch]) -> Option<String> {
    let base = base?;
    Some(match remote {
        Some(r) if !branches.iter().any(|b| b.name == base) => format!("refs/remotes/{r}/{base}"),
        _ => format!("refs/heads/{base}"),
    })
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
            let [refname, symref, head, upstream_remote, sha, time, upstream, track, rev] = &f[..] else { continue };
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
                    rev: rev.clone(),
                    sha: sha.clone(),
                    time: time.parse().unwrap_or(0),
                    upstream: (!upstream.is_empty()).then(|| upstream.clone()),
                    upstream_remote: (!upstream_remote.is_empty()).then(|| upstream_remote.clone()),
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
    let symref = head_ref(repo)?;
    let sha = repo.run_allowing(&["rev-parse", "-q", "--verify", "HEAD"], 1)?;
    Ok(head_from(symref, sha.map(|b| lossy(trim_newline(&b)))))
}

/// The ref HEAD is on (`refs/heads/x`), if it is on one.
pub fn head_ref(repo: &Repo) -> Result<Option<String>, GitError> {
    Ok(repo.run_allowing(&["symbolic-ref", "-q", "HEAD"], 1)?.map(|b| lossy(trim_newline(&b))))
}

/// [`head_ref`], or the one that HEAD is on again once a rebase ends: what [`RepoInfo::head`] is of.
pub fn worked_on(repo: &Repo) -> Result<Option<String>, GitError> {
    Ok(match head_ref(repo)? {
        None => rebased(&repo.git_path(&["--git-dir"])?),
        on => on,
    })
}

/// The git directory of the worktree at `path`.
fn git_dir_of(path: &Path) -> Option<PathBuf> {
    let git = path.join(".git");
    if git.is_dir() {
        return Some(git);
    }
    Some(path.join(std::fs::read_to_string(git).ok()?.strip_prefix("gitdir: ")?.trim_end_matches(['\r', '\n'])))
}

/// The git directory shared by the worktrees of the one at `root` (its top level), and git's name of
/// that one, as [`RepoInfo`] has them: without asking git, for before that is read.
pub fn shared_git_dir(root: &Path) -> Option<(PathBuf, Option<String>)> {
    let own = git_dir_of(root)?;
    let (common, linked) = match std::fs::read_to_string(own.join("commondir")) {
        Ok(to) => (own.join(to.trim_end_matches(['\r', '\n'])), Some(file_name(&own))),
        Err(_) => (own, None),
    };
    Some((common.canonicalize().ok()?, linked))
}

/// The branch being rebased in the worktree with the git directory `git_dir`.
fn rebased(git_dir: &Path) -> Option<String> {
    let read = |dir: &str| std::fs::read_to_string(git_dir.join(dir).join("head-name")).ok();
    let name = read("rebase-merge").or_else(|| read("rebase-apply"))?;
    // One begun with no branch says so.
    Some(name.trim_end().to_owned()).filter(|n| n.starts_with("refs/heads/"))
}

/// HEAD, by the ref it is on (if any) and the commit it is at (none: no commits yet).
pub fn head_from(symref: Option<String>, sha: Option<String>) -> Head {
    match (symref, sha) {
        (Some(r), Some(_)) => Head::Branch(short_ref(&r)),
        (Some(r), None) => Head::Unborn(short_ref(&r)),
        (None, sha) => Head::Detached(sha.unwrap_or_default()),
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The main worktree's directory name; for a bare repository without its `.git` suffix
/// (or the parent's name for a hidden one such as `.bare`).
fn repo_name(main_root: &Path, bare: bool) -> String {
    let name = file_name(main_root);
    if !bare {
        return name;
    }
    match name.strip_suffix(".git").unwrap_or(&name) {
        n if n.is_empty() || n.starts_with('.') => main_root.parent().map(file_name).unwrap_or(name),
        n => n.to_owned(),
    }
}

/// `refs/heads/x` → `x`, `refs/remotes/origin/x` → `origin/x`.
fn short_ref(r: &str) -> String {
    r.strip_prefix("refs/heads/").or_else(|| r.strip_prefix("refs/remotes/")).unwrap_or(r).to_owned()
}

/// What tells a directory from any other there was on its disk: its number, and when it was made, as
/// some systems give a number again.
pub(crate) fn directory_identity(dir: &Path) -> Option<String> {
    let number = dv_platform::files().id(dir)?.number;
    let born = std::fs::metadata(dir).ok()?.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{number}-{}.{:09}", born.as_secs(), born.subsec_nanos()))
}

/// Which repository it is, whatever path it has on its disk: another one in the same place isn't it. The
/// same from all of its worktrees.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct RepositoryId(String);

impl RepositoryId {
    /// Of the one with common git directory `common_dir`.
    pub fn of(common_dir: &Path) -> RepositoryId {
        RepositoryId::new(directory_identity(common_dir), common_dir)
    }

    /// By its path where its file system can't tell.
    fn new(identity: Option<String>, common_dir: &Path) -> RepositoryId {
        RepositoryId(identity.unwrap_or_else(|| common_dir.display().to_string()))
    }
}

/// Check again before starting a server: the worktree may have been replaced.
pub fn identity(repo: &Repo) -> Option<String> {
    directory_identity(&repo.git_path(&["--git-common-dir"]).ok()?)
}

/// Entries of `git status --porcelain=v1 -z --untracked-files=all` for the worktree
/// containing `worktree`, in git's order (by path). Paths are relative to its root. Where
/// telling a renamed file takes one that a partial clone doesn't have, it is two entries.
pub fn status(worktree: &Path) -> Result<Vec<StatusEntry>, GitError> {
    read_status(worktree, "--ignored=no")
}

/// How many files are uncommitted in each of `worktrees`, by its path.
pub fn dirty_counts(worktrees: &[Worktree]) -> HashMap<PathBuf, usize> {
    let there = worktrees.par_iter().filter(|w| !w.prunable);
    there.map(|w| (w.path.clone(), status(&w.path).map_or(0, |s| s.len()))).collect()
}

/// [`status`], and what is left out of it: the ignored files, or directories where all is, and
/// other repositories in the worktree.
pub fn status_and_left_out(worktree: &Path) -> Result<(Vec<StatusEntry>, HashSet<PathBuf>), GitError> {
    let (ignored, entries): (Vec<_>, Vec<_>) = read_status(worktree, "--ignored=matching")?.into_iter().partition(|e| e.index == b'!');
    let others = entries.iter().filter(|e| e.index == b'?' && e.path.ends_with('/'));
    let left_out = ignored.iter().chain(others).map(|e| worktree.join(&e.path)).collect();
    Ok((entries, left_out))
}

/// What a comparison is read from, short of reading it: while this is the same, so is the diff, and
/// what git says of its commits. Only of one taken before the diff was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    spec: DiffSpec,
    /// The commits its ends are.
    ends: [Option<String>; 2],
    info: RepoInfo,
    /// Every ref with the object it is at.
    refs: Vec<u8>,
    /// The files that aren't as in the last commit, and git's settings, with what tells one version
    /// of each from another.
    files: Vec<(StatusEntry, Option<String>)>,
    settings: Vec<Option<String>>,
}

impl State {
    /// As `spec` is in the repository of `info` now; none where that can't be told. `status`: that of
    /// the worktree, read just now.
    pub fn read(info: &RepoInfo, status: &[StatusEntry], spec: &DiffSpec) -> Option<State> {
        let repo = Repo::new(&info.root).offline();
        let target = if let Target::Rev(t) = &spec.target { t } else { "HEAD" };
        let (base, target, refs) = std::thread::scope(|s| {
            let base = s.spawn(|| resolve(&repo, &spec.base));
            let target = s.spawn(|| resolve(&repo, target));
            let refs = repo.run(&["for-each-ref", "--format=%(objectname) %(refname) %(symref)"]);
            let join = "git thread panicked";
            (base.join().expect(join), target.join().expect(join), refs)
        });
        let mut files = Vec::new();
        for e in status {
            let path = info.root.join(&e.path);
            // Another repository, in the diff as a submodule: it can change without its folder.
            if path.symlink_metadata().is_ok_and(|m| m.is_dir()) && !e.path.ends_with('/') {
                return None;
            }
            files.push((e.clone(), crate::snapshot::link_stamp(&path)));
        }
        let settings = ["config", "config.worktree", "info/attributes", "info/exclude"].map(|f| crate::snapshot::stamp(&info.common_dir.join(f)));
        Some(State { spec: spec.clone(), ends: [base.ok()?, target.ok()?], info: info.clone(), refs: refs.ok()?, files, settings: settings.to_vec() })
    }

    /// Whether it is still like this: then what was read meanwhile is of this.
    pub fn holds(&self) -> bool {
        let now = status(&self.info.root).ok().and_then(|s| State::read(&self.info, &s, &self.spec));
        now.as_ref() == Some(self)
    }
}

/// Which of `paths` git ignores: files and folders of the worktree `worktree`, not of another repository
/// in it, there or not.
pub fn ignored(worktree: &Path, paths: &[PathBuf]) -> Result<HashSet<PathBuf>, GitError> {
    let mut asked = Vec::new();
    for path in paths {
        asked.extend_from_slice(path.as_os_str().as_encoded_bytes());
        asked.push(0);
    }
    let answer = Repo::new(worktree).offline().run_with_allowing(&["check-ignore", "-z", "--stdin"], &asked, 1)?.unwrap_or_default();
    let ignored: HashSet<&[u8]> = answer.split(|&b| b == 0).collect();
    Ok(paths.iter().filter(|p| ignored.contains(p.as_os_str().as_encoded_bytes())).cloned().collect())
}

fn read_status(worktree: &Path, ignored: &str) -> Result<Vec<StatusEntry>, GitError> {
    let repo = Repo::new(worktree).offline();
    let read = |renames: &str| repo.run(&["status", "--porcelain=v1", "-z", "--untracked-files=all", ignored, renames]);
    let out = read("--renames").or_else(|_| read("--no-renames"))?;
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

/// The short names of `refs` (in full), as far as they exist, each meaning that ref to git:
/// `remotes/origin/x` when there is a local branch `origin/x` too.
pub(crate) fn unambiguous(repo: &Repo, refs: &[&str]) -> Result<HashMap<String, String>, GitError> {
    let mut args = vec!["for-each-ref", "--format=%(refname)%00%(refname:short)"];
    args.extend(refs);
    let out = repo.run(&args)?;
    let names = lossy(&out).lines().filter_map(|l| l.split_once('\0')).map(|(f, s)| (f.to_owned(), s.to_owned())).collect();
    Ok(names)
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
    /// Short name: `main`, `origin/main`, `v1.0.0` (`heads/x` and `tags/x` when both exist).
    pub name: String,
    pub kind: RefKind,
    /// Commit (or annotated tag) time, Unix seconds.
    pub time: i64,
    /// The commit it is at.
    pub commit: String,
}

/// Local and remote branches and tags, newest first (remotes' `HEAD` left out).
pub fn list_refs(repo: &Repo) -> Result<Vec<RefEntry>, GitError> {
    let format = "--format=%(refname)%00%(refname:short)%00%(creatordate:unix)%00%(objectname)%00%(*objectname)";
    let out = repo.run(&["for-each-ref", format, "refs/heads", "refs/remotes", "refs/tags"])?;
    let mut refs: Vec<RefEntry> = lossy(&out)
        .lines()
        .filter_map(|l| {
            let fields: Vec<&str> = l.split('\0').collect();
            // An annotated tag is an object of its own, of a commit.
            let &[full, short, time, object, tagged] = &fields[..] else { return None };
            let commit = if tagged.is_empty() { object } else { tagged };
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
            Some(RefEntry { name: short.to_owned(), kind, time: time.trim().parse().unwrap_or(0), commit: commit.to_owned() })
        })
        .collect();
    refs.sort_by(|a, b| b.time.cmp(&a.time).then(a.kind.cmp(&b.kind)).then_with(|| a.name.cmp(&b.name)));
    Ok(refs)
}

/// `git remote -v`: the remotes, sorted by name as git lists them, and the URL each is fetched
/// from (a remote without one has none).
fn parse_remotes(out: &[u8]) -> (Vec<String>, Vec<(String, String)>) {
    let (mut names, mut urls) = (Vec::<String>::new(), Vec::new());
    for line in out.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let line = lossy(line);
        // A remote's name has no tab; what follows is `URL (fetch)` (a partial clone's filter
        // after it), `URL (push)`, or nothing.
        let (name, about) = line.split_once('\t').unwrap_or((&line, ""));
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
        if let Some(end) = about.rfind(" (fetch)") {
            urls.push((name.to_owned(), about[..end].to_owned()));
        }
    }
    (names, urls)
}

/// What a fetch changed in the remote's branches, and the tags it brought.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fetched {
    pub new: usize,
    pub updated: usize,
    pub pruned: usize,
    pub tags: usize,
}

/// `git fetch --prune <remote>`: the only operation here that writes to the repository.
/// It updates `remote`'s remote-tracking refs (removing those deleted on the remote) and,
/// as git does by default, adds tags that point into the fetched history and writes
/// `FETCH_HEAD` (see [`fetch_times`]). It leaves the index, working tree, local branches and
/// tags alone (even with `fetch.pruneTags`, or a remote set up to fetch into them) and skips
/// automatic maintenance and submodules. Never prompts for credentials (fails instead).
pub fn fetch(repo: &Repo, remote: &str) -> Result<Fetched, GitError> {
    let key = format!("remote.{remote}.fetch");
    let configured = repo.run_allowing(&["config", "-z", "--get-all", &key], 1)?.unwrap_or_default();
    let refspecs: Vec<String> = configured.split(|&b| b == 0).filter(|r| !r.is_empty()).map(lossy).collect();
    let tracking: Vec<&str> = refspecs.iter().map(String::as_str).filter(|r| keeps_to_remotes(r)).collect();
    let mut args = vec!["fetch", "--prune", "--no-prune-tags", "--no-auto-maintenance", "--no-recurse-submodules"];
    if tracking.len() == refspecs.len() {
        args.extend(["--end-of-options", remote]);
    } else if tracking.iter().all(|r| r.starts_with('^')) {
        return Err(GitError::NoTracking(remote.to_owned()));
    } else {
        // The rest would overwrite local branches and tags, and prune the remote's missing ones.
        args.extend(["--refmap=", "--end-of-options", remote]);
        args.extend(tracking.iter().copied());
    }
    // The branches it writes: not those of another remote, fetched meanwhile from a terminal.
    let written: Vec<String> = tracking.iter().filter_map(|r| written_by(r)).collect();
    let (before, tags) = (remote_tracking(repo, &written)?, tag_names(repo)?);
    repo.run(&args)?;
    let after = remote_tracking(repo, &written)?;
    let new_tags = tag_names(repo)?.difference(&tags).count();
    let pruned = before.keys().filter(|r| !after.contains_key(*r)).count();
    let mut fetched = Fetched { pruned, tags: new_tags, ..Fetched::default() };
    for (r, id) in &after {
        match before.get(r) {
            None => fetched.new += 1,
            Some(was) if was != id => fetched.updated += 1,
            Some(_) => {}
        }
    }
    Ok(fetched)
}

/// Where `refspec` writes what it fetches, as `for-each-ref` matches it: `refs/remotes/origin`
/// for `+refs/heads/*:refs/remotes/origin/*`.
fn written_by(refspec: &str) -> Option<String> {
    let (_, to) = refspec.split_once(':').filter(|_| !refspec.starts_with('^'))?;
    let to = if to.starts_with("remotes/") { format!("refs/{to}") } else { to.to_owned() };
    let to = to.strip_suffix("/*").map(str::to_owned).unwrap_or(to);
    (!to.is_empty()).then_some(to)
}

/// The tags there are.
fn tag_names(repo: &Repo) -> Result<HashSet<Vec<u8>>, GitError> {
    let out = repo.run(&["for-each-ref", "--format=%(refname)", "refs/tags/"])?;
    Ok(out.split(|&b| b == b'\n').filter(|l| !l.is_empty()).map(<[u8]>::to_vec).collect())
}

/// The remote-tracking branches under `refs` and their commits (a remote's `HEAD` left out).
fn remote_tracking(repo: &Repo, refs: &[String]) -> Result<HashMap<Vec<u8>, Vec<u8>>, GitError> {
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    let mut args = vec!["for-each-ref", "--format=%(refname)%00%(objectname)%00%(symref)", "--"];
    args.extend(refs.iter().map(String::as_str));
    let out = repo.run(&args)?;
    Ok(out
        .split(|&b| b == b'\n')
        .filter_map(|l| {
            let mut f = l.split(|&b| b == 0);
            let (name, id, symref) = (f.next()?, f.next()?, f.next()?);
            symref.is_empty().then(|| (name.to_vec(), id.to_vec()))
        })
        .collect())
}

/// Whether what `refspec` fetches is written to `refs/remotes/`, or to no ref at all.
fn keeps_to_remotes(refspec: &str) -> bool {
    match refspec.split_once(':') {
        Some((_, to)) if !refspec.starts_with('^') => {
            to.is_empty() || to.starts_with("refs/remotes/") || to.starts_with("remotes/")
        }
        _ => true,
    }
}

/// When each of `info`'s remotes was last fetched, as far as git keeps it. A `FETCH_HEAD` (the
/// main worktree's, and this one's) is of the last fetch made there, and names the remotes it
/// was of by URL. One neither names was fetched when one of its remote-tracking branches last
/// changed, by a fetch or the clone (their reflogs), if that is known.
pub fn fetch_times(repo: &Repo, info: &RepoInfo) -> HashMap<String, std::time::SystemTime> {
    let mut times: HashMap<String, std::time::SystemTime> = HashMap::new();
    let own = repo.git_path(&["--git-path", "FETCH_HEAD"]).ok();
    for path in [Some(info.common_dir.join("FETCH_HEAD")), own].into_iter().flatten() {
        let Ok(t) = std::fs::metadata(&path).and_then(|m| m.modified()) else { continue };
        let of = std::fs::read(&path).map(|b| fetch_head_urls(&b)).unwrap_or_default();
        for (name, url) in &info.fetch_urls {
            if of.contains(&as_in_fetch_head(url)) {
                let known = times.entry(name.clone()).or_insert(t);
                *known = (*known).max(t);
            }
        }
    }
    let logs = info.common_dir.join("logs/refs/remotes");
    for name in &info.remotes {
        if times.contains_key(name) {
            continue;
        }
        // Not those of a remote whose name goes on from this one's (`fork` and `fork/b`).
        let others: Vec<PathBuf> = info.remotes.iter().filter(|r| r.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with('/'))).map(|r| logs.join(r)).collect();
        if let Some(t) = last_logged(&logs.join(name), &others) {
            times.insert(name.clone(), t);
        }
    }
    times
}

/// The URLs a `FETCH_HEAD` says its refs were fetched from.
fn fetch_head_urls(fetch_head: &[u8]) -> HashSet<String> {
    fetch_head
        .split(|&b| b == b'\n')
        .filter_map(|l| {
            // `<id>\t<not-for-merge or nothing>\t<branch 'x' of >URL`, just the URL for a HEAD.
            let what = lossy(l.splitn(3, |&b| b == b'\t').nth(2)?);
            Some(what.split_once("' of ").map_or(what.clone(), |(_, url)| url.to_owned()))
        })
        .collect()
}

/// `url` as git writes it in `FETCH_HEAD`: without a user and password, a `.git` at its end or
/// slashes after that.
pub(crate) fn as_in_fetch_head(url: &str) -> String {
    let anonymous = anonymized(url);
    let mut u = anonymous.trim_end_matches('/');
    if u.len() > 5 && u.ends_with(".git") {
        u = &u[..u.len() - 4];
    }
    u.to_owned()
}

/// git's `transport_anonymize_url`.
fn anonymized(url: &str) -> String {
    let local = match (url.find(':'), url.find('/')) {
        (None, _) => true,
        (Some(colon), Some(slash)) => slash < colon,
        (Some(_), None) => false,
    };
    let Some(at) = url.find('@').filter(|_| !local) else { return url.to_owned() };
    let after = &url[at + 1..];
    match url.find("://") {
        None if !after.contains(':') => url.to_owned(),
        None => after.to_owned(),
        Some(scheme) => {
            let reasonable = url[..scheme].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
            // An @ after the first slash is the path's.
            let in_path = url[scheme + 3..].find('/').is_some_and(|s| scheme + 3 + s < at);
            if !reasonable || in_path { url.to_owned() } else { format!("{}{after}", &url[..scheme + 3]) }
        }
    }
}

/// When the reflogs under `dir` (not under `skip`) were last added to: the time of their last
/// entries, the latest of them.
fn last_logged(dir: &Path, skip: &[PathBuf]) -> Option<std::time::SystemTime> {
    let mut latest = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if skip.contains(&path) {
            continue;
        }
        let t = match entry.file_type() {
            Ok(t) if t.is_dir() => last_logged(&path, skip),
            Ok(t) if t.is_file() => last_fetch_time(&path),
            _ => None,
        };
        latest = latest.max(t);
    }
    latest
}

/// The time of a reflog's last entry (`<old> <new> <who> <time> <zone>\t<message>`) made by a
/// fetch, a pull or the clone (not a push), read from its end.
fn last_fetch_time(path: &Path) -> Option<std::time::SystemTime> {
    use std::io::{Read, Seek, SeekFrom};
    let fetched = |line: &&[u8]| {
        let message = line.splitn(2, |&b| b == b'\t').nth(1).unwrap_or_default();
        [&b"fetch"[..], b"pull", b"clone"].iter().any(|m| message.starts_with(m))
    };
    let time = |bytes: &[u8]| -> Option<std::time::SystemTime> {
        let line = bytes.split(|&b| b == b'\n').rev().find(fetched)?;
        let mut fields = line.split(|&b| b == b'\t').next()?.rsplit(|&b| b == b' ');
        let secs: u64 = std::str::from_utf8(fields.nth(1)?).ok()?.parse().ok()?;
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
    };
    let mut file = std::fs::File::open(path).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(4096);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    // Its first line is cut short, unless it is the file's; one not in its end is looked for in
    // all of it.
    let whole = if from > 0 { tail.splitn(2, |&b| b == b'\n').nth(1).unwrap_or_default() } else { &tail };
    time(whole).or_else(|| (from > 0).then(|| std::fs::read(path).ok().and_then(|b| time(&b))).flatten())
}

fn trim_newline(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\n").unwrap_or(b)
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn path_from(b: &[u8]) -> PathBuf {
    PathBuf::from(dv_platform::files().os_string(b))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_url_as_git_writes_it_in_fetch_head() {
        for (url, written) in [
            ("git@github.com:a/b.git", "github.com:a/b"),
            ("https://user:secret@github.com/a/b.git/", "https://github.com/a/b"),
            ("ssh://git@host:22/a/b", "ssh://host:22/a/b"),
            ("https://host/a@b/c.git", "https://host/a@b/c"),
            ("../fork.git/", "../fork"),
            ("/srv/repo", "/srv/repo"),
            ("file:///srv/x.git", "file:///srv/x"),
            ("host:a/b", "host:a/b"),
            ("a.git", "a.git"),
            ("ab.git", "ab"),
        ] {
            assert_eq!(super::as_in_fetch_head(url), written, "{url}");
        }
    }

    #[test]
    fn remotes_with_their_fetch_urls() {
        let out = b"fork\t../fork.git/ (fetch)\nfork\t../fork.git/ (push)\nnone\t\norigin\thttps://h/x (fetch) [blob:none]\norigin\thttps://h/x (push)\n";
        let (names, urls) = super::parse_remotes(out);
        assert_eq!(names, ["fork", "none", "origin"]);
        assert_eq!(urls, [("fork".to_owned(), "../fork.git/".to_owned()), ("origin".to_owned(), "https://h/x".to_owned())]);
    }
}

//! Following a comment to where its lines are now: from the file's saved copy to the version
//! shown, whatever happened to the branch in between.

use crate::comments::{CommentError, Side, Store, Thread};
use crate::git::{DiffSpec, GitError, Repo, Target};
use std::sync::Arc;
use rayon::prelude::*;
use similar::{Algorithm, DiffOp};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Where a comment's lines went in another version of its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// They are these lines now (1-based, inclusive); `changed`: not word for word.
    Lines { start: u32, end: u32, changed: bool },
    /// They are gone; they were after line `after` (0: at the top).
    Removed { after: u32 },
}

/// A line of a version of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLine {
    pub no: u32,
    pub text: String,
    /// One of the comment's lines, not one around them.
    pub commented: bool,
}

/// What a comment is on: lines of a file as it was then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    /// The commit reviewed.
    pub commit: String,
    pub path: String,
    pub side: Side,
    pub start: u32,
    pub end: u32,
    /// The whole file.
    pub text: Arc<str>,
}

impl Code {
    pub fn of(store: &Store, t: &Thread) -> Result<Code, CommentError> {
        // Without its copy (removed by hand), what was said is still there.
        let text = match store.saved_text(t) {
            Err(CommentError::File(e)) if e.source.kind() == std::io::ErrorKind::NotFound => Arc::from(""),
            r => r?,
        };
        Ok(Code { commit: t.commit.clone(), path: t.path.clone(), side: t.side, start: t.start, end: t.end, text })
    }
}

/// A comment in the version shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// The file's path there (a renamed file's new one).
    pub path: String,
    /// None: the file is gone.
    pub place: Option<Place>,
    /// The comment's lines as they were when it was written, with one around them.
    pub written: Vec<CodeLine>,
    /// The same lines as they are there; empty when they are gone.
    pub now: Vec<CodeLine>,
}

impl Located {
    /// Whether the code is still as it was when commented on.
    pub fn unchanged(&self) -> bool {
        matches!(self.place, Some(Place::Lines { changed: false, .. }))
    }
}

/// Lines of a long comment that [`excerpt`] gives.
const MAX_LINES: u32 = 12;
/// How alike a rewritten line must be to count as the same line, edited (0 to 1).
const SIMILAR: f32 = 0.45;
/// How far from where a rewritten line should be it is looked for.
const NEAR: usize = 300;
/// Letters and digits that lines moved elsewhere must have to be recognised.
const MOVED_CHARS: usize = 8;
/// Time a diff may take before it settles for a rough one, and the search for rewritten lines
/// before the rest are taken to be where they should be.
const DIFF_TIME: Duration = Duration::from_millis(500);
const MATCH_TIME: Duration = Duration::from_millis(500);

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

/// Lines `start..=end` of `saved` in `now`, another version of the file.
pub fn follow(saved: &str, now: &str, start: u32, end: u32) -> Place {
    let (old, new) = (lines(saved), lines(now));
    let same = Place::Lines { start, end, changed: false };
    if old == new {
        return same;
    }
    let ops = similar::capture_diff_slices_deadline(Algorithm::Patience, &old, &new, Some(Instant::now() + DIFF_TIME));
    let last = old.len().max(1);
    let range = (start.max(1) as usize).min(last) - 1..(end.max(start).max(1) as usize).min(last);
    let kept = |op: &DiffOp| matches!(op, DiffOp::Equal { .. }) && op.old_range().start < range.end && range.start < op.old_range().end;
    if !ops.iter().any(kept)
        && let Some(at) = moved(&old, &new, range.clone())
    {
        return Place::Lines { start: at as u32 + 1, end: (at + range.len()) as u32, changed: false };
    }
    // Where each line is, or how many lines are before where it was.
    let mut rewritten = Rewritten { new: &new, words: HashMap::new(), until: Instant::now() + MATCH_TIME };
    let hits: Vec<Result<usize, usize>> = range.clone().map(|l| follow_line(&ops, &old, &mut rewritten, l)).collect();
    let found = || hits.iter().filter_map(|h| h.ok());
    let (Some(first), Some(end)) = (found().min(), found().max()) else {
        let after = hits.last().map_or(0, |h| h.unwrap_or_else(|at| at));
        return Place::Removed { after: after as u32 };
    };
    // Indented differently is still the same code.
    let trimmed = |lines: &[&str]| lines.iter().map(|l| l.trim().to_owned()).collect::<Vec<_>>();
    let changed = old.get(range).map(trimmed) != new.get(first..end + 1).map(trimmed);
    Place::Lines { start: first as u32 + 1, end: end as u32 + 1, changed }
}

/// Where the lines `range` of `old` went as they were (but for their indentation): the one
/// place in `new` that has them, if they say enough to tell.
fn moved(old: &[&str], new: &[&str], range: Range<usize>) -> Option<usize> {
    let lines: Vec<&str> = old.get(range)?.iter().map(|l| l.trim()).collect();
    if lines.iter().flat_map(|l| l.chars()).filter(|c| c.is_alphanumeric()).count() < MOVED_CHARS {
        return None;
    }
    let only = |text: &[&str]| {
        let mut at = text.windows(lines.len()).enumerate().filter(|(_, w)| w.iter().zip(&lines).all(|(a, b)| a.trim() == *b));
        let first = at.next()?.0;
        at.next().is_none().then_some(first)
    };
    only(old)?;
    only(new)
}

/// Finds the rewritten form of a line among a file's lines.
struct Rewritten<'a> {
    new: &'a [&'a str],
    /// The words of the lines of `new` looked at so far.
    words: HashMap<usize, Vec<&'a str>>,
    /// When to stop looking.
    until: Instant,
}

impl Rewritten<'_> {
    /// The line of `among` most like `line`, nearest `guess` of those as good; `None`: none is
    /// like it.
    fn find(&mut self, line: &str, among: Range<usize>, guess: usize) -> Option<usize> {
        if Instant::now() > self.until {
            return None;
        }
        let line = tokens(line);
        let near = among.start.max(guess.saturating_sub(NEAR))..among.end.min(guess + NEAR);
        let mut best: Option<(usize, f32)> = None;
        for n in near {
            let s = likeness(&line, self.words.entry(n).or_insert_with(|| tokens(self.new[n])));
            let better = |&(b, t): &(usize, f32)| s > t || (s == t && n.abs_diff(guess) < b.abs_diff(guess));
            if s >= SIMILAR && best.as_ref().is_none_or(better) {
                best = Some((n, s));
            }
        }
        best.map(|(n, _)| n)
    }
}

/// Where old line `l` (0-based) is in the new lines; `Err`: gone, and the lines before where
/// it was.
fn follow_line(ops: &[DiffOp], old: &[&str], rewritten: &mut Rewritten<'_>, l: usize) -> Result<usize, usize> {
    let op = ops.iter().find(|op| op.old_range().contains(&l));
    match op {
        None => Err(rewritten.new.len()),
        Some(DiffOp::Equal { old_index, new_index, .. }) => Ok(new_index + l - old_index),
        Some(&DiffOp::Replace { old_index, old_len, new_index, new_len }) => {
            // Its counterpart if the lines were rewritten one for one.
            let guess = new_index + (l - old_index) * new_len / old_len;
            match rewritten.find(old[l], new_index..new_index + new_len, guess) {
                Some(n) => Ok(n),
                None if new_len >= old_len => Ok(guess),
                None => Err(guess),
            }
        }
        Some(op) => Err(op.new_range().start),
    }
}

/// Share of the words (and other characters) two lines have in common, 0 to 1.
fn likeness(a: &[&str], b: &[&str]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() && b.is_empty() { 1. } else { 0. };
    }
    let mut counts: HashMap<&str, i32> = HashMap::new();
    for t in a {
        *counts.entry(t).or_default() += 1;
    }
    let shared = b.iter().filter(|t| counts.get_mut(*t).is_some_and(|n| { *n -= 1; *n >= 0 })).count();
    2. * shared as f32 / (a.len() + b.len()) as f32
}

fn tokens(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut word = None;
    for (i, ch) in line.char_indices() {
        let in_word = ch.is_alphanumeric() || ch == '_';
        match (in_word, word) {
            (true, None) => word = Some(i),
            (false, Some(s)) => {
                out.push(&line[s..i]);
                word = None;
            }
            _ => {}
        }
        if !in_word && !ch.is_whitespace() {
            out.push(&line[i..i + ch.len_utf8()]);
        }
    }
    out.extend(word.map(|s| &line[s..]));
    out
}

/// Lines `start..=end` of `text` and one around them; the middle of a long range is left out.
pub fn excerpt(text: &str, start: u32, end: u32) -> Vec<CodeLine> {
    let cut = (end.saturating_sub(start) >= MAX_LINES).then(|| start + MAX_LINES - 2..end);
    let from = start.saturating_sub(1).max(1);
    (from..)
        .zip(text.lines().skip(from as usize - 1))
        .take_while(|(no, _)| *no <= end + 1)
        .filter(|(no, _)| cut.as_ref().is_none_or(|c| !c.contains(no)))
        .map(|(no, t)| CodeLine { no, text: t.to_owned(), commented: (start..=end).contains(&no) })
        .collect()
}

/// The versions a diff shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Versions {
    /// The old side's revision; none: comments on it stay as they were written.
    pub old: Option<String>,
    /// The new side's; none: the working tree.
    pub new: Option<String>,
}

/// Where each of `comments` is in `at`.
pub fn locate(repo: &Repo, comments: &[Code], at: &Versions) -> Result<Vec<Located>, GitError> {
    // A file is read once, however many comments it has.
    let distinct = |keys: Vec<String>| keys.into_iter().collect::<HashSet<_>>().into_iter().collect::<Vec<_>>();
    let files = |side: Side, rev: Option<&str>, paths: Vec<String>| -> Result<HashMap<(Side, String), String>, GitError> {
        let read = repo.read_files(rev, &paths)?;
        let mut found: HashMap<(Side, String), String> = read.into_iter().map(|(p, b)| ((side, p), String::from_utf8_lossy(&b).into_owned())).collect();
        let others: HashSet<String> = paths.into_iter().filter(|p| !found.contains_key(&(side, p.clone()))).collect();
        found.extend(submodules(repo, rev, &others)?.into_iter().map(|(path, line)| ((side, path), line)));
        Ok(found)
    };
    let paths = |side: Side| distinct(comments.iter().filter(|t| t.side == side).map(|t| t.path.clone()).collect());
    let old = |paths: Vec<String>| at.old.as_deref().map_or_else(|| Ok(HashMap::new()), |old| files(Side::Old, Some(old), paths));
    // git is slow to start: what doesn't need the other's answer is asked for beside it.
    let (new, before) = rayon::join(|| files(Side::New, at.new.as_deref(), paths(Side::New)), || old(paths(Side::Old)));
    let mut now = new?;
    now.extend(before?);
    // Files that aren't there any more may have been renamed since. On disk, what is there can
    // also be another one that git doesn't have, or the same by a name with other capitals.
    let mut replaced: HashSet<String> = HashSet::new();
    if at.new.is_none() {
        replaced.extend(now.keys().filter(|k| k.0 == Side::New).map(|k| k.1.clone()));
        let index = listed(repo, &["ls-files", "-z", "--full-name", "--"], &replaced)?;
        replaced.retain(|p| !index.contains(p));
        // One that was new when it was commented on wasn't renamed: git doesn't have it yet.
        let commits: HashSet<&str> = comments.iter().filter(|t| t.side == Side::New && replaced.contains(&t.path)).map(|t| t.commit.as_str()).collect();
        let mut committed = HashSet::new();
        for c in commits {
            committed.extend(listed(repo, &["ls-tree", "-z", "--name-only", "--full-tree", "--end-of-options", c, "--"], &replaced).unwrap_or_default());
        }
        replaced.retain(|p| committed.contains(p));
    }
    let lost = |t: &&Code| (t.side == Side::New && replaced.contains(&t.path)) || !now.contains_key(&(t.side, t.path.clone()));
    let mut renames: HashMap<(Side, &str), HashMap<String, String>> = HashMap::new();
    for (side, to) in [(Side::New, Some(at.new.as_deref())), (Side::Old, at.old.as_deref().map(Some))] {
        let Some(to) = to else { continue };
        let commits: HashSet<&str> = comments.iter().filter(|t| t.side == side).filter(lost).map(|t| t.commit.as_str()).collect();
        renames.par_extend(commits.into_par_iter().map(|c| ((side, c), renamed_since(repo, c, to))));
    }
    let renamed = |t: &Code| renames.get(&(t.side, t.commit.as_str()))?.get(&t.path).cloned();
    let moved = |side: Side| distinct(comments.iter().filter(|t| t.side == side).filter(lost).filter_map(renamed).collect());
    let (moved_new, moved_old) = (moved(Side::New), moved(Side::Old));
    let lost: HashSet<(Side, String)> = comments.iter().filter(lost).map(|t| (t.side, t.path.clone())).collect();
    now.extend(files(Side::New, at.new.as_deref(), moved_new)?);
    now.extend(files(Side::Old, at.old.as_deref(), moved_old)?);

    Ok(comments
        .par_iter()
        .map(|t| {
            let written = excerpt(&t.text, t.start, t.end);
            let keep = t.side == Side::Old && at.old.is_none();
            let path = if lost.contains(&(t.side, t.path.clone())) { renamed(t) } else { None }.unwrap_or_else(|| t.path.clone());
            let text = if keep { Some(&*t.text) } else { now.get(&(t.side, path.clone())).map(String::as_str) };
            let place = text.map(|n| follow(&t.text, n, t.start, t.end));
            let lines = match (text, place) {
                (Some(n), Some(Place::Lines { start, end, .. })) => excerpt(n, start, end),
                _ => Vec::new(),
            };
            Located { path, place, written, now: lines }
        })
        .collect())
}

/// Whether the files of `comments` aren't in `rev` any more, nor in the working tree if that is none.
/// `known`: where they are in `rev`, or in the last commit, if that was found already.
pub fn gone(repo: &Repo, comments: &[Code], rev: Option<&str>, known: Option<Vec<Located>>) -> Result<Vec<bool>, GitError> {
    // Renames are looked for between commits: that takes git a while with the files on disk, of all of
    // which it would ask whether they changed.
    let at = match known {
        Some(at) => at,
        None => locate(repo, comments, &Versions { old: None, new: Some(rev.unwrap_or("HEAD").to_owned()) })?,
    };
    if rev.is_some() {
        return Ok(at.iter().map(|l| l.place.is_none()).collect());
    }
    let top = repo.toplevel()?;
    let on_disk = |path: &str| {
        let path = top.join(path);
        path.symlink_metadata().is_ok_and(|m| !m.is_dir()) || path.join(".git").exists()
    };
    let mut gone: Vec<bool> = comments.iter().zip(&at).map(|(c, l)| !on_disk(&l.path) && !on_disk(&c.path)).collect();
    // Of the last commit, but not on disk: deleted since, or renamed.
    let since: Vec<usize> = (0..at.len()).filter(|&i| gone[i] && at[i].place.is_some()).collect();
    if !since.is_empty() {
        let code: Vec<Code> = since.iter().map(|&i| comments[i].clone()).collect();
        for (i, l) in since.into_iter().zip(locate(repo, &code, &Versions { old: None, new: None })?) {
            gone[i] = l.place.is_none();
        }
    }
    Ok(gone)
}

/// Where `comments` are in the diff `spec`, those that it has: their file is one of its files, and
/// still there on their side.
pub fn shown_by(repo: &Repo, comments: &[Code], spec: &DiffSpec) -> Result<Vec<Option<Located>>, GitError> {
    let commit = |rev: &str| Ok::<_, GitError>(crate::repo::resolve(repo, rev)?.unwrap_or_else(|| rev.to_owned()));
    let new = match &spec.target {
        Target::Rev(t) => Some(commit(t)?),
        Target::WorkingTree => None,
    };
    let old = match spec.merge_base {
        true => crate::repo::merge_base(repo, &spec.base, new.as_deref().unwrap_or("HEAD"))?,
        false => Some(commit(&spec.base)?),
    };
    // With no commit in common there is no such diff.
    let Some(old) = old else { return Ok(vec![None; comments.len()]) };
    let at = locate(repo, comments, &Versions { old: Some(old.clone()), new: new.clone() })?;
    let mut changed: HashSet<(Side, String)> = HashSet::new();
    // A renamed file is two here, each of a side; and one side is all that an added or a deleted one has.
    for (side, there) in [(Side::New, "--diff-filter=d"), (Side::Old, "--diff-filter=a")] {
        let paths: HashSet<String> = comments.iter().zip(&at).filter(|(c, l)| c.side == side && l.place.is_some()).map(|(_, l)| l.path.clone()).collect();
        // Files whose times changed are named too, but without anything to count.
        let mut diff = vec!["diff", "--numstat", "-z", "--no-renames", "--no-ext-diff", there, "--end-of-options", &old];
        diff.extend(new.as_deref());
        diff.push("--");
        let counted = listed(repo, &diff, &paths)?;
        changed.extend(counted.iter().filter_map(|l| Some((side, l.splitn(3, '\t').nth(2)?.to_owned()))));
        if new.is_none() && side == Side::New {
            let others = listed(repo, &["ls-files", "--others", "--exclude-standard", "-z", "--full-name", "--"], &paths)?;
            changed.extend(others.into_iter().map(|p| (side, p)));
        }
    }
    Ok(comments.iter().zip(at).map(|(c, l)| (l.place.is_some() && changed.contains(&(c.side, l.path.clone()))).then_some(l)).collect())
}

/// How a comment is known.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    /// It was written over changes that weren't committed: it can be on one of them.
    pub uncommitted: bool,
    /// It belongs to another branch, and is only among the comments of a diff that has its commit.
    pub by_commit: bool,
}

/// Whether `commit` is one of the commits of `spec`.
pub fn has_commit(repo: &Repo, spec: &DiffSpec, commit: &str) -> bool {
    let target = if let Target::Rev(t) = &spec.target { t } else { "HEAD" };
    let is_in = |rev: &str| repo.run(&["merge-base", "--is-ancestor", "--end-of-options", commit, rev]).is_ok();
    is_in(target) && !is_in(&spec.base)
}

/// The diff that has the lines of `comment` as of the commit it was written on: what that had over
/// one of `bases`, else it alone, else the last commit before it that changed the file. None if git
/// has the commit no longer, or none of those has the lines (they were never committed, say).
pub fn written_on(repo: &Repo, comment: &Code, bases: &[&str], known: Known) -> Result<Option<DiffSpec>, GitError> {
    if comment.commit.is_empty() || known.uncommitted && known.by_commit || crate::repo::resolve(repo, &comment.commit)?.is_none() {
        return Ok(None);
    }
    let short = |sha: &str| Ok::<_, GitError>(String::from_utf8_lossy(&repo.run(&["rev-parse", "--short", "--end-of-options", sha])?).trim().to_owned());
    let has = |spec: &DiffSpec| {
        let at = shown_by(repo, std::slice::from_ref(comment), spec).ok().and_then(|mut l| l.remove(0)?.place);
        // Lines that aren't as they were may have become that in a commit, or never have been in one.
        matches!(at, Some(Place::Lines { changed, .. }) if !(changed && known.uncommitted))
    };
    let alone = |sha: &str| DiffSpec::direct(&format!("{sha}^"), sha);
    let commit = short(&comment.commit)?;
    let mut diffs = bases.iter().map(|b| DiffSpec::merge_base(b, &commit)).chain([alone(&commit)]);
    if let Some(spec) = diffs.find(&has) {
        return Ok(Some(spec));
    }
    if known.by_commit {
        return Ok(None);
    }
    let top = Repo::new(&repo.toplevel()?);
    let last = top.run(&["--literal-pathspecs", "log", "-1", "--no-show-signature", "--format=%H", "--end-of-options", &commit, "--", &comment.path])?;
    let last = String::from_utf8_lossy(&last).trim().to_owned();
    if last.is_empty() {
        return Ok(None);
    }
    Ok(Some(alone(&short(&last)?)).filter(has))
}

/// What a diff shows of the submodule at `path` in `rev`, or in the working tree, if there is one.
pub fn submodule(repo: &Repo, rev: Option<&str>, path: &str) -> Option<String> {
    submodules(repo, rev, &HashSet::from([path.to_owned()])).ok()?.remove(path)
}

/// The submodules among `paths` in `rev` (none: the working tree), each with the line that a diff shows
/// of it.
fn submodules(repo: &Repo, rev: Option<&str>, paths: &HashSet<String>) -> Result<HashMap<String, String>, GitError> {
    let found = match rev {
        Some(rev) => listed(repo, &["ls-tree", "-z", "--full-tree", "--end-of-options", rev, "--"], paths)?,
        None => listed(repo, &["ls-files", "-z", "--stage", "--full-name", "--"], paths)?,
    };
    // `160000 commit <sha> TAB <path>`, or `160000 <sha> 0 TAB <path>`.
    let found = found.iter().filter_map(|l| l.strip_prefix("160000 ")?.split_once('\t'));
    let mut lines = HashMap::new();
    for (meta, path) in found {
        let sha = meta.split(' ').max_by_key(|w| w.len()).unwrap_or_default();
        let mut line = format!("Subproject commit {sha}\n");
        if rev.is_none() {
            let top = Repo::new(&repo.toplevel()?);
            if !top.path().join(path).is_dir() {
                continue;
            }
            // What is checked out there, and whether it was changed: as git says it, if that is
            // another commit than the last one had. It can't where the submodule is damaged.
            let diff = top.run(&["--literal-pathspecs", "diff", "--no-ext-diff", "--submodule=short", "--end-of-options", "HEAD", "--", path]).unwrap_or_default();
            if let Some(now) = String::from_utf8_lossy(&diff).lines().find_map(|l| l.strip_prefix("+Subproject commit ")) {
                line = format!("Subproject commit {now}\n");
            }
        }
        lines.insert(path.to_owned(), line);
    }
    Ok(lines)
}

/// What `command` lists of `paths`, by exactly that name.
fn listed(repo: &Repo, command: &[&str], paths: &HashSet<String>) -> Result<HashSet<String>, GitError> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    // From the top level, where the paths start.
    let repo = Repo::new(&repo.toplevel()?);
    let args: Vec<&str> = [&["--literal-pathspecs"], command].concat().into_iter().chain(paths.iter().map(String::as_str)).collect();
    let out = repo.run(&args)?;
    Ok(out.split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
}

/// Files renamed between commit `from` and `to` (none: the working tree): old path to new.
/// Nothing when git no longer has the commit.
fn renamed_since(repo: &Repo, from: &str, to: Option<&str>) -> HashMap<String, String> {
    let mut args = vec!["diff", "--name-status", "-z", "--find-renames", "--diff-filter=R", "--no-ext-diff", "--end-of-options", from];
    args.extend(to);
    args.push("--");
    let out = repo.run(&args).unwrap_or_default();
    // `R<score> NUL <old> NUL <new> NUL`.
    let fields: Vec<&str> = out.split(|&b| b == 0).map(|f| std::str::from_utf8(f).unwrap_or("")).collect();
    fields.as_chunks::<3>().0.iter().map(|[_, from, to]| ((*from).to_owned(), (*to).to_owned())).collect()
}

/// Which of `commits` are behind `base`: work that was already there when the branch left it
/// (or `base` moved past it). Commits git no longer has aren't.
pub fn behind(repo: &Repo, commits: &[String], base: &str) -> HashSet<String> {
    let distinct: HashSet<&str> = commits.iter().map(String::as_str).filter(|c| !c.is_empty()).collect();
    if distinct.is_empty() {
        return HashSet::new();
    }
    let Ok(Some(base)) = crate::repo::resolve(repo, base) else { return HashSet::new() };
    let list = |before: &[&str], after: &[&str]| -> Option<HashSet<String>> {
        let args: Vec<&str> = before.iter().copied().chain(distinct.iter().copied()).chain(after.iter().copied()).collect();
        let out = repo.run(&args).ok()?;
        Some(String::from_utf8_lossy(&out).lines().map(str::to_owned).collect())
    };
    let Some(there) = list(&["rev-list", "--no-walk", "--ignore-missing"], &["--"]) else { return HashSet::new() };
    let Some(ahead) = list(&["rev-list", "--ignore-missing"], &["--not", &base, "--"]) else { return HashSet::new() };
    there.into_iter().filter(|c| !ahead.contains(c) && *c != base).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "one\ntwo\nthree\nconst total = price * count;\nfive\nsix\n";

    fn at(start: u32, end: u32) -> Place {
        Place::Lines { start, end, changed: false }
    }

    #[test]
    fn lines_move_with_the_code_around_them() {
        assert_eq!(follow(FILE, FILE, 4, 4), at(4, 4));
        assert_eq!(follow(FILE, &format!("zero\nnew\n{FILE}"), 4, 4), at(6, 6), "lines added above");
        assert_eq!(follow(FILE, &FILE.replace("one\ntwo\n", ""), 4, 4), at(2, 2), "lines removed above");
        assert_eq!(follow(FILE, &FILE.replace("five", "5"), 4, 4), at(4, 4), "a change next to it");
        assert_eq!(follow(FILE, &FILE.replace('\n', "\r\n"), 4, 5), at(4, 5), "other line endings");
        assert_eq!(follow(FILE, &FILE.replace("const", "    const"), 4, 4), at(4, 4), "indented");
    }

    #[test]
    fn an_edited_line_is_found_again() {
        let changed = |start, end| Place::Lines { start, end, changed: true };
        assert_eq!(follow(FILE, &FILE.replace("price * count", "price * count * rate"), 4, 4), changed(4, 4));
        // Among the lines it was rewritten into, the one like it.
        let split = FILE.replace("const total = price * count;", "if (!count) {\n  return;\n}\nconst total = price * Math.max(count, 1);");
        assert_eq!(follow(FILE, &split, 4, 4), changed(7, 7));
        // Nothing like it, but a line in its place.
        assert_eq!(follow(FILE, &FILE.replace("const total = price * count;", "done()"), 4, 4), changed(4, 4));
        // A range grows and shrinks with what happens inside it.
        assert_eq!(follow(FILE, &FILE.replace("three\n", "three\n3.5\n"), 3, 4), changed(3, 5));
        assert_eq!(follow(FILE, &FILE.replace("three\n", ""), 2, 4), changed(2, 3));
        assert_eq!(follow(FILE, &FILE.replace("two\n", ""), 2, 4), changed(2, 3), "its first line removed");
    }

    #[test]
    fn a_removed_line_leaves_its_place() {
        assert_eq!(follow(FILE, &FILE.replace("const total = price * count;\n", ""), 4, 4), Place::Removed { after: 3 });
        assert_eq!(follow(FILE, &FILE.replace("one\ntwo\n", ""), 1, 2), Place::Removed { after: 0 });
        assert_eq!(follow(FILE, &FILE.replace("six\n", ""), 6, 6), Place::Removed { after: 5 });
        assert_eq!(follow(FILE, "", 4, 4), Place::Removed { after: 0 });
        // Removed along with an edit next to it.
        let gone = FILE.replace("three\nconst total = price * count;\nfive\n", "thirty\n");
        assert!(matches!(follow(FILE, &gone, 4, 4), Place::Removed { .. }), "{:?}", follow(FILE, &gone, 4, 4));
    }

    #[test]
    fn a_long_rewritten_range_is_found_in_good_time() {
        let text = |f: &str| (0..8000).map(|i| format!("{f} value_{i} = compute({i}, other_{i}, [{i}; 3]).unwrap();\n")).collect::<String>();
        let t = Instant::now();
        let place = follow(&text("let"), &text("const"), 1, 8000);
        assert_eq!(place, Place::Lines { start: 1, end: 8000, changed: true });
        assert!(t.elapsed() < Duration::from_secs(3), "took {:?}", t.elapsed());
    }

    #[test]
    fn lines_that_are_there_twice_are_not_guessed_at() {
        // Moved to where the same text is twice: either could be it.
        let saved = "const total = price * count;\none\ntwo\nthree\nfour\n";
        let twice = "one\ntwo\nthree\nfour\nconst total = price * count;\nfive\nconst total = price * count;\n";
        assert!(matches!(follow(saved, twice, 1, 1), Place::Removed { .. }));
        assert_eq!(follow(saved, "one\ntwo\nthree\nfour\nconst total = price * count;\n", 1, 1), at(5, 5));
        // Too little to tell by.
        assert!(matches!(follow("}\none\ntwo\nthree\n", "one\ntwo\nthree\n}\n", 1, 1), Place::Removed { .. }));
    }

    #[test]
    fn an_excerpt_shows_a_line_around_and_cuts_long_ranges() {
        let shown = |text: &str, start, end| -> Vec<(u32, bool)> { excerpt(text, start, end).iter().map(|l| (l.no, l.commented)).collect() };
        assert_eq!(shown(FILE, 4, 4), [(3, false), (4, true), (5, false)]);
        assert_eq!(shown(FILE, 1, 2), [(1, true), (2, true), (3, false)]);
        assert_eq!(shown(FILE, 6, 6), [(5, false), (6, true)]);
        let long: String = (1..=50).map(|i| format!("{i}\n")).collect();
        let lines = shown(&long, 10, 40);
        assert_eq!(lines.len(), MAX_LINES as usize + 1, "{lines:?}");
        assert_eq!((lines[0], lines[10], lines[11], lines[12]), ((9, false), (19, true), (40, true), (41, false)));
    }
}

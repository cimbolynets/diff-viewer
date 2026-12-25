//! What is new in a file since it was marked viewed ([`crate::marks`]), and a diff with only that
//! of it. Both sides of a file are put together from the diff that is shown, never read again: a
//! mark is of what was on screen.

use crate::comments::Store;
use crate::doc::{new_after, new_first, old_after, old_first};
use crate::git::{GitError, Repo};
use crate::marks::{Mark, Sides, change_of, which};
use crate::model::{Diff, FileDiff, Line, LineKind};
use crate::parse;
use crate::snapshot::Blobs;
use rayon::prelude::*;
use similar::{Algorithm, DiffOp};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// How many lines in one place, gone since they were viewed or before, are compared at most.
const MAX_GONE: usize = 20_000;

/// What there is new in a file whose change isn't the one that was marked viewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// It is being looked into.
    Asked,
    /// Nothing: only what it is compared with changed.
    Nothing,
    /// Something, that can be shown alone: how many lines it adds and removes.
    Something { additions: u32, deletions: u32 },
    /// It can't be told: what the file was isn't known, or more than its lines changed.
    Unknown,
}

/// What there is new in a file, and what that was found out from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New {
    /// The change it was marked with ([`Mark::change`]).
    pub viewed: String,
    pub news: News,
    of: Option<Compared>,
}

impl New {
    /// Of a file marked with change `viewed`: it is being looked into.
    pub fn asked(viewed: String) -> New {
        New { viewed, news: News::Asked, of: None }
    }
}

/// What a file viewed was, and what it is: its blob on the old side, and a hash of its text now.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Compared {
    was: Sides,
    named: bool,
    on: Option<String>,
    now: String,
}

/// What a file's hunks are from, when they are only what is new since it was marked viewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinceViewed {
    /// The change it was marked with.
    pub viewed: String,
    /// All of its change now, as marks know it, and how many lines that adds and removes.
    pub change: String,
    pub additions: u32,
    pub deletions: u32,
    /// The blob it is compared with: none for a new file.
    pub on: Option<String>,
    /// The file as it was viewed, on what it is compared with now. Its hunks count its lines, but
    /// the lines themselves have the numbers of the diff's old side.
    pub was: Arc<str>,
    pub now: Arc<str>,
    /// The lines of `was` that the diff's old side has.
    old: Vec<Run>,
    /// The number in `was` of each line of its hunks: 0 for one that isn't in it.
    nos: Vec<u32>,
}

/// `len` lines from `was` on are those from `old` on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    was: u32,
    old: u32,
    len: u32,
}

impl SinceViewed {
    /// The number in what was viewed of line `i` of the hunks.
    pub(crate) fn no_of(&self, i: usize) -> Option<u32> {
        self.nos.get(i).copied()
    }

    /// The number that line `was` has on the diff's old side: 0 if that doesn't have it.
    pub fn old_no(&self, was: u32) -> u32 {
        let run = self.old[..self.old.partition_point(|r| r.was <= was)].last();
        run.filter(|r| was < r.was + r.len).map_or(0, |r| r.old + (was - r.was))
    }

    /// The first and the last line that `was`, the first and the last of some, have on the diff's old
    /// side: (0, 0) if it has none of them.
    pub fn old_lines(&self, was: (u32, u32)) -> (u32, u32) {
        let there = |r: &&Run| r.was <= was.1 && r.was + r.len > was.0;
        let first = self.old[self.old.partition_point(|r| r.was + r.len <= was.0)..].first().filter(there);
        let last = self.old[..self.old.partition_point(|r| r.was <= was.1)].last().filter(there);
        first.zip(last).map_or((0, 0), |(a, b)| (a.old + was.0.saturating_sub(a.was), b.old + (was.1 - b.was).min(b.len - 1)))
    }

    /// Where line `was` is, or would be, on the diff's old side.
    pub fn old_at(&self, was: u32) -> u32 {
        let run = self.old[..self.old.partition_point(|r| r.was <= was)].last();
        run.map_or(1, |r| r.old + (was - r.was).min(r.len))
    }

    /// Where line `old` of the diff's old side is, or would be, in what was viewed.
    pub fn was_at(&self, old: u32) -> u32 {
        let run = self.old[..self.old.partition_point(|r| r.old <= old)].last();
        run.map_or(1, |r| r.was + (old - r.old).min(r.len))
    }
}

/// Files marked viewed, and where what they were is kept.
pub struct Marked {
    pub store: Arc<Store>,
    /// Each, and whether only what is new in it is to be shown.
    pub files: Vec<(Mark, bool)>,
    /// What was found out before: not looked for again.
    pub known: Vec<New>,
}

/// What is new in a file, looked for.
struct Found {
    file: usize,
    new: New,
    part: Option<Part>,
}

struct Part {
    hunks: Vec<u8>,
    since: SinceViewed,
    /// What it is compared with.
    old: String,
}

impl Marked {
    /// What is new in the files of `diff` that aren't as they were marked, by file. `base` is the
    /// revision of its old side.
    pub fn news(&self, repo: &Repo, base: &dyn Fn() -> Option<String>, diff: &Diff) -> HashMap<usize, New> {
        self.look(repo, base, diff, None).into_iter().map(|f| (f.file, f.new)).collect()
    }

    /// With the parts asked for, in hunks with `context` lines around.
    fn look(&self, repo: &Repo, base: &dyn Fn() -> Option<String>, diff: &Diff, context: Option<u32>) -> Vec<Found> {
        // Of two that are one file by their paths, none is told apart.
        let mut at: HashMap<_, Option<usize>> = HashMap::new();
        for (i, f) in diff.files.iter().enumerate() {
            at.entry(which(f.old_path.as_deref(), f.new_path.as_deref())).and_modify(|i| *i = None).or_insert(Some(i));
        }
        let changed = self.files.par_iter().filter_map(|(mark, alone)| {
            let file = (*at.get(&which(mark.old.as_deref(), mark.new.as_deref()))?)?;
            let f = &diff.files[file];
            let change = f.since_viewed.as_ref().map_or_else(|| change_of(diff, f, None), |s| s.change.clone());
            // A binary file's is told by more than its patch.
            (change != mark.change).then_some((file, mark, *alone && context.is_some(), change))
        });
        let changed: Vec<_> = changed.collect();
        let known: HashMap<&Compared, News> = self.known.iter().filter_map(|n| Some((n.of.as_ref()?, n.news))).collect();
        let mut olds = Olds::of(repo, diff, changed.iter().map(|c| c.0));
        let changed = changed.into_iter().map(|(file, mark, alone, change)| {
            let (f, sides) = (&diff.files[file], mark.sides.as_ref());
            let mut ask = || {
                let sides = sides.filter(|s| !f.binary && s.modes == modes(f))?;
                let now = olds.sides(diff, f, base)?;
                let of = Compared { was: sides.clone(), named: mark.new == f.new_path, on: now.on.clone(), now: crate::files::sha(now.new.as_bytes()) };
                if let Some(&news) = known.get(&of).filter(|_| !alone) {
                    return Some((of, Err(news)));
                }
                // What it was compared with, if that is another by now.
                let before = match &sides.on {
                    on if *on == now.on => None,
                    None => Some(String::new()),
                    Some(on) => Some(olds.read(on, f.old_path.as_deref()?, now.converted)?.1),
                };
                Some((of, Ok((self.store.viewed(&sides.was)?, before, now))))
            };
            let asked = ask();
            (file, mark, alone, change, asked)
        });
        let changed: Vec<_> = changed.collect();
        let settings = std::sync::OnceLock::new();
        let found = changed.into_par_iter().map(|(file, mark, alone, change, asked)| {
            let found = |news, of, part| Found { file, new: New { viewed: mark.change.clone(), news, of }, part };
            let (of, was, before, now) = match asked {
                None => return found(News::Unknown, None, None),
                Some((of, Err(news))) => return found(news, Some(of), None),
                Some((of, Ok((was, before, now)))) => (of, was, before, now),
            };
            let look = || -> Result<(News, Option<Part>), GitError> {
                let nothing = || if of.named { News::Nothing } else { News::Unknown };
                if before.is_none() && was == now.new {
                    return Ok((nothing(), None));
                }
                let settings = settings.get_or_init(|| repo.diff_settings().unwrap_or_default());
                let dir = Scratch::new(settings)?;
                let was = match before {
                    Some(before) => rebased(&before, (&now.old, &dir.edits(&before, &now.old)?), (&was, &dir.edits(&before, &was)?), &now.new),
                    None => was,
                };
                if was == now.new {
                    return Ok((nothing(), None));
                }
                let hunks = dir.hunks(&was, &now.new, context.filter(|_| alone).unwrap_or(0))?;
                let count = |sign: u8| hunks.split(|&b| b == b'\n').filter(|l| l.first() == Some(&sign)).count() as u32;
                let news = News::Something { additions: count(b'+'), deletions: count(b'-') };
                if !alone {
                    return Ok((news, None));
                }
                let (additions, deletions) = diff.files[file].counts();
                let since = SinceViewed { viewed: mark.change.clone(), change, additions, deletions, on: now.on, old: Vec::new(), nos: Vec::new(), was: was.into(), now: now.new.into() };
                Ok((news, Some(Part { hunks, since, old: now.old })))
            };
            match look() {
                Ok((news, part)) => found(news, Some(of), part),
                Err(_) => found(News::Unknown, None, None),
            }
        });
        found.collect()
    }

    /// Patch `raw`, read as `diff`, with only what is new of the files that is asked for; and what
    /// is new in all of them, by file.
    pub(crate) fn alone(&self, repo: &Repo, base: &dyn Fn() -> Option<String>, context: u32, raw: &[u8], diff: Diff) -> Result<(Diff, HashMap<usize, New>), parse::ParseError> {
        let (mut parts, mut news) = (HashMap::new(), HashMap::new());
        for f in self.look(repo, base, &diff, Some(context)) {
            parts.extend(f.part.map(|p| (f.file, p)));
            news.insert(f.file, f.new);
        }
        let starts = if parts.is_empty() { Vec::new() } else { sections(raw) };
        if starts.len() != diff.files.len() || parts.is_empty() {
            return Ok((diff, news));
        }
        let mut patch = raw[..starts[0]].to_vec();
        for (f, &from) in starts.iter().enumerate() {
            let section = &raw[from..starts.get(f + 1).copied().unwrap_or(raw.len())];
            match parts.get(&f) {
                Some(part) => {
                    patch.extend(&section[..hunks_at(section)]);
                    patch.extend(&part.hunks);
                }
                None => patch.extend(section),
            }
        }
        let whole = diff;
        let mut diff = parse::parse(&patch)?;
        for (f, Part { mut since, old, .. }) in parts {
            since.old = same_lines((&whole, &whole.files[f]), &old, (&diff, &diff.files[f]), &since);
            for l in diff.files[f].line_range() {
                let l = &mut diff.lines[l as usize];
                since.nos.push(l.old_no);
                l.old_no = since.old_no(l.old_no);
            }
            diff.files[f].since_viewed = Some(since.into());
        }
        Ok((diff, news))
    }
}

/// The marks of `files` of `diff`, just marked viewed, with what they are now, kept in `store`: of
/// those that this is known of. `base` as in [`Marked::news`].
pub fn keep(store: &Store, repo: &Repo, base: &dyn Fn() -> Option<String>, diff: &Diff, files: &[(usize, String)]) -> Vec<Mark> {
    let mut olds = Olds::of(repo, diff, files.iter().map(|f| f.0).filter(|&f| f < diff.files.len()));
    let of = |(f, change): &(usize, String)| {
        let f = diff.files.get(*f)?;
        let (on, now) = match &f.since_viewed {
            Some(s) => (s.on.clone(), s.now.to_string()),
            None => olds.sides(diff, f, base).map(|s| (s.on, s.new))?,
        };
        let sides = Sides { on, was: store.keep_viewed(&now).ok()?, modes: modes(f) };
        Some(Mark { old: f.old_path.clone(), new: f.new_path.clone(), change: change.clone(), sides: Some(sides) })
    };
    files.iter().filter_map(of).collect()
}

fn modes(f: &FileDiff) -> [Option<String>; 2] {
    [f.old_mode.clone(), f.new_mode.clone()]
}

/// Both sides of a file in a diff.
struct Texts {
    /// The blob of the old one, and whether its diffs show something else than it has.
    on: Option<String>,
    converted: bool,
    old: String,
    new: String,
}

/// Reads old sides through one git process, begun once there is one to read.
struct Olds<'a> {
    repo: &'a Repo,
    /// None within: it failed.
    blobs: Option<Option<Blobs>>,
    /// The old paths whose diffs show something else than the files have.
    converted: HashSet<String>,
}

impl<'a> Olds<'a> {
    /// For `files` of `diff`.
    fn of(repo: &'a Repo, diff: &Diff, files: impl Iterator<Item = usize>) -> Self {
        let paths: Vec<&str> = files.map(|f| &diff.files[f]).filter(|f| !f.binary).filter_map(|f| f.old_path.as_deref()).collect();
        let converted = if paths.is_empty() { HashSet::new() } else { repo.converted(&paths).unwrap_or_default() };
        Olds { repo, blobs: None, converted }
    }

    /// The blob `name` names, as diffs show a file of it at `path` if it is `converted`.
    fn read(&mut self, name: &str, path: &str, converted: bool) -> Option<(String, String)> {
        if name.contains('\n') {
            return None;
        }
        let mut bytes = Vec::new();
        let blobs = self.blobs.get_or_insert_with(|| Blobs::open(&self.repo.clone().offline()).ok());
        let oid = match blobs.as_mut()?.read_named(name, &mut bytes) {
            Ok(oid) => oid?,
            Err(_) => {
                // What git says next can't be told from the rest of this answer.
                *blobs = None;
                return None;
            }
        };
        if converted {
            bytes = self.repo.read_blob(&oid, Some(path)).ok()?;
        }
        Some((oid, String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())))
    }

    /// Both sides of file `f` of `diff`: none for one that is binary or gone, or if the patch isn't
    /// of what git has.
    fn sides(&mut self, diff: &Diff, f: &FileDiff, base: &dyn Fn() -> Option<String>) -> Option<Texts> {
        if f.binary || f.new_path.is_none() {
            return None;
        }
        let Some(path) = f.old_path.as_deref() else {
            return Some(Texts { on: None, converted: false, old: String::new(), new: new_side(diff, f, "")? });
        };
        // Of one only renamed, the patch doesn't say which blob it is.
        let name = match f.index.as_ref().and_then(|i| i.split_once("..")) {
            Some((old, _)) => old.to_owned(),
            None => format!("{}:{path}", base()?),
        };
        // One that is converted can read as its hunks do without it: they are only some of its lines.
        // A symlink isn't, whatever its path is.
        let first = self.converted.contains(path);
        [first, !first].into_iter().find_map(|converted| {
            let (oid, old) = self.read(&name, path, converted)?;
            let new = new_side(diff, f, &old)?;
            Some(Texts { on: Some(oid), converted, old, new })
        })
    }
}

/// The new side of file `f` of `diff`, whose old one is `old`: none if its hunks aren't of that.
pub fn new_side(diff: &Diff, f: &FileDiff, old: &str) -> Option<String> {
    let old: Vec<&str> = old.split_inclusive('\n').collect();
    let mut out = String::with_capacity(old.iter().map(|l| l.len()).sum());
    let mut at = 0;
    for h in &f.hunks {
        let from = usize::try_from(old_first(h) - 1).ok()?;
        out.extend(old.get(at..from)?.iter().copied());
        at = from;
        let lines = &diff.lines[h.lines.start as usize..h.lines.end as usize];
        for (i, l) in lines.iter().enumerate() {
            let text = diff.line_text(l);
            let ends = lines.get(i + 1).is_none_or(|n| n.kind != LineKind::NoNewline);
            let end = match (l.cr, ends) {
                (true, true) => "\r\n",
                (true, false) => "\r",
                (false, true) => "\n",
                (false, false) => "",
            };
            if matches!(l.kind, LineKind::Context | LineKind::Removed) {
                old.get(at).filter(|o| o.strip_suffix(end) == Some(text))?;
                at += 1;
            }
            if matches!(l.kind, LineKind::Context | LineKind::Added) {
                out.extend([text, end]);
            }
        }
        if at as i64 + 1 != old_after(h) || new_after(h) < new_first(h) {
            return None;
        }
    }
    out.extend(old.get(at..)?.iter().copied());
    Some(out)
}

/// Lines of one file for those of another: replaced, added (none of the first) or removed.
type Edit = (Range<usize>, Range<usize>);

/// `was`, made from `before`, made from what that became instead: `old` and `was`, each with the
/// edits that make it of `before`. As a rebase does it, but for asking about lines next to each other.
/// Lines that both changed are as in `was`; what both added at one place is in the order `now` has.
fn rebased(before: &str, (old, base): (&str, &[Edit]), (was, own): (&str, &[Edit]), now: &str) -> String {
    let split = |t| str::split_inclusive(t, '\n').collect::<Vec<&str>>();
    let (before, old, was, now) = (split(before), split(old), split(was), split(now));
    let mut out: Vec<&str> = Vec::with_capacity(now.len());
    let (mut at, mut base, mut own) = (0, base.iter().peekable(), own.iter().peekable());
    // Whether two edits are of the same lines, one of them inside of the other.
    let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    loop {
        let (b, o) = match (base.peek(), own.peek()) {
            (None, None) => break,
            (Some(&b), None) => (Some(b), None),
            (None, Some(&o)) => (None, Some(o)),
            // Both are in the way of each other, or the one that ends first is first.
            (Some(&b), Some(&o)) if meet(&b.0, &o.0) || b.0 == o.0 => (Some(b), Some(o)),
            (Some(&b), Some(&o)) if (b.0.end, b.0.start) <= (o.0.end, o.0.start) => (Some(b), None),
            (_, Some(&o)) => (None, Some(o)),
        };
        let first = b.or(o).expect("one of them");
        out.extend(&before[at..first.0.start.min(o.unwrap_or(first).0.start)]);
        match (b, o) {
            (Some(b), Some(o)) if b.0 == o.0 && b.0.is_empty() => {
                let (b, o) = (&old[b.1.clone()], &was[o.1.clone()]);
                let place = |part: &[&str]| now.windows(part.len()).position(|w| w == part);
                let both = |first: &[&str], then: &[&str]| place(&[first, then].concat()).is_some();
                let own_first = both(o, b) || !both(b, o) && place(o).zip(place(b)).is_some_and(|(o, b)| o < b);
                match b == o {
                    true => out.extend(o),
                    false if own_first => out.extend(o.iter().chain(b)),
                    false => out.extend(b.iter().chain(o)),
                }
                at = first.0.end;
                base.next();
                own.next();
            }
            (Some(b), Some(o)) => {
                // All that touch each other are one.
                let (from, mut to) = (b.0.start.min(o.0.start), b.0.end.max(o.0.end));
                let (start, mut end) = (o.1.start - (o.0.start - from), o.1.end);
                let mut last = o.0.end;
                base.next();
                own.next();
                loop {
                    if let Some(b) = base.next_if(|b| b.0.start < to) {
                        to = to.max(b.0.end);
                    } else if let Some(o) = own.next_if(|o| o.0.start < to) {
                        (to, last, end) = (to.max(o.0.end), o.0.end, o.1.end);
                    } else {
                        break;
                    }
                }
                out.extend(&was[start..end + (to - last)]);
                at = to;
            }
            (Some(b), None) => {
                out.extend(&old[b.1.clone()]);
                at = b.0.end;
                base.next();
            }
            (None, _) => {
                out.extend(&was[first.1.clone()]);
                at = first.0.end;
                own.next();
            }
        }
    }
    out.extend(&before[at..]);
    out.concat()
}

/// The lines that both sides of a file have by its hunks: where they are on the old one and the new
/// one, and how many. The last go on without end.
fn kept(diff: &Diff, f: &FileDiff) -> Vec<(u32, u32, u32)> {
    let mut runs: Vec<(u32, u32, u32)> = Vec::new();
    let (mut old, mut new) = (1, 1);
    let mut run = |old: &mut u32, new: &mut u32, len: u32| {
        match runs.last_mut().filter(|r| r.0 + r.2 == *old && r.1 + r.2 == *new) {
            Some(last) => last.2 += len,
            None if len > 0 => runs.push((*old, *new, len)),
            None => {}
        }
        (*old, *new) = (*old + len, *new + len);
    };
    for h in &f.hunks {
        let before = old_first(h) as u32 - old;
        run(&mut old, &mut new, before);
        for l in &diff.lines[h.lines.start as usize..h.lines.end as usize] {
            match l.kind {
                LineKind::Context => run(&mut old, &mut new, 1),
                LineKind::Removed => old += 1,
                LineKind::Added => new += 1,
                LineKind::NoNewline => {}
            }
        }
    }
    let rest = u32::MAX / 2 - old.max(new);
    run(&mut old, &mut new, rest);
    runs
}

/// The lines that what was viewed has from `old`, the old side of `whole`, by what the diff says of
/// those there are now, which `part` compares it with. Of those gone since, the ones that the diff
/// removes in the same place, if they read the same.
fn same_lines(whole: (&Diff, &FileDiff), old: &str, part: (&Diff, &FileDiff), since: &SinceViewed) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let (now, was) = (kept(whole.0, whole.1), kept(part.0, part.1));
    let (mut i, mut j) = (0, 0);
    // Those of the lines now, that both have.
    while let (Some(&(old, a, m)), Some(&(was, b, n))) = (now.get(i), was.get(j)) {
        let (from, to) = (a.max(b), (a + m).min(b + n));
        if from < to {
            runs.push(Run { was: was + (from - b), old: old + (from - a), len: to - from });
        }
        if a + m <= b + n { i += 1 } else { j += 1 }
    }
    let gone = |(diff, f): (&'_ Diff, &FileDiff)| -> Vec<u32> {
        let removed = |l: &&Line| l.kind == LineKind::Removed;
        f.hunks.iter().flat_map(|h| &diff.lines[h.lines.start as usize..h.lines.end as usize]).filter(removed).map(|l| l.old_no).collect()
    };
    let (olds, wases): (Vec<&str>, Vec<&str>) = (old.split_inclusive('\n').collect(), since.was.split_inclusive('\n').collect());
    let (gone_old, gone_was) = (gone(whole), gone(part));
    let mut found = Vec::new();
    let mut from = (0, 0);
    let ends = runs.iter().map(|r| (r.old, r.was)).chain([(u32::MAX, u32::MAX)]);
    for (old, was) in ends {
        let to = (gone_old.partition_point(|&l| l < old), gone_was.partition_point(|&l| l < was));
        let (a, b) = (&gone_old[from.0..to.0], &gone_was[from.1..to.1]);
        from = to;
        if a.is_empty() || b.is_empty() || a.len() + b.len() > MAX_GONE {
            continue;
        }
        let read = |lines: &[u32], of: &[&str]| lines.iter().map(|&l| of.get(l as usize - 1).copied().unwrap_or_default().to_owned()).collect::<Vec<_>>();
        for op in similar::capture_diff_slices(Algorithm::Patience, &read(a, &olds), &read(b, &wases)) {
            if let DiffOp::Equal { old_index, new_index, len } = op {
                found.extend((0..len).map(|k| Run { was: b[new_index + k], old: a[old_index + k], len: 1 }));
            }
        }
    }
    runs.extend(found);
    runs.sort_unstable_by_key(|r| r.was);
    runs
}

/// Where each file's section of a patch begins: no line of a hunk begins so.
fn sections(raw: &[u8]) -> Vec<usize> {
    let mut at = 0;
    let lines = raw.split_inclusive(|&b| b == b'\n').map(|l| {
        at += l.len();
        (at - l.len(), l)
    });
    lines.filter(|(_, l)| l.starts_with(b"diff --git ")).map(|(at, _)| at).collect()
}

/// Where the hunks of a section begin.
fn hunks_at(section: &[u8]) -> usize {
    let mut at = 0;
    for l in section.split_inclusive(|&b| b == b'\n') {
        if l.starts_with(b"@@ ") {
            break;
        }
        at += l.len();
    }
    at
}

/// A folder of ours for the files that git compares, for as long as it does. It isn't of the
/// repository, whose attributes would have them converted: only `settings` of that are asked for.
struct Scratch<'a> {
    dir: PathBuf,
    settings: &'a [String],
}

impl Scratch<'_> {
    fn new(settings: &[String]) -> std::io::Result<Scratch<'_>> {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("dv-viewed-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Scratch { dir, settings })
    }

    /// The hunks from `was` to `now`, as the repository's diffs have them.
    fn hunks(&self, was: &str, now: &str, context: u32) -> Result<Vec<u8>, GitError> {
        self.compare(was, now, self.settings, &[&format!("-U{context}")])
    }

    /// What makes `to` of `from`, as merges see it.
    fn edits(&self, from: &str, to: &str) -> Result<Vec<Edit>, GitError> {
        let hunks = self.compare(from, to, &[], &["-U0", "--histogram", "--no-indent-heuristic"])?;
        let range = |r: &str| {
            let (start, count) = r[1..].split_once(',').unwrap_or((&r[1..], "1"));
            let (start, count) = (start.parse::<usize>().ok()?, count.parse::<usize>().ok()?);
            let first = if count == 0 { start } else { start - 1 };
            Some(first..first + count)
        };
        let headers = hunks.split(|&b| b == b'\n').filter(|l| l.starts_with(b"@@ ")).map(String::from_utf8_lossy);
        Ok(headers
            .filter_map(|h| {
                let mut words = h.split(' ').skip(1);
                Some((range(words.next()?)?, range(words.next()?)?))
            })
            .collect())
    }

    fn compare(&self, from: &str, to: &str, settings: &[String], args: &[&str]) -> Result<Vec<u8>, GitError> {
        for (name, text) in [("from", from), ("to", to)] {
            std::fs::write(self.dir.join(name), text)?;
        }
        let mut patch = crate::git::compare_files(&self.dir, ["from", "to"], settings, args)?;
        Ok(patch.split_off(hunks_at(&patch)))
    }
}

impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(hunks: &str) -> Diff {
        parse::parse(format!("diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n{hunks}").as_bytes()).unwrap()
    }

    #[test]
    fn the_new_side_is_put_together_from_the_old_one() {
        let new = |old: &str, hunks: &str| {
            let d = diff(hunks);
            new_side(&d, &d.files[0], old)
        };
        let old = "1\n2\n3\n4\n5\n";
        assert_eq!(new(old, "@@ -2 +2,2 @@\n-2\n+two\n+2.5\n@@ -4 +4,0 @@\n-4\n").as_deref(), Some("1\ntwo\n2.5\n3\n5\n"));
        assert_eq!(new(old, "@@ -0,0 +1 @@\n+0\n").as_deref(), Some("0\n1\n2\n3\n4\n5\n"), "added at the top");
        assert_eq!(new(old, "@@ -5 +5 @@\n-5\n+five\n\\ No newline at end of file\n").as_deref(), Some("1\n2\n3\n4\nfive"));
        assert_eq!(new("a", "@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+a\n").as_deref(), Some("a\n"), "only its end");
        assert_eq!(new("a\r\nb\r\n", "@@ -1,2 +1,2 @@\n a\r\n-b\r\n+b\n").as_deref(), Some("a\r\nb\n"), "line ends as they are");
        assert_eq!(new("", "@@ -0,0 +1,2 @@\n+a\n+b\n").as_deref(), Some("a\nb\n"), "a new file");
        // Not of that old side.
        assert_eq!(new("1\nzwei\n", "@@ -2 +2 @@\n-2\n+two\n"), None);
        assert_eq!(new("1\n", "@@ -5 +5 @@\n-5\n+five\n"), None);
        assert_eq!(new("1\n2", "@@ -2 +2 @@\n-2\n+two\n"), None, "another end");
    }

    #[test]
    fn lines_of_what_was_viewed_are_found_on_the_old_side() {
        // The base's 2 was made two lines, its 4 was taken out. Then the 5 was, and one more added.
        let (old, was) = ("1\n2\n3\n4\n5\n", "1\ntwo\n2.5\n3\n5\n");
        let whole = diff("@@ -2 +2,2 @@\n-2\n+two\n+2.5\n@@ -4,2 +5 @@\n-4\n-5\n+six\n");
        let part = diff("@@ -5 +5 @@\n-5\n+six\n");
        let mut since = SinceViewed { viewed: String::new(), change: String::new(), additions: 0, deletions: 0, on: None, old: Vec::new(), nos: Vec::new(), was: was.into(), now: "".into() };
        since.old = same_lines((&whole, &whole.files[0]), old, (&part, &part.files[0]), &since);
        assert_eq!([1, 2, 3, 4, 5, 6].map(|l| since.old_no(l)), [1, 0, 0, 3, 5, 6], "past its end, as many more");
        assert_eq!([1, 2, 3, 4, 5].map(|l| since.old_at(l)), [1, 2, 2, 3, 5]);
        let some = [(1, 1), (1, 3), (2, 3), (2, 4), (3, 6), (0, 0)];
        assert_eq!(some.map(|l| since.old_lines(l)), [(1, 1), (1, 1), (0, 0), (3, 3), (3, 6), (0, 0)]);
        assert_eq!([1, 2, 3, 4, 5].map(|l| since.was_at(l)), [1, 2, 4, 5, 5]);
    }

    #[test]
    fn a_change_is_made_again_on_another_base() {
        let edits = |from: &str, to: &str| Scratch::new(&[]).unwrap().edits(from, to).unwrap();
        let on = |before: &str, old: &str, was: &str, now: &str| rebased(before, (old, &edits(before, old)), (was, &edits(before, was)), now);
        assert_eq!(edits("1\n2\n3\n4\n", "0\n1\n3\n4!\n"), [(0..0, 0..1), (1..2, 2..2), (3..4, 3..4)]);
        let old = "1\n2\n3\n4\n5\n6\n";
        assert_eq!(on(old, "0\n1\n2\n3\n4\n5\n", "1\ntwo\n3\n4\n5\n6\n7\n", ""), "0\n1\ntwo\n3\n4\n5\n7\n");
        assert_eq!(on(old, "1\n2\nB\n4\n5\n6\n", "1\nW\n3\nw\n5\n6\n", ""), "1\nW\nB\nw\n5\n6\n", "next to each other");
        assert_eq!(on(old, "1\nb\nb\nb\n6\n", "1\n2\nw\n4\nw\n6\n", ""), "1\n2\nw\n4\nw\n6\n", "the same lines, as viewed");
        assert_eq!(on(old, "1\nb\n4\n5\n6\n", "1\n2\nw\nw\nw\n6\n", ""), "1\n2\nw\nw\nw\n6\n", "some of them the same");
        assert_eq!(on(old, "1\nb\n2\n3\n4\n5\n6\n", "1\nw\n2\n3\n4\n5\n6\n", "1\nw\nb\n2\n"), "1\nw\nb\n2\n3\n4\n5\n6\n", "both added, as they are now");
        assert_eq!(on(old, "1\nb\n2\n3\n4\n5\n6\n", "1\nw\n2\n3\n4\n5\n6\n", ""), "1\nb\nw\n2\n3\n4\n5\n6\n", "neither is there");
        assert_eq!(on(old, "1\nx\n2\n3\n4\n5\n6\n", "1\nx\n2\n3\n4\n5\n6\n", ""), "1\nx\n2\n3\n4\n5\n6\n", "added once");
        assert_eq!(on("1\nx\n2", "1!\nx\n2\n", "1\nx\n2\n3", ""), "1!\nx\n2\n3");
        assert_eq!(on("", "a\n", "b\n", "b\na\n"), "b\na\n", "both new");
    }

    #[test]
    fn a_line_that_reads_as_the_start_of_a_file_is_none() {
        let raw = b"diff --git a/f b/f\n@@ -1 +1 @@\n-diff --git a/x b/x\n+@@ x\ndiff --git a/g b/g\nBinary files a/g and b/g differ\n";
        let starts = sections(raw);
        assert_eq!(starts.iter().map(|&s| &raw[s..s + 18]).collect::<Vec<_>>(), [b"diff --git a/f b/f", b"diff --git a/g b/g"]);
        assert_eq!(&raw[hunks_at(raw)..][..3], b"@@ ");
        assert_eq!(hunks_at(&raw[starts[1]..]), raw.len() - starts[1], "one without hunks");
    }
}

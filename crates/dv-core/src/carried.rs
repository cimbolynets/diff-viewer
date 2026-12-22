//! What became of the files and lines of a diff in a later read of it: what was held on to in the
//! first is found again in the second.

use crate::marks::change_of;
use crate::model::{Diff, FileDiff, Line, LineKind};
use rayon::prelude::*;
use similar::{Algorithm, DiffOp};
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long the lines of one file are compared for: past it they are matched more roughly.
const DIFF_TIME: Duration = Duration::from_millis(50);
const GONE: u32 = u32::MAX;

/// The files and lines of a diff in a later read of it.
#[derive(Default)]
pub struct Carried {
    /// Of each file now: which one it was.
    was: Vec<Option<usize>>,
    /// Of each file now that was there: the lines it had, and where they are.
    lines: Vec<Option<(Range<u32>, Lines)>>,
    /// Where the lines of each file began, and which one that is now, in their order.
    from: Vec<(u32, usize)>,
    files_then: usize,
}

enum Lines {
    /// Nothing changed: from this one on, in order.
    Same(u32),
    /// Each one's ([`GONE`]: none).
    Changed(Vec<u32>),
}

impl Lines {
    /// Where line `then` of those that were `range` is.
    fn at(&self, range: &Range<u32>, then: u32) -> Option<u32> {
        let k = then.checked_sub(range.start).filter(|_| then < range.end)?;
        match self {
            Lines::Same(start) => Some(start + k),
            Lines::Changed(lines) => Some(lines[k as usize]).filter(|&l| l != GONE),
        }
    }
}

impl Carried {
    pub fn between(then: &Diff, now: &Diff) -> Carried {
        Carried::of(then, now, same_files(then, now))
    }

    /// [`Carried::between`], where file `was[f]` is known to be file `f` now.
    pub fn of(then: &Diff, now: &Diff, was: Vec<Option<usize>>) -> Carried {
        let lines: Vec<Option<(Range<u32>, Lines)>> = was.par_iter().zip(&now.files).map(|(w, g)| {
            let f = &then.files[(*w)?];
            let lines = if same_file(then, f, now, g) { Lines::Same(g.line_range().start) } else { Lines::Changed(same_lines(then, f, now, g).unwrap_or_else(|| lines_now(then, f, now, g))) };
            Some((f.line_range(), lines))
        }).collect();
        let mut from: Vec<(u32, usize)> = lines.iter().enumerate().filter_map(|(f, l)| Some((l.as_ref()?.0.start, f))).filter(|&(_, f)| lines[f].as_ref().is_some_and(|l| !l.0.is_empty())).collect();
        from.sort_unstable();
        Carried { was, lines, from, files_then: then.files.len() }
    }

    /// Which one file `now` was.
    pub fn was(&self, now: usize) -> Option<usize> {
        self.was.get(now).copied().flatten()
    }

    /// Which one file `then` is.
    pub fn file(&self, then: usize) -> Option<usize> {
        self.was.iter().position(|w| *w == Some(then))
    }

    /// Whether file `now` was there as it is.
    pub fn is_same(&self, now: usize) -> bool {
        matches!(self.lines.get(now), Some(Some((_, Lines::Same(_)))))
    }

    /// Whether all of it is: the same patch (but for what is in binary files).
    pub fn all_same(&self) -> bool {
        self.files_then == self.was.len() && (0..self.was.len()).all(|f| self.was[f] == Some(f) && self.is_same(f))
    }

    /// Where line `then` of the patch is now.
    pub fn line(&self, then: u32) -> Option<u32> {
        let &(_, file) = self.from[..self.from.partition_point(|&(start, _)| start <= then)].last()?;
        self.lines[file].as_ref().and_then(|(range, lines)| lines.at(range, then))
    }

    /// The lines of file `now` that were there: where they are, and where they were.
    pub fn lines_of(&self, now: usize) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.lines.get(now).into_iter().flatten().flat_map(|(range, lines)| range.clone().filter_map(move |then| Some((lines.at(range, then)?, then))))
    }

    /// The number that line `no` of file `now`'s old (else new) side has now, going by the nearest
    /// line of the patch.
    pub fn number(&self, then: &Diff, diff: &Diff, now: usize, old: bool, no: u32) -> Option<u32> {
        let number = |d: &Diff, l: u32| if old { d.lines[l as usize].old_no } else { d.lines[l as usize].new_no };
        let near = self.lines_of(now).filter_map(|(is, was)| Some((number(diff, is), number(then, was))).filter(|&(a, b)| a > 0 && b > 0));
        let (is, was) = near.min_by_key(|&(_, was)| (was.abs_diff(no), was > no))?;
        u32::try_from(i64::from(no) + i64::from(is) - i64::from(was)).ok()
    }
}

/// Which file of `then` each one of `now` is: that of the same paths, or path, or (renamed since)
/// one that comes from the same file. A path can be there twice, taken out of the index and there on
/// disk: none is two of them.
fn same_files(then: &Diff, now: &Diff) -> Vec<Option<usize>> {
    type Key<'a> = (Option<&'a str>, Option<&'a str>);
    let keys: [fn(&FileDiff) -> Key; 3] =
        [|f| (f.old_path.as_deref(), f.new_path.as_deref()), |f| (None, Some(f.path())), |f| (f.old_path.as_deref(), None)];
    let mut was = vec![None; now.files.len()];
    let mut taken = vec![false; then.files.len()];
    for key in keys {
        let left = then.files.iter().enumerate().filter(|&(i, _)| !taken[i]);
        let mut left: HashMap<Key, usize> = left.map(|(i, f)| (key(f), i)).filter(|(k, _)| *k != (None, None)).collect();
        for (w, f) in was.iter_mut().zip(&now.files).filter(|(w, _)| w.is_none()) {
            *w = left.remove(&key(f));
            if let Some(i) = *w {
                taken[i] = true;
            }
        }
    }
    was
}

/// Whether file `f` of `a` is changed as `g` of `b` is, but for what is in a binary one.
pub(crate) fn same_file(a: &Diff, f: &FileDiff, b: &Diff, g: &FileDiff) -> bool {
    f.old_path == g.old_path
        && f.new_path == g.new_path
        && f.status == g.status
        && f.binary == g.binary
        && f.similarity == g.similarity
        && f.old_mode == g.old_mode
        && f.new_mode == g.new_mode
        && f.since_viewed == g.since_viewed
        && f.hunks.len() == g.hunks.len()
        && f.hunks.iter().zip(&g.hunks).all(|(h, i)| {
            (h.old_start, h.old_count, h.new_start, h.new_count) == (i.old_start, i.old_count, i.new_start, i.new_count)
                && a.str_at(&h.section) == b.str_at(&i.section)
        })
        && f.line_range().len() == g.line_range().len()
        && f.line_range().zip(g.line_range()).all(|(x, y)| {
            let (l, m) = (&a.lines[x as usize], &b.lines[y as usize]);
            l.kind == m.kind && l.cr == m.cr && l.old_no == m.old_no && l.new_no == m.new_no && a.line_text(l) == b.line_text(m)
        })
}

/// Where each line of `f` is in `g`, if more or less is shown there of the same change (what is new since
/// it was viewed): the one with its number.
fn same_lines(then: &Diff, f: &FileDiff, now: &Diff, g: &FileDiff) -> Option<Vec<u32>> {
    let change = |d: &Diff, f: &FileDiff| f.since_viewed.as_ref().map_or_else(|| change_of(d, f, None), |s| s.change.clone());
    let viewed = |f: &FileDiff| f.since_viewed.as_ref().map(|s| s.viewed.clone());
    if viewed(f) == viewed(g) || change(then, f) != change(now, g) {
        return None;
    }
    // A line that is new now is told by where it is there, another by where it was.
    let key = |l: &Line| if l.new_no > 0 { (true, l.new_no) } else { (false, l.old_no) };
    let there: HashMap<_, u32> = g.line_range().map(|l| (key(&now.lines[l as usize]), l)).filter(|(k, _)| k.1 > 0).collect();
    let at = |l: &Line| there.get(&key(l)).copied().filter(|&m| now.line_text(&now.lines[m as usize]) == then.line_text(l));
    Some(f.line_range().map(|l| at(&then.lines[l as usize]).unwrap_or(GONE)).collect())
}

/// Where each line of `f` is in `g`: a removed one among the removed, others among the others.
fn lines_now(then: &Diff, f: &FileDiff, now: &Diff, g: &FileDiff) -> Vec<u32> {
    let read = |d: &Diff, r: Range<u32>| -> Vec<(bool, u64)> {
        use std::hash::BuildHasher;
        // The same one for both sides, whatever it is.
        let hash = |t: &str| std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(t);
        r.map(|l| &d.lines[l as usize]).map(|l| (l.kind == LineKind::Removed, hash(d.line_text(l)))).collect()
    };
    let (a, b) = (read(then, f.line_range()), read(now, g.line_range()));
    let start = g.line_range().start;
    let mut out = vec![GONE; a.len()];
    // Mostly one place changed.
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    for (l, now) in out[..head].iter_mut().zip(start..) {
        *l = now;
    }
    for k in 1..=tail {
        out[a.len() - k] = start + (b.len() - k) as u32;
    }
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    for op in similar::capture_diff_slices_deadline(Algorithm::Patience, a, b, Some(Instant::now() + DIFF_TIME)) {
        if let DiffOp::Equal { old_index, new_index, len } = op {
            for k in 0..len {
                out[head + old_index + k] = start + (head + new_index + k) as u32;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn diff(files: &[(&str, &str)]) -> Diff {
        let file = |(name, body): &(&str, &str)| format!("diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n{body}");
        parse(files.iter().map(file).collect::<String>().as_bytes()).unwrap()
    }

    fn text(d: &Diff, l: Option<u32>) -> Option<&str> {
        l.map(|l| d.line_text(&d.lines[l as usize]))
    }

    #[test]
    fn lines_are_found_in_a_later_read() {
        let same = ("a.ts", "@@ -1,2 +1,3 @@\n one\n+more\n two\n");
        let then = diff(&[same, ("b.ts", "@@ -10,4 +10,4 @@\n ten\n-old\n+new\n twelve\n last\n"), ("gone.ts", "@@ -1 +1 @@\n-x\n+y\n")]);
        // Lines added above, one of the changed ones edited, and another file before it.
        let now = diff(&[("aa.ts", "@@ -1 +1 @@\n-p\n+q\n"), same, ("b.ts", "@@ -1,2 +1,4 @@\n top\n+x\n+y\n second\n@@ -10,4 +12,4 @@\n ten\n-old\n+newer\n twelve\n last\n")]);
        let c = Carried::between(&then, &now);
        assert_eq!([c.was(0), c.was(1), c.was(2)], [None, Some(0), Some(1)]);
        assert_eq!([c.file(0), c.file(1), c.file(2)], [Some(1), Some(2), None]);
        assert_eq!([c.is_same(0), c.is_same(1), c.is_same(2), c.all_same()], [false, true, false, false]);
        for l in 0..then.lines.len() as u32 {
            let was = then.line_text(&then.lines[l as usize]);
            let want = (!["new", "x", "y"].contains(&was)).then_some(was);
            assert_eq!(text(&now, c.line(l)), want, "line {l}");
        }
        assert_eq!(c.line(then.lines.len() as u32), None);
        assert_eq!(c.lines_of(1).count(), 3);
        // Numbers go by what is nearest: two more lines above them.
        assert_eq!([c.number(&then, &now, 2, false, 12), c.number(&then, &now, 2, false, 40), c.number(&then, &now, 2, true, 11)], [Some(14), Some(42), Some(11)]);
        assert!(Carried::between(&then, &diff(&[same, ("b.ts", "@@ -10,4 +10,4 @@\n ten\n-old\n+new\n twelve\n last\n"), ("gone.ts", "@@ -1 +1 @@\n-x\n+y\n")])).all_same());
        assert!(!Carried::between(&then, &diff(&[same])).all_same());
    }

    /// A path can be there twice: taken out of the index, and there on disk.
    #[test]
    fn two_files_of_one_path_are_told_apart() {
        let gone = "diff --git a/x b/x\ndeleted file mode 100644\n--- a/x\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-a\n";
        let new = "diff --git a/x b/x\nnew file mode 100644\n--- /dev/null\n+++ b/x\n@@ -0,0 +1,1 @@\n+b\n";
        let read = |s: String| crate::parse::parse(s.as_bytes()).unwrap();
        let (both, one) = (read(format!("{gone}{new}")), read(new.to_owned()));
        let c = Carried::between(&both, &both);
        assert!(c.all_same());
        assert_eq!((c.file(0), c.file(1)), (Some(0), Some(1)));
        let c = Carried::between(&both, &one);
        assert_eq!((c.file(0), c.file(1)), (None, Some(0)));
        // One in place of the other is it, as before.
        let c = Carried::between(&one, &read(gone.to_owned()));
        assert_eq!(c.file(0), Some(0));
    }
}

//! Which added line each removed line of a change became, and what differs between the two.
//!
//! Git gives a change as a run of removed lines and a run of added ones. Lines of the two are
//! paired by how much they have in common, in order, whatever their indentation: a block
//! wrapped in `try {` lies beside itself, not beside the lines above it.

use crate::model::{Diff, LineKind};
use rayon::prelude::*;
use similar::{Algorithm, DiffOp};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;

/// Not paired.
pub const ALONE: u32 = u32::MAX;
/// Share of their characters two lines must have in common to be the same line, changed.
const ALIKE: f32 = 0.5;
/// Most pairs of lines compared for one change; larger ones are cut at lines both sides have once.
const MOST_COMPARED: usize = 40_000;
/// Characters from which on a line counts in full when lines compete for a partner: `}` is
/// like every other `}`.
const TELLING: u32 = 24;
/// Most words and signs of a line that are compared one by one.
const MOST_WORDS: usize = 1_000;

/// Of a file: the removed and added lines that go together, and what changed in which.
type Found = (Vec<(u32, u32)>, Vec<(u32, [u32; 2])>);

/// How the changed lines of a diff go together.
#[derive(Default)]
pub struct Changes {
    /// Of each line in `diff.lines`: the one it was, or became ([`ALONE`]: none).
    beside: Vec<u32>,
    /// What changed against that one, as byte ranges of the line's text: every line's, in order.
    ranges: Vec<[u32; 2]>,
    /// Where each line's end in `ranges`.
    ends: Vec<u32>,
}

impl Changes {
    pub fn of(diff: &Diff) -> Changes {
        let found: Vec<Found> = diff.files.par_iter().map(|f| {
            let (mut pairs, mut ranges) = (Vec::new(), Vec::new());
            for hunk in &f.hunks {
                changes_in(diff, hunk.lines.clone(), &mut pairs, &mut ranges);
            }
            (pairs, ranges)
        }).collect();
        let mut out = Changes { beside: vec![ALONE; diff.lines.len()], ..Changes::default() };
        let mut ranges: Vec<(u32, [u32; 2])> = Vec::with_capacity(found.iter().map(|f| f.1.len()).sum());
        for (pairs, found) in found {
            for (d, a) in pairs {
                out.beside[d as usize] = a;
                out.beside[a as usize] = d;
            }
            ranges.extend(found);
        }
        ranges.sort_by_key(|r| (r.0, r.1[0]));
        out.ends = Vec::with_capacity(diff.lines.len());
        let mut at = 0;
        for line in 0..diff.lines.len() as u32 {
            while ranges.get(at).is_some_and(|r| r.0 == line) {
                at += 1;
            }
            out.ends.push(at as u32);
        }
        out.ranges = ranges.into_iter().map(|r| r.1).collect();
        out
    }

    /// The line `line` was before the change, or became.
    pub fn beside(&self, line: u32) -> Option<u32> {
        self.beside.get(line as usize).copied().filter(|&l| l != ALONE)
    }

    /// What changed in `line` against that one.
    pub fn ranges(&self, line: usize) -> &[[u32; 2]] {
        let start = line.checked_sub(1).map_or(0, |l| self.ends[l]);
        &self.ranges[start as usize..self.ends[line] as usize]
    }

    /// One more line, unchanged.
    pub fn push_plain(&mut self) {
        self.beside.push(ALONE);
        self.ends.push(self.ranges.len() as u32);
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}

/// Pairs the lines of each change in `lines`, a hunk, and finds what differs in the pairs.
fn changes_in(diff: &Diff, lines: Range<u32>, pairs: &mut Vec<(u32, u32)>, ranges: &mut Vec<(u32, [u32; 2])>) {
    let kind = |i: u32| diff.lines[i as usize].kind;
    let text = |i: u32| diff.line_text(&diff.lines[i as usize]);
    let mut i = lines.start;
    while i < lines.end {
        if kind(i) != LineKind::Removed {
            i += 1;
            continue;
        }
        let mut run = |of: LineKind| {
            let mut out = Vec::new();
            while i < lines.end && (kind(i) == of || kind(i) == LineKind::NoNewline) {
                out.extend((kind(i) == of).then_some(i));
                i += 1;
            }
            out
        };
        let (dels, adds) = (run(LineKind::Removed), run(LineKind::Added));
        if adds.is_empty() {
            continue;
        }
        let words = |of: &[u32]| of.iter().map(|&l| Words::of(text(l))).collect::<Vec<_>>();
        let mut found = Vec::new();
        pair(&words(&dels), &words(&adds), (0, 0), &mut found);
        for (d, a) in found {
            let (d, a) = (dels[d], adds[a]);
            pairs.push((d, a));
            if let Some((old, new)) = changed_ranges(text(d), text(a)) {
                ranges.extend(old.into_iter().map(|r| (d, r)).chain(new.into_iter().map(|r| (a, r))));
            }
        }
    }
}

/// Which of the texts `old` became which of `new`: pairs, in order on both sides, by how much they
/// have in common.
pub fn paired(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    paired_by(old, new, |_, _, score| score)
}

/// As `paired`, with a preference for each candidate, in original coordinates.
/// Zero rules out a pair. The comparison budget and monotonic ordering still apply.
pub fn paired_by(old: &[&str], new: &[&str], score: impl Fn(usize, usize, f32) -> f32) -> Vec<(usize, usize)> {
    fn words<'a>(of: &[&'a str]) -> Vec<Words<'a>> {
        of.iter().map(|t| Words::of(t)).collect()
    }
    let mut out = Vec::new();
    pair_with(&words(old), &words(new), (0, 0), &mut out, &score);
    out
}

/// What differs between two lists: which items of `old` have others of `new` in their place, in
/// order. Either range can be empty.
pub fn differences<T: std::hash::Hash + Eq + Ord>(old: &[T], new: &[T]) -> Vec<(Range<usize>, Range<usize>)> {
    // By what is equal: where one side has nothing, the other's place isn't always right.
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let equal = similar::capture_diff_slices(Algorithm::Patience, old, new).into_iter().filter(|op| matches!(op, DiffOp::Equal { .. }));
    for (o, n) in equal.map(|op| (op.old_range(), op.new_range())).chain([(old.len()..old.len(), new.len()..new.len())]) {
        if o.start > i || n.start > j {
            out.push((i..o.start, j..n.start));
        }
        (i, j) = (o.end, n.end);
    }
    out
}

/// A line's words and signs without the space around them, to be compared with others'.
struct Words<'a> {
    text: &'a str,
    /// Each one's hash and how often it is there, times its length; by hash.
    counts: Vec<(u64, u32)>,
    /// Characters in all.
    len: u32,
}

impl<'a> Words<'a> {
    fn of(text: &'a str) -> Words<'a> {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let text = text.trim();
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        let mut all: Vec<(u64, u32)> = pieces(text)
            .filter(|p| !p.trim().is_empty())
            .take(MOST_WORDS)
            .map(|p| (hasher.hash_one(p), p.len() as u32))
            .collect();
        all.sort_unstable();
        let len = all.iter().map(|w| w.1).sum();
        all.dedup_by(|next, kept| {
            let same = next.0 == kept.0;
            kept.1 += if same { next.1 } else { 0 };
            same
        });
        Words { text, counts: all, len }
    }

    /// Share of their characters that the two have in common, 0 to 1.
    fn likeness(&self, other: &Words) -> f32 {
        if self.text == other.text {
            return 1.;
        }
        let all = self.len + other.len;
        // The most it can be, seen at once.
        if (2 * self.len.min(other.len)) as f32 / (all.max(1) as f32) < ALIKE {
            return 0.;
        }
        let (mut a, mut b, mut shared) = (0, 0, 0);
        while let (Some(x), Some(y)) = (self.counts.get(a), other.counts.get(b)) {
            match x.0.cmp(&y.0) {
                std::cmp::Ordering::Less => a += 1,
                std::cmp::Ordering::Greater => b += 1,
                std::cmp::Ordering::Equal => {
                    shared += x.1.min(y.1);
                    a += 1;
                    b += 1;
                }
            }
        }
        2. * shared as f32 / all.max(1) as f32
    }

    /// What pairing the two is worth; none if they aren't alike.
    fn worth(&self, other: &Words) -> Option<f32> {
        let likeness = self.likeness(other);
        (likeness >= ALIKE).then(|| likeness * (1 + self.len.max(other.len).min(TELLING)) as f32)
    }
}

/// Pairs of `dels` and `adds`, in order on both sides, that are worth the most together.
/// `at`: where the two begin in what they are parts of.
fn pair(dels: &[Words], adds: &[Words], at: (usize, usize), out: &mut Vec<(usize, usize)>) {
    pair_with(dels, adds, at, out, &|_, _, value| value);
}

fn pair_with(dels: &[Words], adds: &[Words], at: (usize, usize), out: &mut Vec<(usize, usize)>, score: &dyn Fn(usize, usize, f32) -> f32) {
    let worth_of = |d: usize, a: usize| score(at.0 + d, at.1 + a, dels[d].worth(&adds[a]).unwrap_or(0.));
    if dels.is_empty() || adds.is_empty() {
        return;
    }
    if dels.len().saturating_mul(adds.len()) > MOST_COMPARED {
        let (mut d, mut a) = (0, 0);
        let same: Vec<_> = in_both_once(dels, adds).into_iter().filter(|&(d, a)| worth_of(d, a) > 0.).collect();
        if same.is_empty() {
            // Nothing to go by: line by line.
            out.extend((0..dels.len().min(adds.len())).filter(|&k| worth_of(k, k) > 0.).map(|k| (at.0 + k, at.1 + k)));
            return;
        }
        for (sd, sa) in same.into_iter().chain([(dels.len(), adds.len())]) {
            pair_with(&dels[d..sd], &adds[a..sa], (at.0 + d, at.1 + a), out, score);
            if sd < dels.len() {
                out.push((at.0 + sd, at.1 + sa));
            }
            (d, a) = (sd + 1, sa + 1);
        }
        return;
    }
    // best[d][a]: the most that dels[d..] and adds[a..] are worth.
    let w = adds.len() + 1;
    let mut best = vec![0f32; (dels.len() + 1) * w];
    let mut worth = vec![0f32; dels.len() * adds.len()];
    for d in (0..dels.len()).rev() {
        for a in (0..adds.len()).rev() {
            let v = worth_of(d, a);
            worth[d * adds.len() + a] = v;
            let paired = if v > 0. { v + best[(d + 1) * w + a + 1] } else { 0. };
            best[d * w + a] = paired.max(best[(d + 1) * w + a]).max(best[d * w + a + 1]);
        }
    }
    let (mut d, mut a) = (0, 0);
    while d < dels.len() && a < adds.len() {
        let (v, now) = (worth[d * adds.len() + a], best[d * w + a]);
        if v > 0. && now == v + best[(d + 1) * w + a + 1] {
            out.push((at.0 + d, at.1 + a));
            (d, a) = (d + 1, a + 1);
        } else if now == best[(d + 1) * w + a] {
            d += 1;
        } else {
            a += 1;
        }
    }
}

/// Lines that each side has once, the same but for the space around them: as many as are in
/// order on both.
fn in_both_once(dels: &[Words], adds: &[Words]) -> Vec<(usize, usize)> {
    let once = |of: &[Words]| {
        let mut seen: HashMap<String, Option<usize>> = HashMap::new();
        for (i, w) in of.iter().enumerate().filter(|(_, w)| w.len >= TELLING / 2) {
            match seen.entry(w.text.to_owned()) {
                Entry::Vacant(e) => drop(e.insert(Some(i))),
                Entry::Occupied(mut e) => drop(e.insert(None)),
            }
        }
        seen
    };
    let (old, new) = (once(dels), once(adds));
    let mut both: Vec<(usize, usize)> = old.iter().filter_map(|(t, d)| Some(((*d)?, (*new.get(t)?)?))).collect();
    both.sort_unstable();
    // The longest run of them whose places in `adds` grow too.
    let (mut ends, mut before): (Vec<usize>, Vec<usize>) = (Vec::new(), vec![usize::MAX; both.len()]);
    for (i, &(_, a)) in both.iter().enumerate() {
        let k = ends.partition_point(|&e| both[e].1 < a);
        before[i] = if k > 0 { ends[k - 1] } else { usize::MAX };
        if k == ends.len() { ends.push(i) } else { ends[k] = i }
    }
    let mut out = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied().unwrap_or(usize::MAX);
    while at != usize::MAX {
        out.push(both[at]);
        at = before[at];
    }
    out.reverse();
    out
}

type Ranges = Vec<[u32; 2]>;

/// What changed between two lines, in each: whole words, and of the indentation what one has
/// more. `None` when they are equal, or when most of both changed (marking it would say nothing).
pub fn changed_ranges(a: &str, b: &str) -> Option<(Ranges, Ranges)> {
    if a == b {
        return None;
    }
    let indent = |t: &str| t.len() - t.trim_start().len();
    let (ia, ib) = (indent(a), indent(b));
    let (mut old, mut new) = if a[ia..] == b[ib..] { Default::default() } else { changed_words(&a[ia..], &b[ib..])? };
    let same = a[..ia].chars().zip(b[..ib].chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>();
    for (ranges, indent) in [(&mut old, ia), (&mut new, ib)] {
        for r in ranges.iter_mut() {
            *r = r.map(|at| at + indent as u32);
        }
        if indent > same {
            ranges.insert(0, [same as u32, indent as u32]);
        }
    }
    Some((old, new))
}

/// [`changed_ranges`] of two texts that differ.
fn changed_words(a: &str, b: &str) -> Option<(Ranges, Ranges)> {
    let (old, new): (Vec<&str>, Vec<&str>) = (pieces(a).take(MOST_WORDS + 1).collect(), pieces(b).take(MOST_WORDS + 1).collect());
    let ops = if old.len() > MOST_WORDS || new.len() > MOST_WORDS {
        vec![between_ends(a, b)]
    } else {
        similar::capture_diff_slices(Algorithm::Myers, &old, &new)
    };
    let long = ops.len() == 1 && (old.len() > MOST_WORDS || new.len() > MOST_WORDS);
    let starts = |of: &[&str]| of.iter().scan(0, |at, p| { let s = *at; *at += p.len(); Some(s) }).collect::<Vec<usize>>();
    let (at_old, at_new) = (starts(&old), starts(&new));
    let bytes = |at: &[usize], text: &str, r: Range<usize>| {
        if long { return r }
        at.get(r.start).copied().unwrap_or(text.len())..at.get(r.end).copied().unwrap_or(text.len())
    };
    let (mut ra, mut rb): (Ranges, Ranges) = (Vec::new(), Vec::new());
    for op in ops.iter().filter(|op| !matches!(op, DiffOp::Equal { .. })) {
        let (o, n) = (bytes(&at_old, a, op.old_range()), bytes(&at_new, b, op.new_range()));
        for (out, text, r) in [(&mut ra, a, o), (&mut rb, b, n)] {
            if r.is_empty() {
                continue;
            }
            match out.last_mut() {
                // A sign or a space between two changes is part of one.
                Some(last) if text[last[1] as usize..r.start].chars().filter(|c| !c.is_whitespace()).count() <= 1 => last[1] = r.end as u32,
                _ => out.push([r.start as u32, r.end as u32]),
            }
        }
    }
    let mostly = |of: &Ranges, text: &str| of.iter().map(|r| (r[1] - r[0]) as usize).sum::<usize>() * 10 > text.len().max(1) * 7;
    if mostly(&ra, a) && mostly(&rb, b) {
        return None;
    }
    Some((ra, rb))
}

/// The change between what two lines begin and end with alike, in bytes.
fn between_ends(a: &str, b: &str) -> DiffOp {
    let start: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let end: usize = a[start..].chars().rev().zip(b[start..].chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    DiffOp::Replace { old_index: start, old_len: a.len() - end - start, new_index: start, new_len: b.len() - end - start }
}

/// A line cut into words, runs of space, and single signs.
pub fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let kind = |c: char| if c.is_alphanumeric() || c == '_' { 1 } else if c.is_whitespace() { 2 } else { 0 };
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = match kind(first) {
            0 => first.len_utf8(),
            k => rest.find(|c| kind(c) != k).unwrap_or(rest.len()),
        };
        let (piece, more) = rest.split_at(end);
        rest = more;
        Some(piece)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(a: &str, b: &str) -> Option<(Vec<String>, Vec<String>)> {
        let cut = |t: &str, rs: Ranges| rs.iter().map(|r| t[r[0] as usize..r[1] as usize].to_owned()).collect();
        changed_ranges(a, b).map(|(x, y)| (cut(a, x), cut(b, y)))
    }

    fn some(a: &[&str], b: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
        let own = |s: &[&str]| s.iter().map(|s| (*s).to_owned()).collect();
        Some((own(a), own(b)))
    }

    #[test]
    fn whole_words_that_changed_are_marked_and_nothing_between_them() {
        assert_eq!(marked("let total = price * qty;", "let total = price * quantity;"), some(&["qty"], &["quantity"]));
        assert_eq!(marked("return JSON.parse(text)", "return /* pure */ JSON.parse(text)"), some(&[], &["/* pure */ "]));
        assert_eq!(marked("uses: a@15ec02a # v45.0.5", "uses: a@6aa18f # v45.0.6"), some(&["15ec02a", "5"], &["6aa18f", "6"]));
        assert_eq!(marked("f(first.one, x, keep_this)", "f(second.two, y, keep_this)"), some(&["first.one, x"], &["second.two, y"]));
        assert_eq!(marked("  minify: true,", "    minify: false,"), some(&["true"], &["  ", "false"]));
        // What was only added says nothing of how near the changes to the removed line are.
        let (old, new) = ("let total = sum(items)[0];", "const total = sum(items).max[1];");
        assert_eq!(marked(old, new), some(&["let", "0"], &["const", ".max[1"]));
        assert_eq!(marked(new, old), some(&["const", ".max[1"], &["let", "0"]));
    }

    #[test]
    fn of_the_indentation_only_what_one_line_has_more_is_marked() {
        assert_eq!(changed_ranges("  a()", "      a()"), Some((vec![], vec![[2, 6]])));
        assert_eq!(changed_ranges("\t\ta()", "\ta()"), Some((vec![[1, 2]], vec![])));
        assert_eq!(changed_ranges("\ta()", "    a()"), Some((vec![[0, 1]], vec![[0, 4]])));
    }

    #[test]
    fn lines_with_little_in_common_have_nothing_marked() {
        assert_eq!(marked("abcdefgh", "zyxwvuts"), None);
        assert_eq!(marked("same", "same"), None);
    }

    #[test]
    fn differences_are_what_is_between_equal_runs() {
        let of = |a: &str, b: &str| differences(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>());
        assert_eq!(of("abc", "abc"), []);
        assert_eq!(of("abcd", "axcd"), [(1..2, 1..2)]);
        assert_eq!(of("", "ab"), [(0..0, 0..2)]);
        assert_eq!(of("abcxyz", "xyz"), [(0..3, 0..0)]);
        let mut at = (0, 0);
        for (o, n) in of("the quick brown fox jumps", "a quick red fox that jumped over") {
            assert!(o.start >= at.0 && n.start >= at.1, "in order on both sides");
            at = (o.end, n.end);
        }
    }

    #[test]
    fn marks_fall_between_characters() {
        assert_eq!(marked("café au lait", "cafè au lait"), some(&["café"], &["cafè"]));
        let long = "é ".repeat(MOST_WORDS);
        assert_eq!(marked(&format!("{long}a{long}"), &format!("{long}ü{long}")), some(&["a"], &["ü"]));
    }

    /// `(removed, added)` texts of the rows the change is shown in.
    fn rows(dels: &[&str], adds: &[&str]) -> Vec<(usize, usize)> {
        let [dels, adds] = [dels, adds].map(|of| of.iter().map(|t| Words::of(t)).collect::<Vec<_>>());
        let mut out = Vec::new();
        pair(&dels, &adds, (0, 0), &mut out);
        out
    }

    #[test]
    fn a_block_wrapped_in_another_lies_beside_itself() {
        let old = ["const { code } = await transform({", "  minify: true,", "  code: Buffer.from(css),", "})", "return code"];
        let mut new = vec!["try {".to_owned()];
        new.extend(old.iter().map(|l| format!("  {l}")));
        new.extend(["} catch (e) {", "  throw e", "}"].map(str::to_owned));
        let new: Vec<&str> = new.iter().map(String::as_str).collect();
        assert_eq!(rows(&old, &new), (0..5).map(|i| (i, i + 1)).collect::<Vec<_>>());
    }

    #[test]
    fn a_line_is_paired_with_the_one_most_like_it() {
        assert_eq!(rows(&["let a = compute(first)"], &["let b = other()", "let a = compute(first, second)"]), [(0, 1)]);
        assert_eq!(rows(&["import x from 'y'"], &["export default run()"]), []);
    }

    #[test]
    fn a_change_of_thousands_of_lines_is_paired_too() {
        let old: Vec<String> = (0..5_000).map(|i| format!("const value_{i} = {i}")).collect();
        let mut new: Vec<String> = old.iter().map(|l| format!("  {l}")).collect();
        new.insert(0, "if (ready) {".to_owned());
        let (o, n): (Vec<&str>, Vec<&str>) = (old.iter().map(String::as_str).collect(), new.iter().map(String::as_str).collect());
        assert_eq!(rows(&o, &n), (0..5_000).map(|i| (i, i + 1)).collect::<Vec<_>>());
    }

    #[test]
    fn pairs_runs_inside_hunks() {
        let d = crate::parse::parse(b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,4 @@\n keep\n-let x = 1;\n-let y = 2;\n+// both\n+let x = 10;\n+let y = 20;\n").unwrap();
        let c = Changes::of(&d);
        assert_eq!((0..6).map(|l| c.beside(l)).collect::<Vec<_>>(), [None, Some(4), Some(5), None, Some(1), Some(2)]);
        assert_eq!((c.ranges(0), c.ranges(1), c.ranges(3), c.ranges(4)), (&[][..], &[[8, 9]][..], &[][..], &[[8, 10]][..]));
    }
}

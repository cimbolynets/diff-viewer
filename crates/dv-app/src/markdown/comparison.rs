//! Which blocks of two versions stand beside each other. As in the diff of the source, the text that
//! Git left unchanged keeps the two sides level. What blocks say decides only between two such
//! places, the way it does for the changed lines of a hunk. What matches nothing is removed or added.

use super::document::{Passage, Shown, between, form, inks, texts, versions};
use super::*;
use dv_core::doc::Kept;
use dv_core::worddiff::{differences, paired_by};
use std::borrow::Cow;

/// What two blocks are worth together that have an unchanged line in common, at the least: about
/// as much as a line of code that is half the same.
const SHARES_A_LINE: f32 = 12.;

/// Only use the name of a column or row as evidence when it is distinctive.
pub(super) fn unique_names(rows: &[Vec<Flow>]) -> HashMap<&str, usize> {
    let mut names = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(name) = row.first().map(|c| c.text.as_str()).filter(|s| !s.is_empty()) {
            names.entry(name).and_modify(|n| *n = usize::MAX).or_insert(i);
        }
    }
    names.retain(|_, i| *i != usize::MAX);
    names
}

/// Which block of the old version became which of the new one, or was removed or added.
type Step = (Option<usize>, Option<usize>);

/// The blocks of each side that are between two places where both can be cut: at an unchanged line
/// of text that no block goes on over. All of them, in order.
fn groups(a: &[Block], b: &[Block], kept: &[Kept]) -> Vec<(Range<usize>, Range<usize>)> {
    // How far down the blocks up to each one go.
    let ends = |of: &[Block]| of.iter().scan(0, |end, b| { *end = b.lines.1.max(*end); Some(*end) }).collect::<Vec<u32>>();
    let (ea, eb) = (ends(a), ends(b));
    let before = |of: &[Block], line: u32| of.partition_point(|b| b.lines.0 < line);
    let cut = |of: &[Block], ends: &[u32], line: u32| Some(before(of, line)).filter(|&i| i == 0 || ends[i - 1] < line);
    let (mut out, mut i, mut j) = (Vec::new(), 0, 0);
    let mut put = |x: usize, y: usize| {
        if x >= i && y >= j && (x, y) != (i, j) {
            out.push((i..x, j..y));
            (i, j) = (x, y);
        }
    };
    // Which blank line Git has as unchanged says nothing: there is one after every block.
    let is_blank = |k: &&Kept| before(a, k.old + k.len).checked_sub(1).is_none_or(|i| ea[i] < k.old);
    for k in kept.iter().filter(|k| !is_blank(k)) {
        // Between any two places where a block begins, all are the same.
        let begin = |of: &[Block], first: u32| of[before(of, first)..before(of, first + k.len)].iter().map(|b| b.lines.0 - first).collect::<Vec<_>>();
        let mut at = [vec![0, k.len], begin(a, k.old), begin(b, k.new)].concat();
        at.sort_unstable();
        at.dedup();
        for n in at {
            if let Some((x, y)) = cut(a, &ea, k.old + n).zip(cut(b, &eb, k.new + n)) {
                put(x, y);
            }
        }
    }
    put(a.len(), b.len());
    out
}

/// Whether an unchanged line is in both.
fn share_a_line(a: &Block, b: &Block, kept: &[Kept]) -> bool {
    let from = kept.partition_point(|k| k.old + k.len <= a.lines.0);
    kept[from..].iter().take_while(|k| k.old <= a.lines.1).any(|k| {
        let (first, last) = (a.lines.0.max(k.old) - k.old, a.lines.1.min(k.old + k.len - 1) - k.old);
        k.new + first <= b.lines.1 && b.lines.0 <= k.new + last
    })
}

/// What `a` and `b` are worth together, which have `common` in common; 0: they aren't versions of one.
fn score(a: &Block, b: &Block, common: f32, kept: &[Kept]) -> f32 {
    if std::mem::discriminant(&a.what) != std::mem::discriminant(&b.what) {
        return 0.;
    }
    if let (What::Text(x), What::Text(y)) = (&a.what, &b.what)
        && matches!(x.level, Level::Heading(_)) != matches!(y.level, Level::Heading(_))
        && x.text != y.text
    {
        return 0.;
    }
    if common < SHARES_A_LINE && share_a_line(a, b, kept) { SHARES_A_LINE } else { common }
}

/// `kept`: the lines that both versions have.
pub fn compare(a: &[Block], b: &[Block], kept: &[Kept]) -> Vec<Passage> {
    let key = |b: &Block| (form(b), texts(b), inks(b));
    let (ka, kb) = (a.iter().map(key).collect::<Vec<_>>(), b.iter().map(key).collect::<Vec<_>>());
    // A title is the same with other capitals.
    let (low_a, low_b) = (ka.iter().map(|k| k.1.to_lowercase()).collect::<Vec<_>>(), kb.iter().map(|k| k.1.to_lowercase()).collect::<Vec<_>>());
    let (says_a, says_b) = (low_a.iter().map(String::as_str).collect::<Vec<_>>(), low_b.iter().map(String::as_str).collect::<Vec<_>>());
    let worth = |i: usize, j: usize, common: f32| score(&a[i], &b[j], common, kept);
    let mut out = Vec::new();
    for (group, (old, new)) in groups(a, b, kept).into_iter().enumerate() {
        let mut steps = Vec::new();
        let (mut i, mut j) = (old.start, new.start);
        for (o, n) in differences(&ka[old.clone()], &kb[new.clone()]).into_iter().chain([(old.len()..old.len(), new.len()..new.len())]) {
            let (o, n) = (old.start + o.start..old.start + o.end, new.start + n.start..new.start + n.end);
            steps.extend((i..o.start).zip(j..n.start).map(|(i, j)| (Some(i), Some(j))));
            let pairs = paired_by(&says_a[o.clone()], &says_b[n.clone()], |x, y, common| worth(o.start + x, n.start + y, common));
            (i, j) = (o.end, n.end);
            between(pairs, o, n, &mut steps);
        }
        out.extend(passages(a, b, &steps, group));
    }
    out
}

/// What is shown of `steps`: blocks removed, added, or in both versions.
fn passages(a: &[Block], b: &[Block], steps: &[Step], group: usize) -> Vec<Passage> {
    let is_single = |s: &Step| s.0.is_none() || s.1.is_none();
    let gap = |s: &Step| s.0.map_or(0., |i| a[i].gap).max(s.1.map_or(0., |j| b[j].gap));
    // The two sides begin as far down: the first block of each has the same space over it.
    let gaps = |run: &[Step]| {
        let firsts = [run.iter().position(|s| s.0.is_some()), run.iter().position(|s| s.1.is_some())];
        let level = firsts.iter().flatten().map(|&k| gap(&run[k])).fold(0., f32::max);
        run.iter().enumerate().map(|(k, s)| if firsts.contains(&Some(k)) { level } else { gap(s) }).collect::<Vec<_>>()
    };
    steps
        .chunk_by(|s, t| is_single(s) && is_single(t))
        .flat_map(|run| run.iter().copied().zip(gaps(run)))
        .map(|((i, j), gap)| {
            let at = |b: &Block| Block { gap, ..b.clone() };
            let (x, y) = (i.map(|i| &a[i]), j.map(|j| &b[j]));
            let shown = match (x, y) {
                (Some(x), Some(y)) => {
                    let of = |b| if x.gap == y.gap { Cow::Borrowed(b) } else { Cow::Owned(at(b)) };
                    let (x, y) = (of(x), of(y));
                    versions(&x, &y).unwrap_or_else(|| Shown::Same { old: (x != y).then(|| Box::new(x.into_owned())), new: y.into_owned() })
                }
                (Some(x), None) => Shown::Removed(at(x)),
                (None, Some(y)) => Shown::Added(at(y)),
                (None, None) => unreachable!("a step is of a block"),
            };
            Passage {
                old: x.map_or((0, 0), |b| b.lines),
                new: y.map_or((0, 0), |b| b.lines),
                shown,
                renumbered: x.zip(y).is_some_and(|(x, y)| x.markers.iter().map(|m| &m.1).ne(y.markers.iter().map(|m| &m.1))),
                group: group as u32,
            }
        })
        .collect()
}

/// The unchanged lines of two texts, as a diff of theirs would have them.
#[cfg(test)]
pub fn kept_in(old: &str, new: &str) -> Vec<Kept> {
    let (a, b) = (old.lines().collect::<Vec<_>>(), new.lines().collect::<Vec<_>>());
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    for (o, n) in differences(&a, &b) {
        out.push(Kept { old: i as u32 + 1, new: j as u32 + 1, len: (o.start - i) as u32 });
        (i, j) = (o.end, n.end);
    }
    out.push(Kept { old: i as u32 + 1, new: j as u32 + 1, len: u32::MAX - i.max(j) as u32 - 1 });
    out.retain(|k| k.len > 0);
    out
}

#[cfg(test)]
mod tests {
    use super::super::document::read;
    use super::*;

    fn compared(old: &str, new: &str) -> Vec<Passage> {
        compare(&read(old), &read(new), &kept_in(old, new))
    }

    /// The first line on each side of what is shown in one row or one after another, by group.
    fn lines(of: &[Passage]) -> Vec<(u32, u32, u32)> {
        of.iter().map(|p| (p.group, p.old.0, p.new.0)).collect()
    }

    #[test]
    fn a_blank_line_doesnt_make_the_paragraphs_around_it_level() {
        let p = compared("One.\n\nTwo.\n\nThree.\n", "Uno!\n\nDos!\n\nTres!\n");
        assert_eq!(lines(&p), [(0, 1, 0), (0, 3, 0), (0, 5, 0), (0, 0, 1), (0, 0, 3), (0, 0, 5)]);
    }

    #[test]
    fn what_moved_past_an_unchanged_line_is_removed_and_added() {
        let text = "The scheduler locks expired runs together.";
        let p = compared(&format!("{text}\n\n## Title\n\nEnd.\n"), &format!("## Title\n\nEnd.\n\n{text}\n"));
        assert_eq!(lines(&p).iter().map(|l| (l.1, l.2)).collect::<Vec<_>>(), [(1, 0), (3, 1), (5, 3), (0, 5)]);
    }

    #[test]
    fn a_block_put_before_a_changed_one_leaves_that_beside_its_old_self() {
        let p = compared("Retries happen three times.\n", "Something else first.\n\nRetries happen five times.\n");
        assert_eq!(lines(&p), [(0, 0, 1), (0, 1, 3)]);
        assert!(matches!(p[1].shown, Shown::Changed { one: Some(_), .. }));
    }

    #[test]
    fn a_reworded_paragraph_is_beside_its_old_self_past_a_blank_line() {
        let old = "An answer you haven't seen is tagged New on its card.\n\nThe open window shows answers as they come.\n";
        let new = "An agent can begin comments too.\n\nThey count as open.\n\nWhat an agent said that you haven't seen is tagged New on its card.\n\nThe open window shows messages as they come.\n";
        // Git has the blank line under the first paragraphs as unchanged.
        let p = compare(&read(old), &read(new), &[Kept { old: 2, new: 2, len: 1 }]);
        assert_eq!(lines(&p), [(0, 0, 1), (0, 0, 3), (0, 1, 5), (0, 3, 7)]);
    }

    #[test]
    fn a_paragraph_half_reworded_is_beside_its_old_self_past_a_blank_line() {
        let old = "- The app\n- The tests\n\nBoth are pinned to exact releases: a newer one can change what the app draws.\n";
        let new = "Both are pinned to exact versions, because updates can change how the app renders.\n\n## Contributing\n";
        let p = compare(&read(old), &read(new), &[Kept { old: 3, new: 2, len: 1 }]);
        assert_eq!(lines(&p), [(0, 1, 0), (0, 2, 0), (0, 4, 1), (0, 0, 3)]);
    }

    #[test]
    fn a_heading_with_other_capitals_is_beside_its_old_self() {
        for (x, y) in [("How to contribute", "How To Contribute"), ("GETTING STARTED", "Getting started")] {
            let old = format!("Ask in the chat first.\n\n## {x}\n\nFork our repository.\n");
            let new = format!("Every language has its own project.\n\nThey are reviewed weekly.\n\n## {y}\n\nOpen an issue with your locale.\n");
            let p = compared(&old, &new);
            assert_eq!(lines(&p), [(0, 1, 0), (0, 0, 1), (0, 0, 3), (0, 3, 5), (0, 5, 0), (0, 0, 7)]);
            assert!(p[3].is_change(), "{x}");
        }
    }

    #[test]
    fn paragraphs_that_only_look_alike_are_removed_and_added() {
        let old = "The first file is read from disk.\n\nNothing else happens here.\n";
        let new = "Quite another beginning.\n\nThe last test is run from memory.\n";
        assert_eq!(lines(&compared(old, new)), [(0, 1, 0), (0, 3, 0), (0, 0, 1), (0, 0, 3)]);
    }

    #[test]
    fn only_the_first_of_unrelated_blocks_are_level() {
        let p = compared("Top.\n\n## Mountains\n\nGranite\n", "Top.\n\nOcean\n\n## Reef\n");
        let gaps: Vec<f32> = p.iter().filter_map(|p| match &p.shown { Shown::Removed(b) | Shown::Added(b) => Some(b.gap), _ => None }).collect();
        let [mountains, granite, ocean, reef] = gaps[..] else { panic!("{:?}", lines(&p)) };
        assert_eq!(mountains, ocean);
        assert!(granite < reef, "each has its own space over it: {gaps:?}");
    }

    #[test]
    fn code_around_an_unchanged_line_is_one_block_changed() {
        let code = |first: &str, last: &str| format!("```\n{first}\nkept()\n{last}\n```\n");
        let p = compared(&code("alpha beta gamma", "delta epsilon"), &code("one two three four", "five six"));
        let [Passage { shown: Shown::Changed { rows, .. }, .. }] = p.as_slice() else { panic!("{:?}", lines(&p)) };
        assert_eq!(rows, &[(1, 1)]);
    }

    #[test]
    fn blocks_beside_each_other_begin_as_far_down() {
        let p = compared("Top.\n\n## Mountains\n", "Top.\n\nOcean\n");
        let [_, Passage { shown: Shown::Removed(a), .. }, Passage { shown: Shown::Added(b), .. }] = p.as_slice() else { panic!("{:?}", lines(&p)) };
        assert_eq!(a.gap, b.gap);
    }

    #[test]
    fn list_width_never_changes_the_previous_items() {
        for last in [9, 99] {
            let old = (1..=last).map(|i| format!("{i}. Item {i}\n")).collect::<String>();
            let result = compared(&old, &format!("{old}{}. New item\n", last + 1));
            assert_eq!(result.iter().filter(|p| p.is_change()).count(), 1);
            assert!(matches!(result.last().unwrap().shown, Shown::Added(_)));
        }
        let items = compared("- outer\n- inner\n", "- outer\n  - inner\n");
        assert!(items.last().unwrap().is_change());
    }

    #[test]
    fn structural_edits_keep_both_versions() {
        for (old, new) in [
            ("|a|b|\n|-|-:|\n|c|d|", "|a|b|\n|-|:-|\n|c|d|"),
            ("```ts\nlet a = 1;\n```", "```js\nlet a = 1;\n```"),
            ("```\nx\n```", "> ```\n> x\n> ```"),
            ("|a|b|\n|-|-|\n|c|d|", "> |a|b|\n> |-|-|\n> |c|d|"),
        ] {
            let p = compared(old, new);
            assert!(matches!(p.as_slice(), [Passage { shown: Shown::Changed { one: None, .. }, .. }]), "{old}");
        }
    }

    #[test]
    fn repeated_keys_alone_do_not_make_two_table_rows_correspond() {
        let table = |v: &str| format!("|Key|Value|\n|---|---|\n|repeated key|{v}|\n|repeated key|last|");
        let changes = compared(&table("apple"), &table("pear"));
        let Shown::Changed { rows, .. } = &changes[0].shown else { panic!("table edit") };
        assert_eq!(rows, &[(0, 0), (2, 2)]);
    }

    #[test]
    fn a_table_header_with_other_capitals_is_the_same_row() {
        let table = |key: &str, value: &str| format!("|{key}|{value}|\n|---|---|\n|retry|3|\n");
        let p = compared(&table("config option", "default value"), &table("Config Option", "Default Value"));
        let Shown::Changed { one: Some(_), rows, .. } = &p[0].shown else { panic!("one table") };
        assert_eq!(rows, &[(0, 0), (1, 1)]);
    }

    #[test]
    fn table_headers_survive_a_wholly_rewritten_value() {
        let table = |v: &str| format!("|Key|Value|\n|---|---|\n|retry|{v}|");
        let p = compared(&table("old maximum number of allowed attempts"), &table("now defined by the driver options"));
        assert!(matches!(p[0].shown, Shown::Changed { one: Some(_), .. }));
    }
}

//! Decide which blocks to compare before assigning any screen positions.

use super::document::{Passage, Shown, form, inks, texts, versions};
use super::*;
use dv_core::worddiff::{differences, paired_by};

/// An edit to the paragraph breaks only. Keep the individual blocks addressable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Boundary {
    pub first: usize,
    pub split: bool,
}

impl Boundary {
    pub fn label(self) -> &'static str {
        if self.split { "Paragraph split" } else { "Paragraphs joined" }
    }
}

type Step = (Option<usize>, Option<usize>);

/// A heading belongs to its parent, the following blocks to the heading.
fn sections(blocks: &[Block]) -> Vec<Vec<&str>> {
    let mut path = Vec::new();
    blocks
        .iter()
        .map(|b| {
            if let What::Text(Flow { level: Level::Heading(n), text, .. }) = &b.what {
                path.truncate((*n as usize).saturating_sub(1));
                path.resize((*n as usize).saturating_sub(1), "");
                let parent = path.clone();
                path.push(text.as_str());
                parent
            } else {
                path.clone()
            }
        })
        .collect()
}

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

fn score(a: &Block, b: &Block, common: f32, identical_text: bool) -> f32 {
    if std::mem::discriminant(&a.what) != std::mem::discriminant(&b.what) {
        return 0.;
    }
    match (&a.what, &b.what) {
        (What::Text(x), What::Text(y)) if !identical_text => {
            if matches!(x.level, Level::Heading(_)) != matches!(y.level, Level::Heading(_)) {
                return 0.;
            }
            if a.containers != b.containers || a.markers.is_empty() != b.markers.is_empty() {
                return common * 0.65;
            }
        }
        (What::Table { rows: x, .. }, What::Table { rows: y, .. }) => {
            if let (Some(a), Some(b)) = (x.first(), y.first())
                && !a.is_empty()
                && a.iter().any(|c| !c.text.is_empty())
                && a.iter().map(|c| &c.text).eq(b.iter().map(|c| &c.text))
            {
                return common.max(12.);
            }
        }
        _ => {}
    }
    common
}

/// A soft break within a paragraph and the space between two pieces compare
/// alike. Keep punctuation, emphasis, links, hard breaks and inline code intact.
fn same_prose(single: &Block, parts: &[Block]) -> bool {
    let body = |b: &Block| {
        b.markers.is_empty() && b.containers == single.containers && matches!(&b.what, What::Text(f) if f.level == Level::Body && !f.text.is_empty())
    };
    if !body(single) || !parts.iter().all(body) || single.containers.iter().any(|c| matches!(c, Container::List { .. })) {
        return false;
    }
    let What::Text(whole) = &single.what else { return false };
    let mut rest = whole.text.as_str();
    for (i, block) in parts.iter().enumerate() {
        let What::Text(f) = &block.what else { return false };
        if i > 0 {
            let Some(next) = rest.strip_prefix(' ') else { return false };
            rest = next;
        }
        let Some(next) = rest.strip_prefix(&f.text) else { return false };
        rest = next;
    }
    if !rest.is_empty() {
        return false;
    }
    fn words(f: &Flow) -> impl Iterator<Item = (&str, Ink, Option<&SharedString>)> {
        f.tokens().into_iter().filter(|t| t.text != " " || t.ink.code).map(|t| (t.text, t.ink, t.to))
    }
    words(whole).eq(parts.iter().flat_map(|b| b.flows()).flat_map(words))
}

/// Check both directions after matching, so edited text cannot consume the
/// next real match. At most four successive paragraphs may form one.
fn boundary(a: &[Block], b: &[Block], steps: &[Step]) -> Option<(usize, Range<usize>, Range<usize>)> {
    if steps.len() < 2 || !steps.iter().take(5).any(|s| s.0.is_some()) || !steps.iter().take(5).any(|s| s.1.is_some()) {
        return None;
    }
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for (ix, &(x, y)) in steps.iter().take(5).enumerate() {
        old.extend(x);
        new.extend(y);
        if old.len().min(new.len()) > 1 {
            break;
        }
        if old.len().min(new.len()) != 1 || old.len().max(new.len()) < 2 {
            continue;
        }
        let (o, n) = (old[0]..old[0] + old.len(), new[0]..new[0] + new.len());
        let (single, many) = if old.len() == 1 { (&a[o.start], &b[n.clone()]) } else { (&b[n.start], &a[o.clone()]) };
        if same_prose(single, many) {
            return Some((ix + 1, o, n));
        }
    }
    None
}

pub(super) fn compare(a: &[Block], b: &[Block], context: &HashMap<u32, u32>) -> Vec<Passage> {
    let (sa, sb) = (sections(a), sections(b));
    let key = |b: &Block| (form(b), texts(b), inks(b));
    let (ka, kb) = (a.iter().map(key).collect::<Vec<_>>(), b.iter().map(key).collect::<Vec<_>>());
    // Distinguish repeated boilerplate by section or a Git context line.
    let mut counts = HashMap::new();
    for (side, keys) in [&ka, &kb].into_iter().enumerate() {
        for key in keys {
            counts.entry(key).or_insert([0usize; 2])[side] += 1;
        }
    }
    let inverse: HashMap<_, _> = context.iter().map(|(&o, &n)| (n, o)).collect();
    let repeated = |k| counts.get(k).is_some_and(|c| c[0] > 1 || c[1] > 1);
    let oa = ka
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let line = context.get(&a[i].lines.0).copied();
            (k, (repeated(k) && line.is_none()).then_some(&sa[i]), repeated(k).then_some(line).flatten())
        })
        .collect::<Vec<_>>();
    let nb = kb
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let no = b[i].lines.0;
            let line = inverse.contains_key(&no).then_some(no);
            (k, (repeated(k) && line.is_none()).then_some(&sb[i]), repeated(k).then_some(line).flatten())
        })
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    let mut put = |i: Option<usize>, j: Option<usize>, boundary: Option<Boundary>| {
        let (x, y) = (i.map(|i| &a[i]), j.map(|j| &b[j]));
        let (old, new) = (x.map_or((0, 0), |b| b.lines), y.map_or((0, 0), |b| b.lines));
        let shown = match (x, y) {
            (Some(x), Some(y)) => versions(x, y).unwrap_or_else(|| Shown::Same { old: (x != y).then(|| Box::new(x.clone())), new: y.clone() }),
            (Some(x), None) => Shown::Removed(x.clone()),
            (None, Some(y)) => Shown::Added(y.clone()),
            (None, None) => return,
        };
        let renumbered = x.zip(y).is_some_and(|(x, y)| x.markers.iter().map(|m| &m.1).ne(y.markers.iter().map(|m| &m.1)));
        out.push(Passage { old, new, shown, renumbered, boundary });
    };
    let (mut i, mut j) = (0, 0);
    for (o, n) in differences(&oa, &nb).into_iter().chain([(a.len()..a.len(), b.len()..b.len())]) {
        (i..o.start).zip(j..n.start).for_each(|(i, j)| put(Some(i), Some(j), None));
        let left: Vec<_> = ka[o.clone()].iter().map(|key| key.1.as_str()).collect();
        let right: Vec<_> = kb[n.clone()].iter().map(|key| key.1.as_str()).collect();
        let pairs = paired_by(&left, &right, |x, y, common| {
            let (i, j) = (o.start + x, n.start + y);
            let preference = if context.get(&a[i].lines.0) == Some(&b[j].lines.0) {
                1.5
            } else if sa[i] == sb[j] {
                1.15
            } else {
                1.
            };
            score(&a[i], &b[j], common, left[x] == right[y]) * preference
        });
        let mut steps = Vec::new();
        super::document::between(pairs, o.clone(), n.clone(), &mut steps);
        let mut rest = steps.as_slice();
        while let Some(&(x, y)) = rest.first() {
            if let Some((count, old, new)) = boundary(a, b, rest)
                && !repeated(if old.len() == 1 { &ka[old.start] } else { &kb[new.start] })
            {
                let edit = Some(Boundary { first: old.start, split: old.len() == 1 });
                old.for_each(|i| put(Some(i), None, edit));
                new.for_each(|j| put(None, Some(j), edit));
                rest = &rest[count..];
            } else {
                put(x, y, None);
                rest = &rest[1..];
            }
        }
        (i, j) = (o.end, n.end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::document::{compare, read};
    use super::*;

    #[test]
    fn list_width_never_changes_the_previous_items() {
        for last in [9, 99] {
            let old = (1..=last).map(|i| format!("{i}. Item {i}\n")).collect::<String>();
            let new = format!("{old}{}. New item\n", last + 1);
            let result = compare(&read(&old), &read(&new));
            assert_eq!(result.iter().filter(|p| p.is_change()).count(), 1);
            assert!(matches!(result.last().unwrap().shown, Shown::Added(_)));
        }
        let items = compare(&read("- outer\n- inner\n"), &read("- outer\n  - inner\n"));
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
            let p = compare(&read(old), &read(new));
            assert!(matches!(p.as_slice(), [Passage { shown: Shown::Changed { one: None, .. }, .. }]), "{old}");
        }
    }

    #[test]
    fn only_a_break_changed_in_either_direction() {
        let single = read("The first sentence. A [link](file.md) follows.");
        let two = read("The first sentence.\n\nA [link](file.md) follows.");
        for (a, b, split) in [(&single, &two, true), (&two, &single, false)] {
            let p = compare(a, b);
            assert_eq!(p.len(), 3);
            assert!(p.iter().all(|p| p.boundary.is_some_and(|e| e.split == split)));
        }
        for other in ["The first sentence.\n\nA [link](else.md) follows.", "The first sentence.\n\nA [link](file.md) **follows**."] {
            assert!(compare(&single, &read(other)).iter().all(|p| p.boundary.is_none()));
        }
    }

    #[test]
    fn repeated_text_stays_with_its_section_and_context() {
        let a = read("## Cats\n\nDetails here\n\n## Dogs\n\nDetails here");
        let b = read("## Dogs\n\nDetails here");
        let p = super::compare(&a, &b, &HashMap::from([(7, 3)]));
        assert_eq!(p.last().unwrap().old, (7, 7));
        let repeated = read("## Options\n\nFirst\n\n## Options\n\nSecond");
        let kept = super::compare(&repeated, &read("## Options\n\nSecond"), &HashMap::from([(5, 1), (7, 3)]));
        assert_eq!(kept.iter().find(|p| p.new.0 == 1).unwrap().old, (5, 5));
        let moved = read("## Dogs\n\nDetails here\n\n## Cats\n\nDetails here");
        let changes = compare(&a, &moved);
        for (old, which) in [(true, &a), (false, &moved)] {
            let lines: Vec<_> = changes.iter().map(|p| if old { p.old } else { p.new }).filter(|p| p.0 > 0).collect();
            assert_eq!(lines, which.iter().map(|b| b.lines).collect::<Vec<_>>());
        }
    }

    #[test]
    fn repeated_keys_alone_do_not_make_two_table_rows_correspond() {
        let table = |v: &str| read(&format!("|Key|Value|\n|---|---|\n|repeated key|{v}|\n|repeated key|last|"));
        let changes = compare(&table("apple"), &table("pear"));
        let Shown::Changed { rows, .. } = &changes[0].shown else { panic!("table edit") };
        assert_eq!(rows, &[(0, 0), (2, 2)]);
    }

    #[test]
    fn table_headers_survive_a_wholly_rewritten_value() {
        let table = |v: &str| read(&format!("|Key|Value|\n|---|---|\n|retry|{v}|"));
        let p = compare(&table("old maximum number of allowed attempts"), &table("now defined by the driver options"));
        assert!(matches!(p[0].shown, Shown::Changed { one: Some(_), .. }));
    }
}

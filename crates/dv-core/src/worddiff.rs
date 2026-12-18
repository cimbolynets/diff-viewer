//! Intra-line change ranges for paired removed/added lines.

use crate::model::{Diff, LineKind};

/// No emphasis.
pub const NONE: [u32; 2] = [0, 0];

/// For every line in `diff.lines`, the byte range (relative to the line text) that
/// changed against its paired line, or `NONE`. Removed and added runs inside a hunk
/// are paired line by line, as GitHub does.
pub fn emphasis(diff: &Diff) -> Vec<[u32; 2]> {
    let mut out = vec![NONE; diff.lines.len()];
    for file in &diff.files {
        for hunk in &file.hunks {
            let (s, e) = (hunk.lines.start as usize, hunk.lines.end as usize);
            let mut i = s;
            while i < e {
                if diff.lines[i].kind != LineKind::Removed {
                    i += 1;
                    continue;
                }
                let del_start = i;
                while i < e && matches!(diff.lines[i].kind, LineKind::Removed | LineKind::NoNewline) {
                    i += 1;
                }
                let add_start = i;
                while i < e && matches!(diff.lines[i].kind, LineKind::Added | LineKind::NoNewline) {
                    i += 1;
                }
                let dels: Vec<usize> = (del_start..add_start).filter(|&k| diff.lines[k].kind == LineKind::Removed).collect();
                let adds: Vec<usize> = (add_start..i).filter(|&k| diff.lines[k].kind == LineKind::Added).collect();
                for (&d, &a) in dels.iter().zip(adds.iter()) {
                    if let Some((rd, ra)) = changed_ranges(diff.line_text(&diff.lines[d]), diff.line_text(&diff.lines[a])) {
                        out[d] = rd;
                        out[a] = ra;
                    }
                }
            }
        }
    }
    out
}

/// Common-prefix/suffix trim at char boundaries. Returns `None` when the lines are
/// equal or when most of both lines changed (emphasis would just be noise).
pub fn changed_ranges(a: &str, b: &str) -> Option<([u32; 2], [u32; 2])> {
    if a == b {
        return None;
    }
    let prefix = a
        .char_indices()
        .zip(b.chars())
        .find(|((_, ca), cb)| ca != cb)
        .map(|((i, _), _)| i)
        .unwrap_or(a.len().min(b.len()));
    let prefix = floor_boundary(b, floor_boundary(a, prefix));
    let (ra, rb) = (&a[prefix..], &b[prefix..]);
    let suffix = ra
        .chars()
        .rev()
        .zip(rb.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    // Snap to word boundaries so `qty` → `quantity` highlights whole words, not `uanti`.
    let prefix = a[..prefix]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map(|(i, _)| i)
        .unwrap_or(prefix);
    let common_suffix = &a[a.len() - suffix..];
    let grow: usize = common_suffix.chars().take_while(|c| is_word(*c)).map(char::len_utf8).sum();
    let ea = a.len() - suffix + grow;
    let eb = b.len() - suffix + grow;
    let (la, lb) = (ea - prefix, eb - prefix);
    // Mostly rewritten: skip.
    if la * 10 > a.len().max(1) * 7 && lb * 10 > b.len().max(1) * 7 {
        return None;
    }
    Some(([prefix as u32, ea as u32], [prefix as u32, eb as u32]))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_common_prefix_and_suffix() {
        assert_eq!(
            changed_ranges("let total = price * qty;", "let total = price * quantity;"),
            Some(([20, 23], [20, 28]))
        );
    }

    #[test]
    fn multibyte_safe() {
        let r = changed_ranges("café au lait", "cafè au lait").unwrap();
        assert_eq!(r, ([0, 5], [0, 5]));
        assert_eq!(changed_ranges("x = a + b", "x = a - b"), Some(([6, 7], [6, 7])));
    }

    #[test]
    fn rewritten_lines_get_no_emphasis() {
        assert_eq!(changed_ranges("abcdefgh", "zyxwvuts"), None);
        assert_eq!(changed_ranges("same", "same"), None);
    }

    #[test]
    fn pairs_runs_inside_hunks() {
        let d = crate::parse::parse(b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@\n keep\n-let x = 1;\n-let y = 2;\n+let x = 10;\n+let y = 20;\n").unwrap();
        let e = emphasis(&d);
        assert_eq!(e[0], NONE);
        assert_eq!(e[1], [8, 9]);
        assert_eq!(e[3], [8, 10]);
    }
}

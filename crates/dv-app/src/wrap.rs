//! Soft wrapping of diff lines at a column. Layout (how many rows a line takes) and
//! rendering (where each of its rows starts) use the same breaks, so they always agree.

/// Byte offsets in `text` (tabs already expanded) where each row after the first starts,
/// wrapping at `cols` characters: after a space or punctuation when there is one in the
/// row's second half, else exactly at `cols`.
pub fn breaks(text: &str, cols: usize) -> Vec<usize> {
    let cols = cols.max(1);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while chars.len() - start > cols {
        let limit = start + cols;
        let earliest = start + cols / 2 + 1;
        let cut = (earliest..=limit).rev().find(|&i| breaks_after(chars[i - 1].1)).unwrap_or(limit);
        out.push(chars[cut].0);
        start = cut;
    }
    out
}

const fn breaks_after(c: char) -> bool {
    c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '{' | '}' | '[' | ']' | '/' | '.' | '-' | ':' | '=' | '&' | '|' | '>' | '+')
}

/// How many rows `text` (tabs not expanded) takes at `cols` columns.
pub fn rows(text: &str, cols: usize) -> usize {
    let cols = cols.max(1);
    // Bytes never undercount characters: most lines are settled without looking further.
    if text.len() <= cols && !text.contains('\t') {
        return 1;
    }
    if columns(text) <= cols {
        return 1;
    }
    long_rows(text, cols)
}

/// [`rows`] of a text already known to be wider than `cols`.
pub fn long_rows(text: &str, cols: usize) -> usize {
    let cols = cols.max(1);
    if text.contains('\t') {
        count_rows(&crate::diff_pane::expand_tabs(text).0, cols)
    } else {
        count_rows(text, cols)
    }
}

/// `breaks(text, cols).len() + 1` in one pass without allocating (layout runs it on every
/// long line whenever the width changes).
fn count_rows(text: &str, cols: usize) -> usize {
    // Most code is ASCII: classify bytes by table instead of decoding characters.
    if text.is_ascii() {
        count_rows_by(text.bytes().map(|b| ASCII_BREAKS[b as usize]), cols)
    } else {
        count_rows_by(text.chars().map(breaks_after), cols)
    }
}

/// The row count for a text given, per character, whether a row may end after it.
fn count_rows_by(after: impl Iterator<Item = bool>, cols: usize) -> usize {
    let (mut rows, mut start, mut opp) = (1, 0, 0);
    for (k, can_break) in after.enumerate() {
        if k == start + cols {
            // Character `k` doesn't fit: cut at the last opportunity in the row's second half.
            start = if opp > start + cols / 2 { opp } else { k };
            rows += 1;
        }
        if can_break {
            opp = k + 1;
        }
    }
    rows
}

/// [`breaks_after`] for every ASCII byte.
const ASCII_BREAKS: [bool; 256] = {
    let mut t = [false; 256];
    let mut b = 0;
    while b < 128 {
        t[b] = breaks_after(b as u8 as char);
        b += 1;
    }
    t
};

/// Columns `text` takes with tabs expanded (the width a line needs unwrapped).
pub fn columns(text: &str) -> usize {
    text.chars().map(|c| if c == '\t' { crate::diff_pane::TAB_WIDTH } else { 1 }).sum()
}

/// Splits runs covering a whole text into the runs of each row starting at `cuts`.
pub fn split_runs<T: Clone>(runs: &[(usize, T)], cuts: &[usize]) -> Vec<Vec<(usize, T)>> {
    let mut out = vec![Vec::new()];
    let mut cuts = cuts.iter().copied().peekable();
    let mut at = 0;
    for (len, v) in runs {
        let (mut left, end) = (*len, at + len);
        while let Some(&cut) = cuts.peek()
            && cut < end
        {
            if cut > at {
                out.last_mut().unwrap().push((cut - at, v.clone()));
                left -= cut - at;
                at = cut;
            }
            out.push(Vec::new());
            cuts.next();
        }
        if left > 0 {
            out.last_mut().unwrap().push((left, v.clone()));
        }
        at = end;
    }
    // Cuts at or past the end still start (empty) rows, so the count matches `breaks`.
    out.extend(cuts.map(|_| Vec::new()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, cols: usize) -> Vec<&str> {
        let b = breaks(text, cols);
        let mut out = Vec::new();
        let mut start = 0;
        for &e in &b {
            out.push(&text[start..e]);
            start = e;
        }
        out.push(&text[start..]);
        out
    }

    #[test]
    fn short_lines_stay_whole() {
        assert!(breaks("let x = 1;", 20).is_empty());
        assert!(breaks("", 20).is_empty());
        assert!(breaks("exactly ten", 11).is_empty());
        assert_eq!(rows("let x = 1;", 20), 1);
        assert_eq!(rows("", 3), 1);
    }

    #[test]
    fn breaks_after_spaces_or_punctuation_in_the_second_half() {
        assert_eq!(wrapped("let value = compute(a, b);", 12), ["let value = ", "compute(a, ", "b);"]);
        assert_eq!(wrapped("foo.bar.baz.qux", 8), ["foo.bar.", "baz.qux"]);
        // No opportunity in the second half: cut at the column.
        assert_eq!(wrapped("abcdefghijklmnop", 5), ["abcde", "fghij", "klmno", "p"]);
        assert_eq!(wrapped("a bcdefghijkl", 6), ["a bcde", "fghijk", "l"], "a break this early would leave a short row");
    }

    #[test]
    fn rows_count_characters_and_expanded_tabs() {
        assert_eq!(rows("ééééé", 2), 3, "characters, not bytes");
        assert_eq!(wrapped("ééééé", 2), ["éé", "éé", "é"]);
        assert_eq!(rows("\tx", 4), 2, "a tab takes four columns");
        assert_eq!(columns("\tx"), 5);
        assert_eq!(columns("héllo"), 5);
        // rows() agrees with breaks() on the expanded text.
        let text = "fn main() { println!(\"{}\", some_long_identifier_name + another_one); }";
        for cols in 4..40 {
            assert_eq!(rows(text, cols), breaks(text, cols).len() + 1, "cols {cols}");
        }
        assert_eq!(rows("abc", 0), 3, "zero columns acts as one");
    }

    #[test]
    fn counting_agrees_with_breaking() {
        let texts = [
            "let value = compute(a, b);",
            "abcdefghijklmnop",
            "a bcdefghijkl",
            "fn main() { println!(\"{}\", some_long_identifier_name + another_one); }",
            "x.y.z.w,  a  b    c(d)[e]{f}/g-h:i=j&k|l>m+n",
            "ééé ééé ééééé é",
        ];
        for t in texts {
            for cols in 1..60 {
                assert_eq!(count_rows(t, cols), breaks(t, cols).len() + 1, "{t:?} at {cols}");
            }
        }
    }

    #[test]
    fn runs_split_at_row_starts() {
        // "aaabbbbcc" as runs a(3) b(4) c(2), rows starting at 0, 4, 7.
        let runs = [(3, 'a'), (4, 'b'), (2, 'c')];
        let rows = split_runs(&runs, &[4, 7]);
        assert_eq!(rows, vec![vec![(3, 'a'), (1, 'b')], vec![(3, 'b')], vec![(2, 'c')]]);
        assert_eq!(split_runs(&runs, &[]), vec![runs.to_vec()]);
        assert_eq!(split_runs(&runs, &[3]), vec![vec![(3, 'a')], vec![(4, 'b'), (2, 'c')]]);
    }
}

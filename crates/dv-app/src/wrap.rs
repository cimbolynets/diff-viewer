//! Soft wrapping of diff lines at a column. Layout (how many rows a line takes) and
//! rendering (where each of its rows starts) use the same breaks, so they always agree.

use unicode_width::UnicodeWidthChar;

/// Byte offsets in `text` (tabs already expanded) where each row after the first starts,
/// wrapping at `cols` columns: after a space or punctuation when there is one in the
/// row's second half, else exactly at `cols`. Those rows are [`hang`] columns in. Of the line's
/// own indentation see [`starts_under`].
pub fn breaks(text: &str, cols: usize) -> Vec<usize> {
    let mut out = Vec::new();
    cut(text, cols.max(1), |at| out.push(at));
    out
}

/// Columns from the left where the rows of `text` after the first start: under its own first
/// character, at most half of `cols` in.
pub fn hang(text: &str, cols: usize) -> usize {
    text.chars().take_while(|c| c.is_whitespace()).map(char_cols).sum::<usize>().min(cols / 2)
}

/// The bytes `text` is indented by, and whether its code starts in the row under that: only if its
/// first word is whole there.
fn starts_under(text: &str, cols: usize) -> (usize, bool) {
    let indent = text.len() - text.trim_start().len();
    let room = cols - hang(text, cols);
    let mut first = 0;
    for c in text[indent..].chars() {
        first += char_cols(c);
        if first > room || breaks_after(c) {
            break;
        }
    }
    (indent, first <= room)
}

/// Columns `c` is drawn in: none for an accent on its own, two for wide ones (Chinese, emoji).
pub fn char_cols(c: char) -> usize {
    match c {
        '\t' => crate::diff_pane::TAB_WIDTH,
        c if c.is_ascii() || crate::diff_pane::shown_as(c).is_some() => 1,
        c => c.width().unwrap_or(1),
    }
}

/// Calls `row` with where each row of `text` after the first starts.
fn cut(text: &str, cols: usize, mut row: impl FnMut(usize)) {
    // In columns: where the row starts, how many it has, and where it may end (and the offset
    // of that).
    let (mut start, mut at, mut room) = (0, 0, cols);
    let mut end = (0, 0);
    let mut after_end = false;
    let (indent, under) = starts_under(text, cols);
    for (offset, c) in text.char_indices() {
        let w = char_cols(c);
        if std::mem::take(&mut after_end) && (under || offset > indent) {
            end = (at, offset);
        }
        if at + w > start + room && at > start && offset >= indent {
            // It doesn't fit: cut at the last opportunity in the row's second half.
            let (next, from) = if end.0 > start + room / 2 { end } else { (at, offset) };
            start = next;
            room = cols - hang(text, cols);
            row(from);
        }
        at += w;
        after_end = breaks_after(c);
    }
}

const fn breaks_after(c: char) -> bool {
    c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '{' | '}' | '[' | ']' | '/' | '.' | '-' | ':' | '=' | '&' | '|' | '>' | '+')
}

/// How many rows `text` (tabs not expanded), which is wider than `cols`, takes at `cols` columns.
pub fn long_rows(text: &str, cols: usize) -> usize {
    let cols = cols.max(1);
    if text.contains('\t') {
        count_rows(&crate::diff_pane::expand_tabs(text).0, cols)
    } else {
        count_rows(text, cols)
    }
}

/// `breaks(text, cols).len() + 1` without allocating (layout runs it on every long line
/// whenever the width changes).
fn count_rows(text: &str, cols: usize) -> usize {
    let mut rows = 1;
    // Most code is ASCII: classify bytes by table instead of decoding characters.
    if text.is_ascii() {
        let (mut start, mut end, mut room) = (0, 0, cols);
        let (indent, under) = starts_under(text, cols);
        for (k, b) in text.bytes().enumerate() {
            if k >= start + room && k >= indent {
                start = if end > start + room / 2 { end } else { k };
                room = cols - hang(text, cols);
                rows += 1;
            }
            if ASCII_BREAKS[b as usize] && (under || k >= indent) {
                end = k + 1;
            }
        }
    } else {
        cut(text, cols, |_| rows += 1);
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
    // Every line of a diff is measured, and most are ASCII.
    if text.is_ascii() {
        return text.len() + text.bytes().filter(|&b| b == b'\t').count() * (crate::diff_pane::TAB_WIDTH - 1);
    }
    text.chars().map(char_cols).sum()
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

    fn rows(text: &str, cols: usize) -> usize {
        if columns(text) <= cols.max(1) { 1 } else { long_rows(text, cols) }
    }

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
    fn rows_after_the_first_have_the_lines_indentation() {
        let line = "    call(first, second, third)";
        assert_eq!(hang(line, 20), 4);
        assert_eq!(wrapped(line, 20), ["    call(first, ", "second, third)"]);
        assert_eq!(wrapped(line, 16), ["    call(first, ", "second, ", "third)"], "12 columns of 16");
        assert_eq!(hang("                deep", 20), 10, "half the row stays");
        assert_eq!(hang("\tx", 20), 4);
    }

    /// The first row isn't left empty beside its number, unless that keeps a word whole.
    #[test]
    fn a_deeply_indented_line_starts_in_its_first_row() {
        let deep = |n: usize, code: &str| " ".repeat(n) + code;
        let line = deep(16, "reconciliation_report(a, b)");
        assert_eq!(wrapped(&line, 28), [&deep(16, "reconciliati"), "on_report(a, ", "b)"]);
        let line = deep(24, "return x;");
        assert_eq!(wrapped(&line, 28), [&deep(24, ""), "return x;"]);
        // Indented by more than there is: under it, from half the row on.
        let line = deep(40, "value");
        assert_eq!(wrapped(&line, 28), [&deep(40, ""), "value"]);
        assert_eq!(rows(&deep(60, ""), 28), 1, "nothing to see in more rows");
    }

    #[test]
    fn rows_count_characters_and_expanded_tabs() {
        assert_eq!(rows("ééééé", 2), 3, "characters, not bytes");
        assert_eq!(wrapped("ééééé", 2), ["éé", "éé", "é"]);
        assert_eq!(rows("\tx", 4), 2, "a tab takes four columns");
        assert_eq!(columns("\tx"), 5);
        assert_eq!(columns("héllo"), 5);
        let ascii: String = (0..128u8).map(char::from).collect();
        assert_eq!(columns(&ascii), ascii.chars().map(char_cols).sum::<usize>());
        // rows() agrees with breaks() on the expanded text.
        let text = "fn main() { println!(\"{}\", some_long_identifier_name + another_one); }";
        for cols in 4..40 {
            assert_eq!(rows(text, cols), breaks(text, cols).len() + 1, "cols {cols}");
        }
        assert_eq!(rows("abc", 0), 3, "zero columns acts as one");
    }

    #[test]
    fn characters_take_the_room_they_are_drawn_in() {
        // Accents on their own add nothing; wide ones take two columns.
        assert_eq!(columns("e\u{301}e\u{301} ABC"), 6);
        assert_eq!(columns("漢字 ab"), 7);
        assert_eq!(columns("🙂!"), 3);
        assert_eq!(columns("a\u{200b}b"), 3, "drawn as a mark");
        assert_eq!(wrapped("漢字漢字漢", 4), ["漢字", "漢字", "漢"]);
        assert_eq!(wrapped("e\u{301}e\u{301}e\u{301}", 2), ["e\u{301}e\u{301}", "e\u{301}"]);
        for t in ["漢字漢字, 漢字 漢字漢字漢字", "e\u{301}e\u{301} x 🙂🙂🙂 abc(🙂)", "a漢b字c漢d字"] {
            for cols in 2..40 {
                assert_eq!(rows(t, cols), breaks(t, cols).len() + 1, "{t:?} at {cols}");
            }
        }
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
            "        indented(like, this, one, over_and_over)",
            "    ééé(ééé, ééééé) é",
            "                                        ",
            "                reconciliation_report(a, b)",
            "                        return value;",
            "\u{3000}\u{3000}\u{3000}\u{3000}\u{3000}ééé_ééé_ééé(é)",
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

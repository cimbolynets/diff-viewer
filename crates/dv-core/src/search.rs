//! Text search across the patch's lines, folded files included. Context revealed with
//! [`DiffDocument::reveal_context`] is only searched by [`search_file`]: the others look at
//! the lines in a file's `line_range()`, and revealed lines are appended after all of them.

use crate::doc::DiffDocument;
use crate::model::{Diff, LineKind};
use rayon::prelude::*;
pub use regex::Regex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub regex: bool,
    pub added: bool,
    pub removed: bool,
    pub context: bool,
    /// Matches to stop at: one character can be everywhere.
    pub limit: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        SearchOptions { case_sensitive: false, regex: false, added: true, removed: true, context: true, limit: usize::MAX }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    /// Diff line index (into `Diff::lines`).
    pub line: u32,
    /// Byte range within the line text.
    pub start: u32,
    pub end: u32,
}

/// Matches of one file: `matches[start..start + count]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMatches {
    pub file: u32,
    pub start: u32,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResult {
    /// In display order: by the document's file order, then line, then position.
    pub matches: Vec<Match>,
    /// Files with matches, in display order.
    pub files: Vec<FileMatches>,
    /// There are more than [`SearchOptions::limit`]: these are the first.
    pub more: bool,
    /// `matches` sorted by line, for per-line lookups while rendering.
    by_line: Vec<Match>,
}

impl SearchResult {
    /// What was found some other way: each file's matches, in display order.
    pub fn of(per_file: Vec<(u32, Vec<Match>)>) -> SearchResult {
        result_of(per_file, usize::MAX)
    }

    pub fn for_line(&self, line: u32) -> &[Match] {
        self.in_lines(line..line + 1)
    }

    pub fn in_lines(&self, lines: std::ops::Range<u32>) -> &[Match] {
        let s = self.by_line.partition_point(|m| m.line < lines.start);
        let e = s + self.by_line[s..].partition_point(|m| m.line < lines.end);
        &self.by_line[s..e]
    }

    /// The file entry containing match `ix`.
    pub fn file_of(&self, ix: usize) -> FileMatches {
        self.files[self.files.partition_point(|f| (f.start + f.count) as usize <= ix)]
    }
}

/// Finds `query` (literal or regex) in the patch's lines of every file.
pub fn search(doc: &DiffDocument, query: &str, opts: SearchOptions) -> Result<SearchResult, regex::Error> {
    Ok(match matcher(query, opts)? {
        Some(re) => search_diff(&doc.diff, &doc.order, &re, opts, || true),
        None => SearchResult::default(),
    })
}

/// The regex a query searches with; `None` for an empty query.
pub fn matcher(query: &str, opts: SearchOptions) -> Result<Option<regex::Regex>, regex::Error> {
    if query.is_empty() {
        return Ok(None);
    }
    let pattern = if opts.regex { query.to_owned() } else { regex::escape(query) };
    regex::RegexBuilder::new(&pattern).case_insensitive(!opts.case_sensitive).build().map(Some)
}

/// The query that finds `text` as it is.
pub fn literal(text: &str, opts: SearchOptions) -> String {
    if opts.regex { regex::escape(text) } else { text.to_owned() }
}

/// [`search`] on a parsed diff without building a document: `order` is the files' display
/// order (`FileTree::file_order`), as in [`DiffDocument::order`].
///
/// Only what is found while the search is `wanted` is in the result: a regex can look through the
/// rest of a long line from each place in it, which takes seconds.
pub fn search_diff(diff: &Diff, order: &[u32], re: &regex::Regex, opts: SearchOptions, wanted: impl Fn() -> bool + Sync) -> SearchResult {
    let lines = |fi: u32| diff.files.get(fi as usize).map_or(0..0, |f| f.line_range());
    let mut per_file: Vec<(u32, Vec<Match>)> = Vec::new();
    let mut found = 0;
    // Some files first, then twice as many each time: what is everywhere ends soon, and what is
    // nowhere isn't held up.
    let (mut rest, mut some) = (order, FIRST_FILES);
    while !rest.is_empty() && found <= opts.limit && wanted() {
        let (files, after) = rest.split_at(some.min(rest.len()));
        (rest, some) = (after, some * 2);
        // With nothing left of the limit, files are still searched at once, for whether there is more.
        let (max, held) = (opts.limit - found, Held::new(opts.limit.saturating_mul(BATCH_HOLDS).max(HELD_STEP)));
        // A literal is looked for in a file's text at once, then in the lines that have it.
        let search = |&fi: &u32| match opts.regex {
            true => (fi, matches_in(diff, lines(fi), None, re, opts, max, Some(&held), &wanted)),
            false => (fi, matches_in(diff, lines_with(diff, lines(fi), re).into_iter(), None, re, opts, max, Some(&held), &wanted)),
        };
        // A few small files are searched here: handing them out costs more (a commit, say). A
        // regex can look along the rest of a line from each place in it: less of its text is.
        let bytes = if opts.regex { SERIAL_REGEX_BYTES } else { SERIAL_BYTES };
        let small = files.len() <= SERIAL_FILES
            && files.iter().map(|&fi| lines(fi).len()).sum::<usize>() <= SERIAL_LINES
            && files.iter().map(|&fi| text_len(diff, fi)).sum::<usize>() <= bytes;
        let first: Vec<(u32, Found)> = if small { files.iter().map(search).collect() } else { files.par_iter().map(search).collect() };
        for (fi, Found { mut matches, cut }) in first {
            if found > opts.limit {
                break;
            }
            // One cut short goes on from its last match, as far as the limit goes.
            if cut && matches.len() <= opts.limit - found {
                let last = matches.last().copied();
                let from = last.map_or(lines(fi), |l| l.line..lines(fi).end);
                matches.extend(matches_in(diff, from, last, re, opts, opts.limit - found - matches.len(), None, &wanted).matches);
            }
            found += matches.len();
            if !matches.is_empty() {
                per_file.push((fi, matches));
            }
        }
    }
    result_of(per_file, opts.limit)
}

/// The lines of `range`, a file's, a literal `re` is in: those a search of the file's text at
/// once finds it in, as each line alone would. A literal can't go on past a line's end, and a
/// line a match only touches (one from its marker, say) is looked in again.
fn lines_with(diff: &Diff, range: std::ops::Range<u32>, re: &regex::Regex) -> Vec<u32> {
    let mut out = Vec::new();
    if range.is_empty() {
        return out;
    }
    let from = diff.lines[range.start as usize].text.start;
    let to = diff.lines[range.end as usize - 1].text.end;
    let mut at = range.start;
    for m in re.find_iter(&diff.text[from as usize..to as usize]) {
        let (start, end) = (from + m.start() as u32, from + m.end() as u32);
        while at < range.end && diff.lines[at as usize].text.end <= start {
            at += 1;
        }
        let mut li = at;
        while li < range.end && diff.lines[li as usize].text.start < end {
            if out.last() != Some(&li) {
                out.push(li);
            }
            li += 1;
        }
    }
    out
}

/// Files searched before looking at how much was found.
const FIRST_FILES: usize = 128;

/// At most this many files, with at most this many lines and this much text (for a regex, less),
/// are searched on the calling thread.
const SERIAL_FILES: usize = 16;
const SERIAL_LINES: usize = 4096;
const SERIAL_BYTES: usize = 64 << 10;
const SERIAL_REGEX_BYTES: usize = 4 << 10;

/// The bytes of text the lines of file `fi` take up.
fn text_len(diff: &Diff, fi: u32) -> usize {
    let r = diff.files.get(fi as usize).map_or(0..0, |f| f.line_range());
    if r.is_empty() {
        return 0;
    }
    (diff.lines[r.end as usize - 1].text.end - diff.lines[r.start as usize].text.start) as usize
}

/// How many times the limit a batch of files holds at most; past it, a file is cut short.
const BATCH_HOLDS: usize = 4;

/// Matches a file takes from its batch's [`Held`] at a time.
const HELD_STEP: usize = 256;

/// How many matches a batch of files holds, against how many it may.
struct Held {
    taken: AtomicUsize,
    most: usize,
}

impl Held {
    fn new(most: usize) -> Held {
        Held { taken: AtomicUsize::new(0), most }
    }

    fn full(&self) -> bool {
        self.taken.load(Relaxed) >= self.most
    }

    /// Takes `n` more; whether that is past what may be held.
    fn take(&self, n: usize) -> bool {
        n > 0 && self.taken.fetch_add(n, Relaxed) + n > self.most
    }
}

/// What [`matches_in`] found, and whether it was cut short for its batch's sake.
struct Found {
    matches: Vec<Match>,
    cut: bool,
}

/// [`search_diff`] in one file, in `lines` of it: all it has are [`DiffDocument::lines_of`], with
/// the context revealed around its hunks.
pub fn search_file(diff: &Diff, file: usize, lines: impl IntoIterator<Item = u32>, re: &regex::Regex, opts: SearchOptions, wanted: impl Fn() -> bool) -> SearchResult {
    result_of(vec![(file as u32, matches_in(diff, lines.into_iter(), None, re, opts, opts.limit, None, &wanted).matches)], opts.limit)
}

/// The matches in `lines` (after match `after`, which is in its first line), up to one more
/// than `max`, while `wanted`; with `held`, its batch's, cut short once the batch holds all it may.
#[allow(clippy::too_many_arguments)]
fn matches_in(diff: &Diff, lines: impl Iterator<Item = u32>, after: Option<Match>, re: &regex::Regex, opts: SearchOptions, max: usize, held: Option<&Held>, wanted: &impl Fn() -> bool) -> Found {
    if held.is_some_and(Held::full) {
        return Found { matches: Vec::new(), cut: true };
    }
    let (mut out, mut charged) = (Vec::new(), 0);
    'lines: for li in lines {
        let line = &diff.lines[li as usize];
        let searched = match line.kind {
            LineKind::Added => opts.added,
            LineKind::Removed => opts.removed,
            LineKind::Context => opts.context,
            LineKind::NoNewline => false,
        };
        if !searched {
            continue;
        }
        let from = after.filter(|a| a.line == li).map_or(0, |a| a.end as usize);
        if !wanted() {
            break 'lines;
        }
        for m in re.find_iter(diff.line_text(line)) {
            if !wanted() {
                break 'lines;
            }
            if m.start() != m.end() && m.start() >= from {
                out.push(Match { line: li, start: m.start() as u32, end: m.end() as u32 });
                if out.len() > max {
                    break 'lines;
                }
                if out.len() - charged == HELD_STEP {
                    charged = out.len();
                    if held.is_some_and(|h| h.take(HELD_STEP)) {
                        return Found { matches: out, cut: true };
                    }
                }
            }
        }
    }
    // All it holds is charged: also a step ended by the limit.
    if let Some(h) = held {
        h.take(out.len() - charged);
    }
    Found { matches: out, cut: false }
}

fn result_of(per_file: Vec<(u32, Vec<Match>)>, limit: usize) -> SearchResult {
    let more = per_file.iter().map(|(_, m)| m.len()).sum::<usize>() > limit;
    let mut matches = Vec::new();
    let mut files = Vec::new();
    for (fi, mut ms) in per_file {
        ms.truncate(limit - matches.len());
        if !ms.is_empty() {
            files.push(FileMatches { file: fi, start: matches.len() as u32, count: ms.len() as u32 });
            matches.extend(ms);
        }
    }
    let mut by_line = matches.clone();
    by_line.sort_unstable_by_key(|m| (m.line, m.start));
    SearchResult { matches, files, more, by_line }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    // Display order puts `src/b.ts` (a folder entry) before `a.ts`.
    fn doc() -> DiffDocument {
        DiffDocument::new(parse(b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,3 +1,3 @@\n const Format = 1;\n-format(x); format(y);\n+formatted(x);\ndiff --git a/src/b.ts b/src/b.ts\n--- a/src/b.ts\n+++ b/src/b.ts\n@@ -1 +1 @@\n-x\n+FORMAT\n").unwrap())
    }

    #[test]
    fn literal_case_insensitive_in_display_order() {
        let d = doc();
        let r = search(&d, "format", SearchOptions::default()).unwrap();
        assert_eq!(r.matches.len(), 5);
        assert_eq!(r.files, vec![FileMatches { file: 1, start: 0, count: 1 }, FileMatches { file: 0, start: 1, count: 4 }]);
        assert_eq!(r.matches[0], Match { line: 4, start: 0, end: 6 });
        assert_eq!(r.for_line(1), &[Match { line: 1, start: 0, end: 6 }, Match { line: 1, start: 11, end: 17 }]);
        assert!(r.for_line(3).is_empty());
        assert_eq!(r.file_of(0).file, 1);
        assert_eq!(r.file_of(4).file, 0);
    }

    /// A literal looked for in a file's text at once is found as line by line: also where what is
    /// between the lines (a marker, a hunk's header) has it, and where case makes it longer.
    #[test]
    fn a_literal_is_found_as_line_by_line() {
        let patch = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,4 +1,4 @@ fn x_x()\n x x\n-+x +x\n+x+x\n x\n\\ No newline at end of file\n@@ -9 +9 @@ x\n-Kelvin \u{212A}\n+kelvin k\n";
        let d = DiffDocument::new(parse(patch.as_bytes()).unwrap());
        for query in ["x", "+x", " x", "x x", "x\n", "kelvin k", "\u{212A}", "k", "fn", "No newline", "-+", "@@"] {
            for case_sensitive in [false, true] {
                for (added, removed, context) in [(true, true, true), (true, false, false), (false, true, true)] {
                    let opts = SearchOptions { case_sensitive, added, removed, context, ..Default::default() };
                    let by_line = search(&d, &regex::escape(query), SearchOptions { regex: true, ..opts }).unwrap();
                    assert_eq!(search(&d, query, opts).unwrap(), by_line, "{query:?} {case_sensitive} {added} {removed} {context}");
                }
            }
        }
    }

    /// From each place in the line, this regex looks through the rest of it.
    #[test]
    fn a_search_ends_within_a_line_once_it_is_not_wanted() {
        let line = "e".repeat(1 << 20);
        let d = DiffDocument::new(parse(format!("diff --git a/a.js b/a.js\n--- a/a.js\n+++ b/a.js\n@@ -1 +1 @@\n-x\n+{line}\n").as_bytes()).unwrap());
        let opts = SearchOptions { regex: true, ..SearchOptions::default() };
        let re = matcher("e|.*zz", opts).unwrap().unwrap();
        let asked = AtomicUsize::new(0);
        let wanted = || asked.fetch_add(1, Relaxed) < 20;
        assert!(search_diff(&d.diff, &d.order, &re, opts, wanted).matches.len() < 20);
        asked.store(0, Relaxed);
        assert!(search_file(&d.diff, 0, d.lines_of(0), &re, opts, wanted).matches.len() < 20);
    }

    #[test]
    fn a_parsed_diff_searches_like_its_document() {
        let d = doc();
        let opts = SearchOptions::default();
        let re = matcher("format", opts).unwrap().unwrap();
        assert_eq!(search_diff(&d.diff, &d.order, &re, opts, || true), search(&d, "format", opts).unwrap());
        assert!(matcher("", opts).unwrap().is_none());
        assert!(matcher("(", SearchOptions { regex: true, ..opts }).is_err());
    }

    #[test]
    fn a_search_stops_at_its_limit() {
        let d = doc();
        let all = search(&d, "format", SearchOptions::default()).unwrap();
        assert!(!all.more);
        for limit in 1..=5 {
            let r = search(&d, "format", SearchOptions { limit, ..Default::default() }).unwrap();
            assert_eq!((&r.matches[..], r.more), (&all.matches[..limit], limit < 5));
            assert_eq!(r.files.iter().map(|f| f.count as usize).sum::<usize>(), limit);
            assert_eq!(r.file_of(limit - 1), FileMatches { count: r.files.last().unwrap().count, ..all.file_of(limit - 1) });
        }
    }

    #[test]
    fn files_cut_short_go_on_from_their_last_match_as_far_as_the_limit() {
        // 20 files of 1,000 matches each: a batch holding four times the limit, files are cut in
        // a line, at a line's end or in a later line, or before they start, as threads go.
        for shape in [&[1000][..], &[512, 488], &[300, 212, 488]] {
            let body: String = shape.iter().map(|&n| format!("+{}\n", "x".repeat(n))).collect();
            let src: String = (0..20).map(|i| format!("diff --git a/f{i:02} b/f{i:02}\n--- a/f{i:02}\n+++ b/f{i:02}\n@@ -1 +1,{} @@\n-a\n{body}", shape.len())).collect();
            let d = DiffDocument::new(parse(src.as_bytes()).unwrap());
            let all = search(&d, "x", SearchOptions::default()).unwrap();
            assert_eq!(all.matches.len(), 20_000);
            for _ in 0..5 {
                for limit in [64, 255, 256, 257, 300, 511, 512, 513, 999, 1000, 1001, 1500, 4000, 19_999] {
                    let r = search(&d, "x", SearchOptions { limit, ..Default::default() }).unwrap();
                    assert_eq!((&r.matches[..], r.more), (&all.matches[..limit], true), "{shape:?} {limit}");
                    assert_eq!(r.by_line.len(), limit);
                }
                let r = search(&d, "x", SearchOptions { limit: 20_000, ..Default::default() }).unwrap();
                assert_eq!((r.matches.len(), r.more), (20_000, false));
            }
        }
    }

    #[test]
    fn folded_files_are_searched() {
        let mut d = doc();
        d.set_all_folded(true);
        assert_eq!(search(&d, "format", SearchOptions::default()).unwrap().matches.len(), 5);
    }

    #[test]
    fn case_sensitive_regex_and_scopes() {
        let d = doc();
        let o = SearchOptions { case_sensitive: true, regex: true, ..Default::default() };
        assert_eq!(search(&d, r"format\(", o).unwrap().matches.len(), 2);
        let only_added = SearchOptions { removed: false, context: false, ..Default::default() };
        assert_eq!(search(&d, "format", only_added).unwrap().matches.len(), 2);
        assert!(search(&d, "(", SearchOptions { regex: true, ..Default::default() }).is_err());
        assert!(search(&d, "", SearchOptions::default()).unwrap().matches.is_empty());
    }
}

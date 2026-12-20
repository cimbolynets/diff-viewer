//! Text search across the patch's lines, folded files included. Context revealed with
//! [`DiffDocument::reveal_context`] is only searched by [`search_file`]: the others look at
//! the lines in a file's `line_range()`, and revealed lines are appended after all of them.

use crate::doc::DiffDocument;
use crate::model::{Diff, LineKind};
use rayon::prelude::*;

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
        let s = self.by_line.partition_point(|m| m.line < line);
        let e = s + self.by_line[s..].partition_point(|m| m.line == line);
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
        Some(re) => search_diff(&doc.diff, &doc.order, &re, opts),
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
pub fn search_diff(diff: &Diff, order: &[u32], re: &regex::Regex, opts: SearchOptions) -> SearchResult {
    let mut per_file: Vec<(u32, Vec<Match>)> = Vec::new();
    let mut found = 0;
    // Some files first, then twice as many each time: what is everywhere ends soon, and what is
    // nowhere isn't held up.
    let (mut rest, mut some) = (order, FIRST_FILES);
    while !rest.is_empty() {
        let (files, after) = rest.split_at(some.min(rest.len()));
        (rest, some) = (after, some * 2);
        let found_in: Vec<(u32, Vec<Match>)> = files
            .par_iter()
            .map(|&fi| (fi, matches_in(diff, diff.files.get(fi as usize).map_or(0..0, |f| f.line_range()), re, opts)))
            .collect();
        found += found_in.iter().map(|(_, m)| m.len()).sum::<usize>();
        per_file.extend(found_in.into_iter().filter(|(_, m)| !m.is_empty()));
        if found > opts.limit {
            break;
        }
    }
    result_of(per_file, opts.limit)
}

/// Files searched before looking at how much was found.
const FIRST_FILES: usize = 128;

/// [`search_diff`] in one file of `doc`, also in the context revealed around its hunks.
pub fn search_file(doc: &DiffDocument, file: usize, re: &regex::Regex, opts: SearchOptions) -> SearchResult {
    result_of(vec![(file as u32, matches_in(&doc.diff, doc.lines_of(file), re, opts))], opts.limit)
}

/// The matches in `lines`, up to one more than the limit.
fn matches_in(diff: &Diff, lines: impl Iterator<Item = u32>, re: &regex::Regex, opts: SearchOptions) -> Vec<Match> {
    let mut out = Vec::new();
    for li in lines {
        let line = &diff.lines[li as usize];
        let wanted = match line.kind {
            LineKind::Added => opts.added,
            LineKind::Removed => opts.removed,
            LineKind::Context => opts.context,
            LineKind::NoNewline => false,
        };
        if !wanted {
            continue;
        }
        for m in re.find_iter(diff.line_text(line)) {
            if m.start() != m.end() {
                out.push(Match { line: li, start: m.start() as u32, end: m.end() as u32 });
                if out.len() > opts.limit {
                    return out;
                }
            }
        }
    }
    out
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

    #[test]
    fn a_parsed_diff_searches_like_its_document() {
        let d = doc();
        let opts = SearchOptions::default();
        let re = matcher("format", opts).unwrap().unwrap();
        assert_eq!(search_diff(&d.diff, &d.order, &re, opts), search(&d, "format", opts).unwrap());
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

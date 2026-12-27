//! Syntax highlighting with Sublime syntaxes (syntect, with the collection that `build.rs` puts
//! together), reduced to the few styles the diff colors: the roles GitHub's themes have, given
//! out as its VS Code theme does (github-vscode-theme, `theme-syntax.js`).
//!
//! A diff shows pieces of files. Given a file's new side, each hunk is highlighted from where
//! the parser is at its first line there (the lines above it are read, not shown); without it,
//! from the start of its syntax. Within a hunk the old and new side keep separate parse states,
//! context lines advance both. Only non-plain spans are emitted.

use crate::model::{Diff, LineKind};
use rayon::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::LazyLock;
use syntect::parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Style {
    /// Operators and escapes too.
    Keyword = 1,
    String = 2,
    Comment = 3,
    /// Literals, built-in types and names, properties, attributes, headings.
    Constant = 4,
    /// Named types, and parameters.
    Variable = 5,
    /// Where it is defined, and calls of it.
    Function = 6,
    /// Markup tags, and the keys of JSON and YAML.
    Tag = 7,
    Quote = 8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// Byte offset within the line text.
    pub start: u32,
    pub end: u32,
    pub style: Style,
}

/// Lines longer than this are left plain (and don't move the parse state): minified code
/// would cost far more than it shows, as only the start of a line is drawn.
const MAX_LINE: usize = 4096;

/// A file's text longer than this isn't read to where its hunks are (that costs about a
/// second a megabyte): they start afresh.
const MAX_TEXT: usize = 1 << 20;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let set = include_bytes!(concat!(env!("OUT_DIR"), "/syntaxes.bin"));
    syntect::dumps::from_uncompressed_data(set).expect("written by build.rs")
});

/// The syntax of a file named `path`, by its name or extension, else by its first line (a
/// shebang); `None` for plain text.
pub fn syntax_for(path: &str, first_line: Option<&str>) -> Option<&'static SyntaxReference> {
    let set = &*SYNTAXES;
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e).filter(|e| !e.is_empty());
    // Extensions the syntaxes don't list, as one they do.
    let alias = |e: &str| match e.to_ascii_lowercase().as_str() {
        "cjs" | "mjs" => Some("js"),
        "cts" | "mts" => Some("ts"),
        "jsonc" | "json5" | "jsonl" | "ndjson" => Some("json"),
        "dockerignore" | "npmignore" | "prettierignore" | "eslintignore" | "vscodeignore" => Some("gitignore"),
        "containerfile" => Some("dockerfile"),
        "yml" => Some("yaml"),
        "htm" | "xhtml" => Some("html"),
        "pyi" | "pyw" => Some("py"),
        "less" => Some("scss"),
        "rkt" => Some("lisp"),
        _ => None,
    };
    set.find_syntax_by_extension(name)
        .or_else(|| ext.and_then(|e| set.find_syntax_by_extension(e).or_else(|| set.find_syntax_by_extension(alias(e)?))))
        .or_else(|| alias(name).and_then(|e| set.find_syntax_by_extension(e)))
        .or_else(|| first_line.and_then(|l| set.find_syntax_by_first_line(l)))
        .filter(|s| s.name != "Plain Text")
}

/// What a scope does to the style of the text it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Style(Style),
    /// Plain, whatever encloses it.
    Plain,
    /// A variable: plain, but stands out where it is filled into a string.
    Name,
    /// Up to the enclosing scopes.
    Pass,
}

/// Scope prefixes and what they do, most specific first.
const ACTS: &[(&str, Act)] = &[
    ("comment", Act::Style(Style::Comment)),
    ("string", Act::Style(Style::String)),
    ("constant.character", Act::Style(Style::Keyword)),
    ("constant.other.placeholder", Act::Style(Style::Keyword)),
    ("constant", Act::Style(Style::Constant)),
    ("keyword", Act::Style(Style::Keyword)),
    ("storage", Act::Style(Style::Keyword)),
    // Ignore files: patterns are paths, not strings.
    ("entity.name.pattern.git", Act::Plain),
    ("entity.name.function", Act::Style(Style::Function)),
    ("entity.name.tag", Act::Style(Style::Tag)),
    ("entity.name.section", Act::Style(Style::Constant)),
    ("entity.name.constant", Act::Style(Style::Constant)),
    ("entity.name", Act::Style(Style::Variable)),
    ("entity", Act::Style(Style::Constant)),
    ("support.function", Act::Style(Style::Function)),
    ("support", Act::Style(Style::Constant)),
    ("meta.property-name", Act::Style(Style::Constant)),
    // Sublime's names for a call and a decorator.
    ("variable.function", Act::Style(Style::Function)),
    ("variable.annotation", Act::Style(Style::Function)),
    ("variable.language", Act::Style(Style::Constant)),
    // Properties are plain in the VS Code theme; github.com has them as constants.
    ("variable.other.property", Act::Style(Style::Constant)),
    ("variable.other.object.property", Act::Style(Style::Constant)),
    ("variable.other.member", Act::Style(Style::Constant)),
    ("variable.other.constant", Act::Style(Style::Constant)),
    ("variable.other.enummember", Act::Style(Style::Constant)),
    ("variable.other", Act::Name),
    ("variable.parameter.function", Act::Name),
    ("variable", Act::Style(Style::Variable)),
    ("markup.heading", Act::Style(Style::Constant)),
    ("markup.raw", Act::Style(Style::Constant)),
    ("markup.underline.link", Act::Style(Style::String)),
    ("markup.quote", Act::Style(Style::Quote)),
];

/// Scopes that decide the style wherever they are in the stack: a JSON key is a string
/// inside a key.
const OVERRIDES: &[(&str, Style)] = &[("meta.mapping.key", Style::Tag)];

thread_local! {
    /// What each scope does, worked out once per thread.
    static ACT_CACHE: RefCell<HashMap<Scope, Act>> = RefCell::new(HashMap::new());
    static OVERRIDE_CACHE: RefCell<HashMap<Scope, Option<Style>>> = RefCell::new(HashMap::new());
}

static ACT_SCOPES: LazyLock<Vec<(Scope, Act)>> =
    LazyLock::new(|| ACTS.iter().map(|&(s, a)| (Scope::new(s).expect("valid scope"), a)).collect());
static OVERRIDE_SCOPES: LazyLock<Vec<(Scope, Style)>> =
    LazyLock::new(|| OVERRIDES.iter().map(|&(s, st)| (Scope::new(s).expect("valid scope"), st)).collect());

fn act(scope: Scope) -> Act {
    ACT_CACHE.with_borrow_mut(|c| {
        *c.entry(scope).or_insert_with(|| ACT_SCOPES.iter().find(|(p, _)| p.is_prefix_of(scope)).map_or(Act::Pass, |&(_, a)| a))
    })
}

fn override_of(scope: Scope) -> Option<Style> {
    OVERRIDE_CACHE.with_borrow_mut(|c| {
        *c.entry(scope).or_insert_with(|| OVERRIDE_SCOPES.iter().find(|(p, _)| p.is_prefix_of(scope)).map(|&(_, st)| st))
    })
}

/// The style of text under the scopes of `stack`.
fn style_of(stack: &ScopeStack) -> Option<Style> {
    let scopes = stack.as_slice();
    if let Some(st) = scopes.iter().find_map(|&s| override_of(s)) {
        return Some(st);
    }
    for &s in scopes.iter().rev() {
        match act(s) {
            Act::Style(st) => return Some(st),
            Act::Plain => return None,
            Act::Name => return scopes.iter().any(|&s| act(s) == Act::Style(Style::String)).then_some(Style::Constant),
            Act::Pass => {}
        }
    }
    None
}

/// One side of a hunk being highlighted: where the syntax's parser is, and the scopes open
/// at the end of the last line.
#[derive(Clone)]
struct Side {
    parse: ParseState,
    stack: ScopeStack,
}

impl Side {
    fn new(syntax: &SyntaxReference) -> Side {
        Side { parse: ParseState::new(syntax), stack: ScopeStack::new() }
    }

    /// What `text` (one line, without its newline) does to the scopes, by offset; nothing for a
    /// line too long to parse, or one the syntax gives up on (all after it is plain then).
    fn ops(&mut self, text: &str) -> Option<Vec<(usize, ScopeStackOp)>> {
        if text.len() > MAX_LINE {
            return None;
        }
        match self.parse.parse_line(&format!("{text}\n"), &SYNTAXES) {
            Ok(ops) => Some(ops),
            Err(_) => {
                self.parse = ParseState::new(SYNTAXES.find_syntax_plain_text());
                None
            }
        }
    }

    /// Reads `text` (one line) without highlighting it: a line above a hunk.
    fn read(&mut self, text: &str) {
        for (_, op) in self.ops(text).unwrap_or_default() {
            if self.stack.apply(&op).is_err() {
                self.stack = ScopeStack::new();
            }
        }
    }

    /// Highlights `text` (one line, without its newline) into `out`.
    fn line(&mut self, text: &str, out: &mut Vec<Span>) {
        let Some(ops) = self.ops(text) else { return };
        let n = text.len();
        let mut at = 0;
        // `out` holds earlier lines' spans too: only this line's merge.
        let first = out.len();
        let emit = |stack: &ScopeStack, s: usize, e: usize, out: &mut Vec<Span>| {
            let e = e.min(n);
            if e <= s {
                return;
            }
            let Some(style) = style_of(stack) else { return };
            let mine = out.len() > first;
            match out.last_mut() {
                Some(last) if mine && last.style == style && last.end as usize == s => last.end = e as u32,
                _ => out.push(Span { start: s as u32, end: e as u32, style }),
            }
        };
        for (pos, op) in ops {
            emit(&self.stack, at, pos, out);
            at = at.max(pos);
            if self.stack.apply(&op).is_err() {
                self.stack = ScopeStack::new();
            }
        }
        emit(&self.stack, at, n, out);
    }
}

/// Spans of every line of a diff. Files are highlighted in any order (and lines shown later
/// are added), so each line points at its own run of spans.
#[derive(Clone, Debug, Default)]
pub struct Highlights {
    spans: Vec<Span>,
    /// Spans of lines highlighted ahead of the rest of their file (the first screen), kept apart
    /// until the whole file is: then they go.
    ahead: Vec<Span>,
    /// Per line: where its spans start in `spans` (in `ahead` with [`AHEAD`] set), and how many
    /// there are.
    lines: Vec<(u32, u32)>,
    /// Lines whose spans are in `ahead`.
    ahead_lines: usize,
}

/// A line's start in [`Highlights::ahead`].
const AHEAD: u32 = 1 << 31;

impl Highlights {
    /// `n` lines, all plain until highlighted.
    pub fn plain(n: usize) -> Highlights {
        Highlights { lines: vec![(0, 0); n], ..Highlights::default() }
    }

    /// Spans of line `i`.
    pub fn line(&self, i: usize) -> &[Span] {
        let (s, n) = self.lines[i];
        let (spans, s) = if s & AHEAD != 0 { (&self.ahead, s & !AHEAD) } else { (&self.spans, s) };
        &spans[s as usize..(s + n) as usize]
    }

    /// Whether line `i` was highlighted ahead of the rest of its file.
    pub fn is_ahead(&self, i: usize) -> bool {
        self.lines[i].0 & AHEAD != 0
    }

    /// Number of lines.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Number of spans stored.
    pub fn span_count(&self) -> usize {
        self.spans.len() + self.ahead.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Adds `n` plain lines at the end.
    pub fn push_plain(&mut self, n: usize) {
        self.lines.resize(self.lines.len() + n, (0, 0));
    }

    /// Takes a file's highlighting (its lines' old spans are dropped from use).
    pub fn apply(&mut self, f: FileSpans) {
        self.take(f, false);
    }

    /// [`Highlights::apply`] for lines highlighted ahead of the rest of their file: their spans
    /// go once no line has them, as when the whole file is highlighted.
    pub fn apply_ahead(&mut self, f: FileSpans) {
        self.take(f, true);
    }

    /// Takes the spans of `old`, those of an earlier read, for the lines `carried` gives: each
    /// as it is here, and as it was there.
    pub fn take_over(&mut self, old: Highlights, carried: impl Iterator<Item = (u32, u32)>) {
        // Its store is the larger one, and stays where it is.
        let (own, own_ahead) = (std::mem::replace(&mut self.spans, old.spans), std::mem::replace(&mut self.ahead, old.ahead));
        let (at, at_ahead) = (self.spans.len() as u32, self.ahead.len() as u32);
        self.spans.extend(own);
        self.ahead.extend(own_ahead);
        for l in &mut self.lines {
            l.0 += if l.0 & AHEAD != 0 { at_ahead } else { at };
        }
        for (here, there) in carried {
            self.lines[here as usize] = old.lines[there as usize];
        }
        self.ahead_lines = self.lines.iter().filter(|l| l.0 & AHEAD != 0).count();
        // What no line has any more isn't kept for good.
        let used: usize = self.lines.iter().map(|l| l.1 as usize).sum();
        if self.span_count() > 2 * used + 4_096 {
            let mut spans = Vec::with_capacity(used);
            for i in 0..self.lines.len() {
                let start = spans.len() as u32;
                spans.extend_from_slice(self.line(i));
                self.lines[i].0 = start;
            }
            (self.spans, self.ahead, self.ahead_lines) = (spans, Vec::new(), 0);
        }
    }

    fn take(&mut self, f: FileSpans, ahead: bool) {
        let (store, mark) = if ahead { (&mut self.ahead, AHEAD) } else { (&mut self.spans, 0) };
        let mut at = store.len() as u32;
        store.extend(f.spans);
        for (k, n) in f.counts.into_iter().enumerate() {
            if let Some(l) = self.lines.get_mut(f.first_line as usize + k) {
                match (l.0 & AHEAD != 0, ahead) {
                    (false, true) => self.ahead_lines += 1,
                    (true, false) => self.ahead_lines -= 1,
                    _ => {}
                }
                *l = (at | mark, n);
            }
            at += n;
        }
        if self.ahead_lines == 0 {
            self.ahead = Vec::new();
        }
    }
}

/// The spans of one file's lines: `counts[k]` of them for line `first_line + k`.
#[derive(Debug)]
pub struct FileSpans {
    pub first_line: u32,
    pub spans: Vec<Span>,
    pub counts: Vec<u32>,
}

/// Lines to highlight: a file of the patch, its first ones ahead of the rest, or a run of its
/// unchanged lines shown later (consecutive lines of `file`, at `lines` in `Diff::lines`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    File(u32),
    Head { file: u32, count: u32 },
    Lines { file: u32, lines: std::ops::Range<u32> },
}

impl Work {
    /// The file it is of.
    pub fn file(&self) -> usize {
        match self {
            Work::File(f) | Work::Head { file: f, .. } | Work::Lines { file: f, .. } => *f as usize,
        }
    }

    /// How many lines it covers.
    pub fn len(&self, diff: &Diff) -> u32 {
        match self {
            Work::File(f) => {
                let r = diff.files[*f as usize].line_range();
                r.end - r.start
            }
            Work::Head { count, .. } => *count,
            Work::Lines { lines, .. } => lines.end - lines.start,
        }
    }
}

/// Highlights `work` of `diff` in parallel. `text` gives the new sides of the files
/// [`texts_wanted`] names, by path: their lines are highlighted from the file's start (see
/// [`highlight_file_head_in`]).
pub fn highlight_work_in<'t>(diff: &Diff, work: &[Work], text: &(dyn Fn(&str) -> Option<&'t str> + Sync)) -> Vec<FileSpans> {
    work.par_iter()
        .map(|w| {
            let t = wants_text(diff, w).then(|| diff.files[w.file()].new_path.as_deref().and_then(text)).flatten();
            match w {
                Work::File(f) => highlight_file_head_in(diff, *f as usize, u32::MAX, t),
                Work::Head { file, count } => highlight_file_head_in(diff, *file as usize, *count, t),
                Work::Lines { file, lines } => highlight_lines_in(diff, *file as usize, lines.clone(), t),
            }
        })
        .collect()
}

/// Highlights `work` of `diff` in parallel, each hunk from the start of its syntax.
pub fn highlight_work(diff: &Diff, work: &[Work]) -> Vec<FileSpans> {
    highlight_work_in(diff, work, &|_| None)
}

/// The paths of the files whose new sides [`highlight_work_in`] wants for `work`: those with
/// lines below their first one.
pub fn texts_wanted<'d>(diff: &'d Diff, work: &[Work]) -> Vec<&'d str> {
    let mut paths: Vec<&str> = work.iter().filter(|w| wants_text(diff, w)).filter_map(|w| diff.files[w.file()].new_path.as_deref()).collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// Whether `w` has lines below its file's first one: those its new side's text, read from the
/// start, highlights as the file has them.
fn wants_text(diff: &Diff, w: &Work) -> bool {
    let f = &diff.files[w.file()];
    f.new_path.is_some()
        && match w {
            Work::File(_) | Work::Head { .. } => f.hunks.iter().any(|h| first_new(h) > 1),
            Work::Lines { lines, .. } => diff.lines.get(lines.start as usize).is_some_and(|l| l.new_no > 1),
        }
}

/// The first line of the new side at or below hunk `h` (one that only removes is between two).
fn first_new(h: &crate::model::Hunk) -> u32 {
    if h.new_count == 0 { h.new_start + 1 } else { h.new_start }
}

/// `text` in lines, if it is the new side `diff` shows of file `f`: each line its hunks have
/// there is at its number (a file on disk may have changed since). Too long, it is no use.
fn lines_if_fits<'a>(diff: &Diff, f: &crate::model::FileDiff, text: &'a str) -> Option<Vec<&'a str>> {
    if text.len() > MAX_TEXT {
        return None;
    }
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let fits = f.hunks.iter().flat_map(|h| h.lines.clone()).all(|li| {
        let line = &diff.lines[li as usize];
        !matches!(line.kind, LineKind::Context | LineKind::Added)
            || (line.new_no as usize).checked_sub(1).and_then(|i| lines.get(i)).is_some_and(|t| *t == diff.line_text(line).trim_end_matches('\r'))
    });
    fits.then_some(lines)
}

/// Highlights `lines` of `diff`, consecutive unchanged lines of file `file`, from where they
/// are in `text`, the file's new side (without it, from the start of its syntax).
pub fn highlight_lines_in(diff: &Diff, file: usize, lines: std::ops::Range<u32>, text: Option<&str>) -> FileSpans {
    let f = &diff.files[file];
    let mut spans = Vec::new();
    let mut counts = Vec::with_capacity((lines.end - lines.start) as usize);
    let texts = text.and_then(|t| lines_if_fits(diff, f, t));
    let mut side = syntax_for(f.path(), texts.as_ref().and_then(|t| t.first().copied()).or_else(|| first_line(diff, f))).map(Side::new);
    // Read down to where they start, if that is where they are.
    if let (Some(side), Some(texts), Some(first)) = (side.as_mut(), &texts, diff.lines.get(lines.start as usize)) {
        let above = (first.new_no as usize).saturating_sub(1);
        if texts.get(above).is_some_and(|t| *t == diff.line_text(first).trim_end_matches('\r')) {
            texts[..above].iter().for_each(|t| side.read(t));
        }
    }
    for li in lines.clone() {
        let before = spans.len();
        if let Some(side) = side.as_mut() {
            side.line(diff.line_text(&diff.lines[li as usize]), &mut spans);
        }
        counts.push((spans.len() - before) as u32);
    }
    FileSpans { first_line: lines.start, spans, counts }
}

/// The first line of `f` when its first hunk starts there (for a shebang).
fn first_line<'a>(diff: &'a Diff, f: &crate::model::FileDiff) -> Option<&'a str> {
    let h = f.hunks.first().filter(|h| h.new_start <= 1 || h.old_start <= 1)?;
    let line = diff.lines.get(h.lines.start as usize).filter(|_| !h.lines.is_empty())?;
    Some(diff.line_text(line))
}

/// Highlights file `file` of `diff`.
pub fn highlight_file(diff: &Diff, file: usize) -> FileSpans {
    highlight_file_head(diff, file, u32::MAX)
}

/// Highlights the first `limit` lines of file `file` of `diff`, each hunk from the start of
/// its syntax.
pub fn highlight_file_head(diff: &Diff, file: usize, limit: u32) -> FileSpans {
    highlight_file_head_in(diff, file, limit, None)
}

/// Highlights the first `limit` lines of file `file` of `diff`. Given `text`, the file's new
/// side, each hunk is highlighted from where the parser is at its first line there: its lines
/// above are read (between hunks, as the hunk before left them); else from the syntax's start.
pub fn highlight_file_head_in(diff: &Diff, file: usize, limit: u32, text: Option<&str>) -> FileSpans {
    let f = &diff.files[file];
    let range = f.line_range();
    let mut spans = Vec::new();
    let mut counts = Vec::with_capacity((range.end - range.start).min(limit) as usize);
    let texts = text.and_then(|t| lines_if_fits(diff, f, t));
    let syntax = syntax_for(f.path(), texts.as_ref().and_then(|t| t.first().copied()).or_else(|| first_line(diff, f)));
    // Where the parser is in the new side, and the first line of it not read yet.
    let mut above = syntax.filter(|_| texts.is_some()).map(Side::new);
    let mut next = 1;
    for h in &f.hunks {
        if counts.len() as u32 >= limit {
            break;
        }
        let mut sides = syntax.map(|s| match (above.as_mut(), &texts) {
            (Some(side), Some(texts)) => {
                for n in next..first_new(h) {
                    if let Some(t) = texts.get(n as usize - 1) {
                        side.read(t);
                    }
                }
                (side.clone(), side.clone())
            }
            _ => (Side::new(s), Side::new(s)),
        });
        for li in h.lines.clone() {
            if counts.len() as u32 >= limit {
                break;
            }
            let line = &diff.lines[li as usize];
            let before = spans.len();
            if let Some((old, new)) = sides.as_mut() {
                let text = diff.line_text(line);
                match line.kind {
                    LineKind::Context => {
                        new.line(text, &mut spans);
                        *old = new.clone();
                    }
                    LineKind::Added => new.line(text, &mut spans),
                    LineKind::Removed => old.line(text, &mut spans),
                    LineKind::NoNewline => {}
                }
            }
            counts.push((spans.len() - before) as u32);
        }
        // The new side goes on below as the hunk leaves it.
        if let (Some(above), Some((_, new))) = (above.as_mut(), sides) {
            *above = new;
        }
        next = first_new(h) + h.new_count;
    }
    FileSpans { first_line: range.start, spans, counts }
}

/// The spans of each line of `text`, code in the language called `lang` (by its name, or its
/// files' extension); `None` for one that isn't known.
pub fn snippet(lang: &str, text: &str) -> Option<Vec<Vec<Span>>> {
    let named = syntax_for(&format!("a.{lang}"), None).or_else(|| SYNTAXES.find_syntax_by_token(lang));
    let mut side = Side::new(named.filter(|s| s.name != "Plain Text")?);
    let line = |l: &str| {
        let mut spans = Vec::new();
        side.line(l, &mut spans);
        spans
    };
    Some(text.split('\n').map(line).collect())
}

/// Highlights `files` of `diff` in parallel.
pub fn highlight_files(diff: &Diff, files: &[u32]) -> Vec<FileSpans> {
    files.par_iter().map(|&f| highlight_file(diff, f as usize)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snippet_is_highlighted_by_the_name_of_its_language() {
        for lang in ["ts", "TypeScript", "typescript", "rust", "rs", "python", "bash", "sh", "json", "yaml", "html", "css", "diff", "javascript", "sql", "go"] {
            assert!(snippet(lang, "a").is_some(), "{lang}");
        }
        for lang in ["", "text", "nothing"] {
            assert_eq!(snippet(lang, "let a = 1;"), None, "{lang}");
        }
        let lines = snippet("rust", "// one\nlet a = 1;").unwrap();
        assert_eq!(lines[0], [Span { start: 0, end: 6, style: Style::Comment }]);
        assert_eq!(lines[1][0], Span { start: 0, end: 3, style: Style::Keyword });
    }

    /// Whether a paragraph is a table is asked with a pattern that tries every way to take the code
    /// in its first line apart: it is given up on soon, as it always was in the end.
    #[test]
    fn prose_with_code_in_it_is_highlighted_soon() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let line = "Set `a` and `b` in `c`, then `d` and `e`, so that `f` has `g` of `h`; see `i` and `j` too.";
            tx.send(styled("notes.md", &[line, ""].repeat(100))).ok();
        });
        let styles = rx.recv_timeout(std::time::Duration::from_secs(2)).expect("in time");
        assert!(styles.iter().step_by(2).all(|l| !l.is_empty()), "its code stands out");
    }

    /// A syntax can go round between its rules at one place for good (Svelte's, after a line
    /// comment in an expression): highlighting goes on past it.
    #[test]
    fn a_syntax_that_goes_round_at_a_place_doesnt_hang() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(styled("a.svelte", &["{ // a", "\ta", "\t/* b */", "}"])).ok());
        let lines = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("highlighted");
        assert_eq!(lines.len(), 4);
    }

    /// Highlights all of `diff`.
    fn highlight_diff(diff: &Diff) -> Highlights {
        let mut h = Highlights::plain(diff.lines.len());
        let all: Vec<u32> = (0..diff.files.len() as u32).collect();
        for f in highlight_files(diff, &all) {
            h.apply(f);
        }
        h
    }

    /// The styled pieces of `lines` of a file named `path`, highlighted in order.
    fn styled(path: &str, lines: &[&str]) -> Vec<Vec<(String, Style)>> {
        let syntax = syntax_for(path, lines.first().copied()).expect("a syntax");
        let mut side = Side::new(syntax);
        lines
            .iter()
            .map(|t| {
                let mut out = Vec::new();
                side.line(t, &mut out);
                out.iter().map(|s| (t[s.start as usize..s.end as usize].to_owned(), s.style)).collect()
            })
            .collect()
    }

    /// A class with a method added between two: the hunk starts in its body.
    const CLASS_OLD: &str = "export class Templates {\n  constructor(private storage: Storage) {}\n\n  async getMetadata(taskId: string): Promise<Response> {\n    await this.requireApp(taskId);\n    return toResponse(await this.getTemplate(taskId));\n  }\n}\n";
    const CLASS_NEW: &str = "export class Templates {\n  constructor(private storage: Storage) {}\n\n  readTemplate(template: Template): Promise<Buffer> {\n    return this.storage.downloadBlob(template.blobPath);\n  }\n\n  async getMetadata(taskId: string): Promise<Response> {\n    await this.requireApp(taskId);\n    return toResponse(await this.getTemplate(taskId));\n  }\n}\n";
    const CLASS_PATCH: &str = "diff --git a/src/templates.ts b/src/templates.ts\nindex 1111111..2222222 100644\n--- a/src/templates.ts\n+++ b/src/templates.ts\n@@ -3,6 +3,10 @@ export class Templates {\n \n+  readTemplate(template: Template): Promise<Buffer> {\n+    return this.storage.downloadBlob(template.blobPath);\n+  }\n+\n   async getMetadata(taskId: string): Promise<Response> {\n     await this.requireApp(taskId);\n     return toResponse(await this.getTemplate(taskId));\n   }\n }\n";

    /// The styled pieces of each of `file`'s lines in `diff` (by index into its lines), as `spans` has them.
    fn pieces_of(diff: &Diff, spans: &FileSpans) -> Vec<(u32, Vec<(String, Style)>)> {
        let mut at = 0;
        spans
            .counts
            .iter()
            .enumerate()
            .map(|(k, &n)| {
                let li = spans.first_line + k as u32;
                let text = diff.line_text(&diff.lines[li as usize]);
                let mine = &spans.spans[at..at + n as usize];
                at += n as usize;
                (li, mine.iter().map(|s| (text[s.start as usize..s.end as usize].to_owned(), s.style)).collect())
            })
            .collect()
    }

    /// The lines of the new side of `pieces` that aren't styled as `whole` (the file highlighted
    /// from its start) has them.
    fn unlike_whole(diff: &Diff, pieces: &[(u32, Vec<(String, Style)>)], whole: &[Vec<(String, Style)>]) -> Vec<String> {
        pieces
            .iter()
            .filter(|(li, _)| matches!(diff.lines[*li as usize].kind, LineKind::Context | LineKind::Added))
            .filter(|(li, p)| *p != whole[diff.lines[*li as usize].new_no as usize - 1])
            .map(|(li, _)| diff.line_text(&diff.lines[*li as usize]).to_owned())
            .collect()
    }

    #[test]
    fn a_hunk_is_highlighted_from_where_it_is_in_its_file() {
        let diff = crate::parse::parse(CLASS_PATCH.as_bytes()).unwrap();
        let lines: Vec<&str> = CLASS_NEW.lines().collect();
        let whole = styled("src/templates.ts", &lines);
        // On its own, a method reads as code outside the class.
        let alone = pieces_of(&diff, &highlight_file(&diff, 0));
        assert!(!unlike_whole(&diff, &alone, &whole).is_empty(), "the case shows the difference");
        // From the file's start, as in the file.
        let read = pieces_of(&diff, &highlight_file_head_in(&diff, 0, u32::MAX, Some(CLASS_NEW)));
        assert_eq!(unlike_whole(&diff, &read, &whole), Vec::<String>::new());
        // Its unchanged lines shown on their own too.
        let range = diff.files[0].line_range();
        let tail = range.end - 3..range.end;
        let shown = pieces_of(&diff, &highlight_lines_in(&diff, 0, tail, Some(CLASS_NEW)));
        assert_eq!(unlike_whole(&diff, &shown, &whole), Vec::<String>::new());
        // A text that isn't the diff's (a file changed on disk since) is no help, and no harm.
        let other = pieces_of(&diff, &highlight_file_head_in(&diff, 0, u32::MAX, Some(CLASS_OLD)));
        assert_eq!(other, alone);
    }

    fn has(pieces: &[(String, Style)], text: &str, style: Style) -> bool {
        pieces.iter().any(|(t, s)| t == text && *s == style)
    }

    #[test]
    fn syntaxes_follow_names_extensions_and_shebangs() {
        let name = |p: &str, first: Option<&str>| syntax_for(p, first).map(|s| s.name.as_str());
        assert_eq!(name("src/app.ts", None), Some("TypeScript"));
        assert_eq!(name("src/App.tsx", None), Some("TypeScriptReact"));
        assert_eq!(name("agent/sandbox.py", None), Some("Python"));
        assert_eq!(name("schemas/word/document.xsd", None), Some("XML"));
        assert_eq!(name("README.md", None), Some("Markdown"));
        assert_eq!(name("package.json", None), Some("JSON"));
        assert_eq!(name("tsconfig.jsonc", None), Some("JSON"));
        assert_eq!(name("scripts/run.sh", None), Some("Bourne Again Shell (bash)"));
        assert_eq!(name("filters/table.lua", None), Some("Lua"));
        assert_eq!(name("docker/Dockerfile", None), Some("Dockerfile"));
        assert_eq!(name(".gitignore", None), Some("Git Ignore"));
        assert_eq!(name("docker/.dockerignore", None), Some("Git Ignore"));
        assert_eq!(name(".env.example", None), Some("DotENV"));
        assert_eq!(name("requirements.in", None), Some("Requirements.txt"));
        assert_eq!(name("eslint.config.cjs", None), name("x.js", None));
        assert!(name("x.js", None).is_some());
        assert_eq!(name("bin/soffice", Some("#!/bin/bash")), Some("Bourne Again Shell (bash)"));
        assert_eq!(name("bin/image-for-model", Some("#!/usr/bin/env python3")), Some("Python"));
        assert_eq!(name("NOTES.MD", None), Some("Markdown"), "any case");
        assert_eq!(name("notes.txt", None), None, "plain text");
        let ignore = styled(".gitignore", &["*.local", "# editors"]);
        assert!(ignore[0].iter().all(|(t, _)| t == "*"), "patterns stay plain: {:?}", ignore[0]);
        assert_eq!(ignore[1].first().map(|p| p.1), Some(Style::Comment));
        assert_eq!(name("LICENSE", None), None);
        assert_eq!(name("VERSION", Some("1.2.0")), None);
    }

    #[test]
    fn python_gets_keywords_strings_comments_and_calls() {
        let l = styled("a.py", &["@dataclass", "def run(self, n=3):", "    return format_path('x') # done", "x = None if not ok else True"]);
        assert!(has(&l[0], "dataclass", Style::Function), "{:?}", l[0]);
        assert!(has(&l[1], "def", Style::Keyword), "{:?}", l[1]);
        assert!(has(&l[1], "run", Style::Function), "{:?}", l[1]);
        assert!(has(&l[1], "3", Style::Constant), "{:?}", l[1]);
        assert!(has(&l[2], "return", Style::Keyword), "{:?}", l[2]);
        assert!(has(&l[2], "'x'", Style::String), "{:?}", l[2]);
        assert!(has(&l[2], "# done", Style::Comment), "{:?}", l[2]);
        assert!(has(&l[3], "None", Style::Constant) && has(&l[3], "True", Style::Constant), "{:?}", l[3]);
        assert!(has(&l[3], "not", Style::Keyword) || has(&l[3], "if", Style::Keyword), "{:?}", l[3]);
        assert!(has(&l[3], "=", Style::Keyword), "operators are like keywords: {:?}", l[3]);
    }

    #[test]
    fn a_string_left_open_carries_to_the_next_line() {
        let l = styled("a.py", &["doc = \"\"\"First", "second line", "\"\"\"", "value = 1"]);
        assert!(l[1].iter().any(|(t, s)| t == "second line" && *s == Style::String), "{:?}", l[1]);
        assert!(has(&l[3], "1", Style::Constant), "the string ended: {:?}", l[3]);
    }

    #[test]
    fn typescript_xml_markdown_and_json() {
        let ts = styled("a.ts", &["const fmt = new Intl.NumberFormat('en', 2); // cached", "const f = (a: string) => a;"]);
        assert!(has(&ts[0], "const", Style::Keyword), "{:?}", ts[0]);
        assert!(has(&ts[0], "'en'", Style::String), "{:?}", ts[0]);
        assert!(has(&ts[0], "2", Style::Constant), "{:?}", ts[0]);
        assert!(has(&ts[0], "// cached", Style::Comment), "{:?}", ts[0]);
        assert!(has(&ts[1], "=>", Style::Keyword), "{:?}", ts[1]);

        let xml = styled("a.xsd", &[r#"<xs:element name="body" minOccurs="0"/>"#]);
        assert!(xml[0].iter().any(|(t, s)| t.contains("element") && *s == Style::Tag), "{:?}", xml[0]);
        assert!(xml[0].iter().any(|(t, s)| t.contains("name") && *s == Style::Constant), "{:?}", xml[0]);
        assert!(xml[0].iter().any(|(t, s)| t.contains("body") && *s == Style::String), "{:?}", xml[0]);

        let md = styled("a.md", &["# Sandboxes", "Run `make up` first."]);
        assert!(md[0].iter().any(|(t, s)| t.contains("Sandboxes") && *s == Style::Constant), "{:?}", md[0]);
        assert!(md[1].iter().any(|(t, s)| t.contains("make up") && *s == Style::Constant), "{:?}", md[1]);

        let json = styled("a.json", &[r#"{ "name": "dv", "n": 2 }"#]);
        assert!(json[0].iter().any(|(t, s)| t.contains("name") && *s == Style::Tag), "keys: {:?}", json[0]);
        assert!(json[0].iter().any(|(t, s)| t.contains("dv") && *s == Style::String), "values: {:?}", json[0]);
    }

    /// What GitHub's themes tell apart.
    #[test]
    fn names_have_githubs_roles() {
        let l = styled(
            "a.ts",
            &[
                "export function scale(value: Money, factor: number): Money {",
                "  if (value.amount === null) return this.zero;",
                "  return add(value, `off by ${factor}\\n`);",
                "}",
            ],
        );
        for (line, text, style) in [
            (0, "function", Style::Keyword),
            (0, "scale", Style::Function),
            (0, "value", Style::Variable),
            (0, "Money", Style::Variable),
            (0, "number", Style::Constant),
            (1, "amount", Style::Constant),
            (1, "===", Style::Keyword),
            (1, "null", Style::Constant),
            (1, "this", Style::Constant),
            (2, "add", Style::Function),
            (2, "factor", Style::Constant),
            (2, "\\n", Style::Keyword),
        ] {
            assert!(has(&l[line], text, style), "{text} as {style:?}: {:?}", l[line]);
        }
        assert!(!l[2].iter().any(|(t, _)| t == "value"), "a variable is plain: {:?}", l[2]);
        let yaml = styled("a.yaml", &["name: dv # the app"]);
        assert!(has(&yaml[0], "name", Style::Tag), "{:?}", yaml[0]);
        let md = styled("a.md", &["> quoted"]);
        assert!(md[0].iter().any(|(t, s)| t.contains("quoted") && *s == Style::Quote), "{:?}", md[0]);
    }

    #[test]
    fn files_highlighted_later_replace_their_lines_only() {
        let d = crate::parse::parse(
            b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-let a = 1;\n+let a = 2;\ndiff --git a/b.py b/b.py\n--- a/b.py\n+++ b/b.py\n@@ -1 +1 @@\n-x = 1\n+def y(): pass\n",
        )
        .unwrap();
        let mut h = Highlights::plain(d.lines.len());
        assert!((0..d.lines.len()).all(|i| h.line(i).is_empty()));
        for f in highlight_files(&d, &[1]) {
            h.apply(f);
        }
        assert!(h.line(0).is_empty() && h.line(1).is_empty(), "a.ts not yet");
        assert!(h.line(3).iter().any(|s| s.style == Style::Keyword), "b.py's def: {:?}", h.line(3));
        for f in highlight_files(&d, &[0]) {
            h.apply(f);
        }
        assert!(h.line(1).iter().any(|s| s.style == Style::Keyword));
        assert_eq!(h.line(3), highlight_diff(&d).line(3), "b.py unchanged");
        h.push_plain(2);
        assert_eq!(h.len(), d.lines.len() + 2);
        assert!(h.line(d.lines.len() + 1).is_empty());
    }

    #[test]
    fn the_first_line_of_a_new_file_is_highlighted() {
        let d = crate::parse::parse(b"diff --git a/bin/run b/bin/run\nnew file mode 100755\n--- /dev/null\n+++ b/bin/run\n@@ -0,0 +1,2 @@\n+#!/usr/bin/env python3\n+import os\n").unwrap();
        let h = highlight_diff(&d);
        assert_eq!(h.line(0).first().map(|s| s.style), Some(Style::Comment), "{:?}", h.line(0));
        assert_eq!(h.line(1).first().map(|s| s.style), Some(Style::Keyword), "{:?}", h.line(1));
    }

    #[test]
    fn spans_never_merge_across_lines() {
        // "pass" ends at 4 on the first line and starts at 4 on the second.
        let d = crate::parse::parse(b"diff --git a/a.py b/a.py\n--- a/a.py\n+++ b/a.py\n@@ -0,0 +1,2 @@\n+pass\n+    pass\n").unwrap();
        let h = highlight_diff(&d);
        assert_eq!(h.line(0).iter().map(|s| (s.start, s.end, s.style)).collect::<Vec<_>>(), [(0, 4, Style::Keyword)]);
        assert_eq!(h.line(1).iter().map(|s| (s.start, s.end, s.style)).collect::<Vec<_>>(), [(4, 8, Style::Keyword)]);
    }

    #[test]
    fn unicode_and_long_lines_are_safe() {
        let _ = styled("a.ts", &["const s = 'héllo wörld ✓'; ünïcode(1)"]);
        let long = format!("const x = '{}';", "a".repeat(MAX_LINE));
        assert!(styled("a.ts", &[&long, "let y = 1;"])[0].is_empty(), "too long to highlight");
    }

    #[test]
    fn index_covers_every_line_and_sides_keep_their_own_state() {
        let d = crate::parse::parse(
            b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,3 +1,3 @@\n const a = 1;\n-let b = '/* x';\n+let b = 'y';\n let c = 2;\ndiff --git a/b.txt b/b.txt\n--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-x\n+y\n",
        )
        .unwrap();
        let h = highlight_diff(&d);
        assert_eq!(h.len(), d.lines.len());
        assert!(!h.line(0).is_empty());
        // The context line after the change is code, not a comment.
        assert!(h.line(3).iter().any(|s| s.style == Style::Keyword), "{:?}", h.line(3));
        assert!(h.line(4).is_empty() && h.line(5).is_empty(), "plain text has no spans");
    }

    #[test]
    fn only_syntaxes_with_a_license_are_included() {
        let names: Vec<&str> = SYNTAXES.syntaxes().iter().map(|s| s.name.as_str()).collect();
        for name in ["SSH Config", "SSHD Config", "SSH Common", "SSH Crypto", "Known Hosts", "Authorized Keys", "Private Key", "Less", "F#", "Verilog", "Fortran (Modern)", "OpenMP (Fortran)", "Todo.txt", "HTML (Jinja2)", "Racket"] {
            assert!(!names.contains(&name), "{name}");
        }
        for name in ["Rust", "TypeScript", "Vue Component", "Svelte", "Markdown", "INI", "Jinja"] {
            assert_eq!(names.iter().filter(|n| **n == name).count(), 1, "{name}");
        }
    }

    #[test]
    fn ini_files_are_highlighted() {
        let lines = ["; note", "[*.{js,ts}]", "key = value ; note", "path=/usr/bin;x", "quoted = \"a b\"", "n: 12"];
        for path in ["a.ini", ".editorconfig", "setup.cfg"] {
            let s = styled(path, &lines);
            assert!(has(&s[0], "; note", Style::Comment), "{path}: {:?}", s[0]);
            assert!(has(&s[1], "*.{js,ts}", Style::Constant), "{path}: {:?}", s[1]);
            assert!(has(&s[2], "key", Style::Keyword) && has(&s[2], "value", Style::String) && has(&s[2], "; note", Style::Comment), "{path}: {:?}", s[2]);
            assert!(has(&s[3], "path", Style::Keyword) && has(&s[3], "/usr/bin;x", Style::String), "{path}: {:?}", s[3]);
            assert!(has(&s[4], "quoted", Style::Keyword), "{path}: {:?}", s[4]);
            assert!(has(&s[5], "n", Style::Keyword) && has(&s[5], "12", Style::String), "{path}: {:?}", s[5]);
        }
    }

    #[test]
    fn templates_are_highlighted() {
        let jinja = styled("a.j2", &["{% if a == 'b' %}", "{{ c|upper }}", "{# note", "note #}", "plain"]);
        assert!(has(&jinja[0], "if", Style::Keyword) && has(&jinja[0], "'b'", Style::String), "{:?}", jinja[0]);
        assert!(has(&jinja[1], "{{", Style::Constant), "{:?}", jinja[1]);
        assert!(has(&jinja[3], "note ", Style::Comment) || has(&jinja[3], "note #}", Style::Comment), "{:?}", jinja[3]);
        assert_eq!(jinja[4], []);
        let salt = styled("a.sls", &["{% if a %}", "pkg:", "{% endif %}"]);
        assert!(has(&salt[0], "if", Style::Keyword) && has(&salt[1], "pkg", Style::Tag), "{salt:?}");
    }

    #[test]
    fn less_is_highlighted_alone_and_in_components() {
        let lines = ["// note", "@color: #ff0000;", ".box { width: 10px; }"];
        let s = styled("a.less", &lines);
        assert!(has(&s[0], "// note", Style::Comment) && has(&s[2], "width", Style::Constant), "{s:?}");
        for path in ["a.vue", "a.svelte"] {
            let s = styled(path, &["<style lang=\"less\">", "// note", ".box { width: 10px; }", "</style>", "<script>", "let a = 1;", "</script>"]);
            assert!(has(&s[1], "// note", Style::Comment) && has(&s[2], "width", Style::Constant), "{path}: {s:?}");
            assert!(has(&s[5], "let", Style::Keyword), "{path}: {s:?}");
        }
    }
}

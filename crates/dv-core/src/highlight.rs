//! Fast lexical highlighter.
//!
//! A placeholder for tree-sitter: it produces a realistic number of colored spans per
//! line (keywords, strings, comments, numbers, types, calls) so UI prototypes pay a
//! realistic rendering cost. Only non-plain spans are emitted.

use crate::model::{Diff, LineKind};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Style {
    Keyword = 1,
    String = 2,
    Comment = 3,
    Number = 4,
    Type = 5,
    Function = 6,
    Property = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// Byte offset within the line text.
    pub start: u32,
    pub end: u32,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Script,
    Json,
    Css,
    Markup,
    Yaml,
    Toml,
    Python,
    Go,
    Shell,
    C,
    Plain,
}

impl Lang {
    pub fn from_path(path: &str) -> Lang {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "rs" => Lang::Rust,
            "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "vue" | "svelte" => Lang::Script,
            "json" | "jsonc" | "json5" => Lang::Json,
            "css" | "scss" | "sass" | "less" | "pcss" => Lang::Css,
            "html" | "htm" | "xml" | "svg" | "md" | "mdx" => Lang::Markup,
            "yml" | "yaml" => Lang::Yaml,
            "toml" => Lang::Toml,
            "py" => Lang::Python,
            "go" => Lang::Go,
            "sh" | "bash" | "zsh" => Lang::Shell,
            "c" | "h" | "cc" | "cpp" | "hpp" | "m" | "mm" | "swift" | "java" | "kt" | "cs" => Lang::C,
            _ => Lang::Plain,
        }
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Lang::Rust => &["as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while"],
            Lang::Script => &["as", "async", "await", "break", "case", "catch", "class", "const", "continue", "default", "delete", "do", "else", "enum", "export", "extends", "false", "finally", "for", "from", "function", "if", "implements", "import", "in", "instanceof", "interface", "let", "new", "null", "of", "private", "protected", "public", "readonly", "return", "static", "super", "switch", "this", "throw", "true", "try", "type", "typeof", "undefined", "var", "void", "while", "yield"],
            Lang::Python => &["and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "False", "finally", "for", "from", "if", "import", "in", "is", "lambda", "None", "not", "or", "pass", "raise", "return", "True", "try", "while", "with", "yield"],
            Lang::Go => &["break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough", "for", "func", "go", "goto", "if", "import", "interface", "map", "package", "range", "return", "select", "struct", "switch", "type", "var", "nil", "true", "false"],
            Lang::Shell => &["if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case", "esac", "function", "return", "export", "local"],
            Lang::C => &["auto", "break", "case", "char", "class", "const", "continue", "default", "do", "double", "else", "enum", "extern", "final", "float", "for", "func", "if", "import", "int", "let", "long", "new", "nil", "null", "private", "protected", "public", "return", "self", "short", "static", "struct", "switch", "this", "true", "false", "typedef", "var", "void", "while"],
            Lang::Json | Lang::Yaml | Lang::Toml => &["true", "false", "null"],
            Lang::Css => &["important", "media", "import", "keyframes"],
            Lang::Markup | Lang::Plain => &[],
        }
    }

    fn line_comment(self) -> Option<&'static str> {
        match self {
            Lang::Rust | Lang::Script | Lang::Go | Lang::C => Some("//"),
            Lang::Python | Lang::Yaml | Lang::Toml | Lang::Shell => Some("#"),
            _ => None,
        }
    }

    fn has_block_comments(self) -> bool {
        matches!(self, Lang::Rust | Lang::Script | Lang::Go | Lang::C | Lang::Css)
    }
}

/// Tokenizes one line. `in_block` carries `/* … */` state between lines of one side.
pub fn highlight_line(lang: Lang, text: &str, in_block: &mut bool, out: &mut Vec<Span>) {
    if lang == Lang::Plain {
        return;
    }
    let b = text.as_bytes();
    let n = b.len();
    let mut i = 0;
    let push = |out: &mut Vec<Span>, s: usize, e: usize, style: Style| {
        if e > s {
            out.push(Span { start: s as u32, end: e as u32, style });
        }
    };
    if *in_block {
        match find(b, 0, b"*/") {
            Some(e) => {
                push(out, 0, e + 2, Style::Comment);
                *in_block = false;
                i = e + 2;
            }
            None => {
                push(out, 0, n, Style::Comment);
                return;
            }
        }
    }
    let kws = lang.keywords();
    let lc = lang.line_comment().map(str::as_bytes);
    while i < n {
        let c = b[i];
        if let Some(lc) = lc
            && b[i..].starts_with(lc)
            && (lc != b"#" || i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t')
        {
            push(out, i, n, Style::Comment);
            return;
        }
        if lang.has_block_comments() && b[i..].starts_with(b"/*") {
            match find(b, i + 2, b"*/") {
                Some(e) => {
                    push(out, i, e + 2, Style::Comment);
                    i = e + 2;
                    continue;
                }
                None => {
                    push(out, i, n, Style::Comment);
                    *in_block = true;
                    return;
                }
            }
        }
        if c == b'"' || c == b'\'' || (c == b'`' && lang == Lang::Script) {
            let s = i;
            i += 1;
            while i < n && b[i] != c {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(n);
            // JSON/YAML keys read as properties, values as strings.
            let after = b[i..].iter().find(|&&x| x != b' ');
            let style = if matches!(lang, Lang::Json | Lang::Yaml) && after == Some(&b':') { Style::Property } else { Style::String };
            push(out, s, i, style);
            continue;
        }
        if c.is_ascii_digit() && (i == 0 || !is_ident(b[i - 1])) {
            let s = i;
            while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'.' || b[i] == b'_') {
                i += 1;
            }
            push(out, s, i, Style::Number);
            continue;
        }
        if is_ident_start(c) {
            let s = i;
            while i < n && is_ident(b[i]) {
                i += 1;
            }
            let word = &text[s..i];
            if kws.contains(&word) {
                push(out, s, i, Style::Keyword);
            } else if b.get(i) == Some(&b'(') {
                push(out, s, i, Style::Function);
            } else if c.is_ascii_uppercase() && word.len() > 1 {
                push(out, s, i, Style::Type);
            } else if (matches!(lang, Lang::Yaml | Lang::Toml | Lang::Css) && b[i..].iter().find(|&&x| x != b' ') == Some(&b':'))
                || (s > 0 && b[s - 1] == b'.' && lang != Lang::Plain)
            {
                push(out, s, i, Style::Property);
            }
            continue;
        }
        // Skip non-ASCII and punctuation (char-boundary safe: continuation bytes are skipped too).
        i += 1;
    }
}

fn find(h: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    h.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'$'
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

/// Spans for every line of `diff`: `spans[index[i]..index[i + 1]]` belong to line `i`.
pub struct Highlights {
    /// Spans of all lines, line after line.
    pub spans: Vec<Span>,
    /// Start of each line's spans in `spans`, plus the end.
    pub index: Vec<u32>,
}

impl Highlights {
    /// Spans of line `i`.
    pub fn line(&self, i: usize) -> &[Span] {
        &self.spans[self.index[i] as usize..self.index[i + 1] as usize]
    }

    /// Highlights `text` as a new last line, carrying `/* … */` state in `in_block`.
    pub fn push_line(&mut self, lang: Lang, text: &str, in_block: &mut bool) {
        highlight_line(lang, text, in_block, &mut self.spans);
        self.index.push(self.spans.len() as u32);
    }
}

/// Highlights all files in parallel. The old and new side of each hunk keep separate
/// block-comment state; context lines advance both.
pub fn highlight_diff(diff: &Diff) -> Highlights {
    let per_file: Vec<(u32, Vec<Span>, Vec<u32>)> = diff
        .files
        .par_iter()
        .map(|f| {
            let lang = Lang::from_path(f.path());
            let range = f.line_range();
            let mut spans = Vec::new();
            let mut counts = Vec::with_capacity((range.end - range.start) as usize);
            for h in &f.hunks {
                let (mut old_block, mut new_block) = (false, false);
                for li in h.lines.clone() {
                    let line = &diff.lines[li as usize];
                    let before = spans.len();
                    let text = diff.line_text(line);
                    match line.kind {
                        LineKind::Context => {
                            highlight_line(lang, text, &mut new_block, &mut spans);
                            old_block = new_block;
                        }
                        LineKind::Added => highlight_line(lang, text, &mut new_block, &mut spans),
                        LineKind::Removed => highlight_line(lang, text, &mut old_block, &mut spans),
                        LineKind::NoNewline => {}
                    }
                    counts.push((spans.len() - before) as u32);
                }
            }
            (range.start, spans, counts)
        })
        .collect();

    let mut spans = Vec::with_capacity(per_file.iter().map(|p| p.1.len()).sum());
    let mut index = Vec::with_capacity(diff.lines.len() + 1);
    index.push(0u32);
    let mut next_line = 0u32;
    for (start, s, counts) in per_file {
        // Lines not covered by any file (none in practice) get no spans.
        while next_line < start {
            index.push(spans.len() as u32);
            next_line += 1;
        }
        let mut at = spans.len() as u32;
        spans.extend(s);
        for c in counts {
            at += c;
            index.push(at);
            next_line += 1;
        }
    }
    while index.len() < diff.lines.len() + 1 {
        index.push(spans.len() as u32);
    }
    Highlights { spans, index }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(lang: Lang, text: &str) -> Vec<(String, Style)> {
        let mut out = Vec::new();
        let mut blk = false;
        highlight_line(lang, text, &mut blk, &mut out);
        out.iter().map(|s| (text[s.start as usize..s.end as usize].to_owned(), s.style)).collect()
    }

    #[test]
    fn script_line() {
        assert_eq!(
            styles(Lang::Script, "const fmt = new Intl.NumberFormat('en', 2); // cached"),
            vec![
                ("const".into(), Style::Keyword),
                ("new".into(), Style::Keyword),
                ("Intl".into(), Style::Type),
                ("NumberFormat".into(), Style::Function),
                ("'en'".into(), Style::String),
                ("2".into(), Style::Number),
                ("// cached".into(), Style::Comment),
            ]
        );
    }

    #[test]
    fn block_comment_spans_lines() {
        let mut blk = false;
        let mut out = Vec::new();
        highlight_line(Lang::Rust, "let a = 1; /* start", &mut blk, &mut out);
        assert!(blk);
        out.clear();
        highlight_line(Lang::Rust, "still */ fn x()", &mut blk, &mut out);
        assert!(!blk);
        assert_eq!(out[0].style, Style::Comment);
        assert_eq!(out.last().unwrap().style, Style::Function);
    }

    #[test]
    fn unicode_does_not_panic() {
        let _ = styles(Lang::Script, "const s = 'héllo wörld ✓'; ünïcode(1)");
    }

    #[test]
    fn index_covers_every_line() {
        let d = crate::parse::parse(b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,2 +1,2 @@\n const a = 1;\n-let b = 'x';\n+let b = 'y';\ndiff --git a/b.txt b/b.txt\n--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-x\n+y\n").unwrap();
        let h = highlight_diff(&d);
        assert_eq!(h.index.len(), d.lines.len() + 1);
        assert_eq!(h.line(0).len(), 2);
        assert!(h.line(3).is_empty());
    }
}

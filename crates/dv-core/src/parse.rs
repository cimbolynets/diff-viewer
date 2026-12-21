//! Parser for `git diff` patch output (unified format with git's extended headers).

use crate::model::{Diff, FileDiff, FileStatus, Hunk, Line, LineKind};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("line {line}: malformed hunk header")]
    BadHunkHeader { line: usize },
    #[error("line {line}: hunk content outside of a file")]
    HunkOutsideFile { line: usize },
    #[error("over 4 GB of text: too large to show")]
    TooLarge,
}

/// Text a diff can hold: its lines point into it with `u32` offsets.
pub const MAX_TEXT: usize = u32::MAX as usize;

/// Parses the output of `git diff` (with `a/` and `b/` prefixes).
pub fn parse(input: &[u8]) -> Result<Diff, ParseError> {
    parse_within(input, MAX_TEXT)
}

/// Whether `diff` can take `text` more bytes of text and `lines` more lines, holding at most
/// `max` of each.
pub(crate) fn has_room(diff: &Diff, text: usize, lines: usize, max: usize) -> bool {
    diff.text.len().saturating_add(text) <= max && diff.lines.len().saturating_add(lines) <= max
}

/// [`parse`], holding at most `max` bytes of text and lines.
fn parse_within(input: &[u8], max: usize) -> Result<Diff, ParseError> {
    let mut diff = Diff::default();
    diff.text.reserve(input.len());
    let mut file: Option<FileDiff> = None;
    // Remaining old/new lines in the current hunk; both zero means "not in a hunk".
    let mut old_left = 0u32;
    let mut new_left = 0u32;
    let mut old_no = 0u32;
    let mut new_no = 0u32;

    let mut lines = input.split(|&b| b == b'\n').enumerate().peekable();
    while let Some((idx, raw)) = lines.next() {
        // `split` yields one trailing empty slice for input ending in '\n'.
        if raw.is_empty() && lines.peek().is_none() {
            break;
        }
        let (raw, cr) = raw.strip_suffix(b"\r").map_or((raw, false), |r| (r, true));

        if old_left > 0 || new_left > 0 {
            let Some(f) = file.as_mut() else {
                return Err(ParseError::HunkOutsideFile { line: idx + 1 });
            };
            let (kind, body) = match raw.first() {
                Some(b' ') => (LineKind::Context, &raw[1..]),
                Some(b'+') => (LineKind::Added, &raw[1..]),
                Some(b'-') => (LineKind::Removed, &raw[1..]),
                Some(b'\\') => (LineKind::NoNewline, &raw[1..]),
                // Some tools strip the single space of empty context lines.
                None => (LineKind::Context, raw),
                Some(_) => {
                    // Malformed: the hunk is shorter than its header claims. Stop the hunk
                    // and re-process this line as a header line.
                    old_left = 0;
                    new_left = 0;
                    handle_header_line(raw, idx, &mut diff, &mut file, &mut old_left, &mut new_left, &mut old_no, &mut new_no, max)?;
                    continue;
                }
            };
            // More lines than the header has room for: past what a line number holds.
            let next = |no: u32| no.checked_add(1).ok_or(ParseError::BadHunkHeader { line: idx + 1 });
            let (o, n) = match kind {
                LineKind::Context => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                    let at = (old_no, new_no);
                    (old_no, new_no) = (next(old_no)?, next(new_no)?);
                    at
                }
                LineKind::Removed => {
                    old_left = old_left.saturating_sub(1);
                    let at = (old_no, 0);
                    old_no = next(old_no)?;
                    f.deletions += 1;
                    at
                }
                LineKind::Added => {
                    new_left = new_left.saturating_sub(1);
                    let at = (0, new_no);
                    new_no = next(new_no)?;
                    f.additions += 1;
                    at
                }
                LineKind::NoNewline => (0, 0),
            };
            push_line(&mut diff, f, kind, o, n, body, cr, max)?;
            // A "\ No newline" marker may follow the hunk's last line.
            if old_left == 0
                && new_left == 0
                && let Some((_, next)) = lines.peek()
                && next.first() == Some(&b'\\')
            {
                let (_, next) = lines.next().unwrap();
                let next = next.strip_suffix(b"\r").unwrap_or(next);
                push_line(&mut diff, f, LineKind::NoNewline, 0, 0, &next[1..], false, max)?;
            }
            continue;
        }

        handle_header_line(raw, idx, &mut diff, &mut file, &mut old_left, &mut new_left, &mut old_no, &mut new_no, max)?;
    }
    if let Some(f) = file.take() {
        diff.files.push(finish_file(f));
    }
    Ok(diff)
}

#[allow(clippy::too_many_arguments)]
fn handle_header_line(
    raw: &[u8],
    idx: usize,
    diff: &mut Diff,
    file: &mut Option<FileDiff>,
    old_left: &mut u32,
    new_left: &mut u32,
    old_no: &mut u32,
    new_no: &mut u32,
    max: usize,
) -> Result<(), ParseError> {
    let line = text_of(raw);
    if let Some(rest) = line.strip_prefix("diff --git ") {
        if let Some(f) = file.take() {
            diff.files.push(finish_file(f));
        }
        let (a, b) = split_git_header_paths(rest);
        *file = Some(FileDiff {
            old_path: a,
            new_path: b,
            status: FileStatus::Modified,
            binary: false,
            similarity: None,
            old_mode: None,
            new_mode: None,
            index: None,
            hunks: Vec::new(),
            additions: 0,
            deletions: 0,
        });
        return Ok(());
    }
    let Some(f) = file.as_mut() else {
        // Preamble before the first file (e.g. `git show` commit header): ignore.
        return Ok(());
    };
    if let Some(rest) = line.strip_prefix("@@ ") {
        let (h, section) = parse_hunk_header(rest).ok_or(ParseError::BadHunkHeader { line: idx + 1 })?;
        if !has_room(diff, section.len(), 0, max) {
            return Err(ParseError::TooLarge);
        }
        let s = diff.text.len() as u32;
        diff.text.push_str(section);
        let e = diff.text.len() as u32;
        let start = diff.lines.len() as u32;
        f.hunks.push(Hunk {
            old_start: h.0,
            old_count: h.1,
            new_start: h.2,
            new_count: h.3,
            section: s..e,
            lines: start..start,
        });
        *old_left = h.1;
        *new_left = h.3;
        *old_no = h.0.max(1);
        *new_no = h.2.max(1);
        if h.1 == 0 {
            *old_no = h.0 + 1;
        }
        if h.3 == 0 {
            *new_no = h.2 + 1;
        }
    } else if let Some(p) = line.strip_prefix("--- ") {
        f.old_path = parse_patch_path(p, "a/");
    } else if let Some(p) = line.strip_prefix("+++ ") {
        f.new_path = parse_patch_path(p, "b/");
    } else if line.starts_with("new file mode ") {
        f.status = FileStatus::Added;
        f.new_mode = line.strip_prefix("new file mode ").map(str::to_owned);
    } else if line.starts_with("deleted file mode ") {
        f.status = FileStatus::Deleted;
        f.old_mode = line.strip_prefix("deleted file mode ").map(str::to_owned);
    } else if let Some(i) = line.strip_prefix("index ") {
        f.index = i.split(' ').next().map(str::to_owned);
    } else if let Some(m) = line.strip_prefix("old mode ") {
        f.old_mode = Some(m.to_owned());
    } else if let Some(m) = line.strip_prefix("new mode ") {
        f.new_mode = Some(m.to_owned());
    } else if let Some(p) = line.strip_prefix("rename from ") {
        f.status = FileStatus::Renamed;
        f.old_path = Some(unquote(p));
    } else if let Some(p) = line.strip_prefix("rename to ") {
        f.status = FileStatus::Renamed;
        f.new_path = Some(unquote(p));
    } else if let Some(p) = line.strip_prefix("copy from ") {
        f.status = FileStatus::Copied;
        f.old_path = Some(unquote(p));
    } else if let Some(p) = line.strip_prefix("copy to ") {
        f.status = FileStatus::Copied;
        f.new_path = Some(unquote(p));
    } else if let Some(p) = line.strip_prefix("similarity index ") {
        f.similarity = p.trim_end_matches('%').parse().ok();
    } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
        f.binary = true;
    }
    Ok(())
}

/// `bytes` as text: as they are when UTF-8 (the usual case, checked fastest that way), else with
/// each byte that isn't as `�`.
fn text_of(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(s) => std::borrow::Cow::Borrowed(s),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

#[allow(clippy::too_many_arguments)]
fn push_line(diff: &mut Diff, f: &mut FileDiff, kind: LineKind, old_no: u32, new_no: u32, body: &[u8], cr: bool, max: usize) -> Result<(), ParseError> {
    let text = text_of(body);
    if !has_room(diff, text.len(), 1, max) {
        return Err(ParseError::TooLarge);
    }
    let s = diff.text.len() as u32;
    diff.text.push_str(&text);
    let e = diff.text.len() as u32;
    diff.lines.push(Line { kind, old_no, new_no, text: s..e, cr });
    if let Some(h) = f.hunks.last_mut() {
        h.lines.end = diff.lines.len() as u32;
    }
    Ok(())
}

fn finish_file(mut f: FileDiff) -> FileDiff {
    if f.old_path.is_none() && f.status == FileStatus::Modified {
        f.status = FileStatus::Added;
    }
    if f.new_path.is_none() && f.status == FileStatus::Modified {
        f.status = FileStatus::Deleted;
    }
    match f.status {
        FileStatus::Added => f.old_path = None,
        FileStatus::Deleted => f.new_path = None,
        _ => {}
    }
    f
}

/// Parses `-a,b +c,d @@ section` (the part after the first `@@ `).
/// Old start and count, new start and count.
type HunkRanges = (u32, u32, u32, u32);

fn parse_hunk_header(rest: &str) -> Option<(HunkRanges, &str)> {
    let end = rest.find(" @@")?;
    let (ranges, tail) = rest.split_at(end);
    let section = tail[3..].strip_prefix(' ').unwrap_or(&tail[3..]);
    let mut it = ranges.split(' ');
    let old = it.next()?.strip_prefix('-')?;
    let new = it.next()?.strip_prefix('+')?;
    let (a, b) = parse_range(old)?;
    let (c, d) = parse_range(new)?;
    Some(((a, b, c, d), section))
}

/// A hunk's start and count: lines past what a line number holds aren't. The line after an
/// empty side is `start + 1`.
fn parse_range(s: &str) -> Option<(u32, u32)> {
    let (start, count): (u32, u32) = match s.split_once(',') {
        Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        None => (s.parse().ok()?, 1),
    };
    start.checked_add(count.max(1)).map(|_| (start, count))
}

/// Path from a `---`/`+++` line: `/dev/null`, `a/path`, or a quoted `"a/pa\"th"`.
/// git appends a tab after names containing spaces.
fn parse_patch_path(p: &str, prefix: &str) -> Option<String> {
    let p = p.strip_suffix('\t').unwrap_or(p);
    if p == "/dev/null" {
        return None;
    }
    let p = unquote(p);
    Some(p.strip_prefix(prefix).map(str::to_owned).unwrap_or(p))
}

/// Best-effort split of `a/x b/y` from the `diff --git` line. Only used until the
/// `---`/`+++` or `rename` headers give the exact paths (binary and mode-only changes
/// have neither, and there the two paths are equal).
fn split_git_header_paths(rest: &str) -> (Option<String>, Option<String>) {
    if rest.starts_with('"') {
        let (a, tail) = take_quoted(rest);
        let b = unquote(tail.trim_start());
        return (
            Some(a.strip_prefix("a/").unwrap_or(&a).to_owned()),
            Some(b.strip_prefix("b/").unwrap_or(&b).to_owned()),
        );
    }
    let body = rest.strip_prefix("a/").unwrap_or(rest);
    // Equal paths: "x b/x" → the split point is in the middle.
    let n = body.len();
    if n > 3 && (n - 3).is_multiple_of(2) {
        let half = (n - 3) / 2;
        if body.is_char_boundary(half) && body[half..].starts_with(" b/") && body[..half] == body[half + 3..] {
            let p = body[..half].to_owned();
            return (Some(p.clone()), Some(p));
        }
    }
    match body.find(" b/") {
        Some(i) => (Some(body[..i].to_owned()), Some(unquote(&body[i + 3..]))),
        None => (Some(body.to_owned()), Some(body.to_owned())),
    }
}

fn take_quoted(s: &str) -> (String, &str) {
    let bytes = s.as_bytes();
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return (unquote(&s[..=i]), &s[i + 1..]),
            _ => i += 1,
        }
    }
    (unquote(s), "")
}

/// Undoes git's C-style path quoting (`"a\tb\303\251"` → `a<TAB>bé`).
pub fn unquote(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else {
        return s.to_owned();
    };
    let b = inner.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let c = b[i + 1];
        i += 2;
        match c {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'a' => out.push(7),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'v' => out.push(11),
            b'0'..=b'7' => {
                let mut v = (c - b'0') as u32;
                let mut k = 0;
                while k < 2 && i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                    v = v * 8 + (b[i] - b'0') as u32;
                    i += 1;
                    k += 1;
                }
                out.push(v as u8);
            }
            other => out.push(other),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_without_some_files_is_that_of_the_others() {
        let file = |name: &str, hunks: &str| format!("diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n{hunks}");
        let files = [
            file("a", "@@ -1,2 +1,2 @@ first\n one\n-two\n+2\n@@ -9 +9 @@ fn second()\n-nine\n+9\n"),
            file("b", "@@ -1 +1 @@\n-long as it is\n+short\n\\ No newline at end of file\n"),
            "diff --git a/mode b/mode\nold mode 100644\nnew mode 100755\n".to_owned(),
            file("d", "@@ -3,0 +4 @@ fn section()\n+é\n"),
        ];
        let all = parse(files.concat().as_bytes()).unwrap();
        // Each of them kept or not.
        for kept in 0..16 {
            let is_kept = |i: usize| kept >> i & 1 == 1;
            let index = |f: &FileDiff| ["a", "b", "mode", "d"].iter().position(|n| *n == f.path()).unwrap();
            let without = all.clone().without(|f| !is_kept(index(f)));
            let of: String = files.iter().enumerate().filter(|(i, _)| is_kept(*i)).map(|(_, f)| f.as_str()).collect();
            let alone = parse(of.as_bytes()).unwrap();
            assert_eq!((without.files, without.lines, without.text), (alone.files, alone.lines, alone.text), "{kept:04b}");
        }
    }

    #[test]
    fn line_numbers_past_a_u32_are_malformed() {
        let head = "diff --git a/a b/a\n--- a/a\n+++ b/a\n";
        let empty_sides = ["@@ -4294967295,0 +1 @@\n+x\n", "@@ -1 +4294967295,0 @@\n-x\n"];
        for hunk in ["@@ -4294967295,1 +4294967295,1 @@\n-old\n+new\n", "@@ -4294967294,1 +1,3 @@\n a\n-b\n+c\n"].into_iter().chain(empty_sides) {
            assert!(matches!(parse(format!("{head}{hunk}").as_bytes()), Err(ParseError::BadHunkHeader { .. })), "{hunk}");
        }
        assert!(parse(format!("{head}@@ -4294967294,1 +4294967294,1 @@\n-old\n+new\n").as_bytes()).is_ok());
    }

    fn texts(d: &Diff) -> Vec<(LineKind, u32, u32, String)> {
        d.lines.iter().map(|l| (l.kind, l.old_no, l.new_no, d.line_text(l).to_owned())).collect()
    }

    #[test]
    fn modified_file_with_two_hunks() {
        let src = b"diff --git a/src/a.rs b/src/a.rs\nindex 111..222 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@ fn main() {\n line one\n-old two\n+new two\n line three\n@@ -10,2 +10,3 @@\n ten\n+ten and a half\n eleven\n";
        let d = parse(src).unwrap();
        assert_eq!(d.files.len(), 1);
        let f = &d.files[0];
        assert_eq!(f.status, FileStatus::Modified);
        assert_eq!(f.path(), "src/a.rs");
        assert_eq!((f.additions, f.deletions), (2, 1));
        assert_eq!(f.hunks.len(), 2);
        assert_eq!(d.str_at(&f.hunks[0].section), "fn main() {");
        assert_eq!(
            texts(&d),
            vec![
                (LineKind::Context, 1, 1, "line one".into()),
                (LineKind::Removed, 2, 0, "old two".into()),
                (LineKind::Added, 0, 2, "new two".into()),
                (LineKind::Context, 3, 3, "line three".into()),
                (LineKind::Context, 10, 10, "ten".into()),
                (LineKind::Added, 0, 11, "ten and a half".into()),
                (LineKind::Context, 11, 12, "eleven".into()),
            ]
        );
        assert_eq!(f.hunks[1].lines, 4..7);
    }

    #[test]
    fn removed_line_that_looks_like_a_header_stays_in_the_hunk() {
        let src = b"diff --git a/x.md b/x.md\n--- a/x.md\n+++ b/x.md\n@@ -1,2 +1,2 @@\n--- not a header\n+++ not a header either\n-@@ nor this\n+diff --git also not\n";
        // Header claims 2/2 but there are 2 removed + 2 added lines: counts decide.
        let src2 = b"diff --git a/x.md b/x.md\n--- a/x.md\n+++ b/x.md\n@@ -1,2 +1,2 @@\n--- not a header\n-@@ nor this\n+++ not a header either\n+diff --git also not\n";
        let d = parse(src2).unwrap();
        assert_eq!(d.files.len(), 1);
        assert_eq!(
            texts(&d).iter().map(|t| (t.0, t.3.as_str())).collect::<Vec<_>>(),
            vec![
                (LineKind::Removed, "-- not a header"),
                (LineKind::Removed, "@@ nor this"),
                (LineKind::Added, "++ not a header either"),
                (LineKind::Added, "diff --git also not"),
            ]
        );
        let _ = src;
    }

    #[test]
    fn added_deleted_renamed_binary_and_mode_change() {
        let src = b"diff --git a/new.txt b/new.txt\nnew file mode 100644\nindex 0000000..e69de29\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+a\n+b\ndiff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\ndiff --git a/old name.ts b/new name.ts\nsimilarity index 92%\nrename from old name.ts\nrename to new name.ts\n--- a/old name.ts\t\n+++ b/new name.ts\t\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/img.png b/img.png\nindex 1..2 100644\nBinary files a/img.png and b/img.png differ\ndiff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
        let d = parse(src).unwrap();
        let f: Vec<_> = d.files.iter().map(|f| (f.status, f.old_path.clone(), f.new_path.clone())).collect();
        assert_eq!(
            f,
            vec![
                (FileStatus::Added, None, Some("new.txt".into())),
                (FileStatus::Deleted, Some("gone.txt".into()), None),
                (FileStatus::Renamed, Some("old name.ts".into()), Some("new name.ts".into())),
                (FileStatus::Modified, Some("img.png".into()), Some("img.png".into())),
                (FileStatus::Modified, Some("run.sh".into()), Some("run.sh".into())),
            ]
        );
        assert_eq!(d.files[0].lines_numbers(&d), vec![(0, 1), (0, 2)]);
        assert_eq!(d.files[1].lines_numbers(&d), vec![(1, 0)]);
        assert_eq!(d.files[2].similarity, Some(92));
        assert!(d.files[3].binary);
        assert_eq!(d.files[4].new_mode.as_deref(), Some("100755"));
        let index: Vec<_> = d.files.iter().map(|f| f.index.as_deref()).collect();
        assert_eq!(index, [Some("0000000..e69de29"), None, None, Some("1..2"), None]);
    }

    #[test]
    fn no_newline_markers_and_crlf() {
        let src = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\r\n\\ No newline at end of file\n+y\r\n\\ No newline at end of file\n";
        assert!(!parse(src).unwrap().mixed_endings(0), "both sides have them");
        let d = parse(src).unwrap();
        assert_eq!(
            texts(&d).iter().map(|t| (t.0, t.3.as_str())).collect::<Vec<_>>(),
            vec![
                (LineKind::Removed, "x"),
                (LineKind::NoNewline, " No newline at end of file"),
                (LineKind::Added, "y"),
                (LineKind::NoNewline, " No newline at end of file"),
            ]
        );
    }

    #[test]
    fn quoted_paths() {
        assert_eq!(unquote("\"a\\tb\\303\\251\\\"\""), "a\tbé\"");
        let src = b"diff --git \"a/sp\\303\\251cial.txt\" \"b/sp\\303\\251cial.txt\"\n--- \"a/sp\\303\\251cial.txt\"\n+++ \"b/sp\\303\\251cial.txt\"\n@@ -1 +1 @@\n-a\n+b\n";
        let d = parse(src).unwrap();
        assert_eq!(d.files[0].path(), "spécial.txt");
    }

    #[test]
    fn git_header_with_spaces_and_equal_paths() {
        assert_eq!(split_git_header_paths("a/x b/y b/x b/y"), (Some("x b/y".into()), Some("x b/y".into())));
        assert_eq!(split_git_header_paths("a/one.txt b/two.txt"), (Some("one.txt".into()), Some("two.txt".into())));
    }

    #[test]
    fn invalid_utf8_is_replaced_not_rejected() {
        let mut src = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-caf".to_vec();
        src.extend_from_slice(&[0xe9, b'\n']);
        src.extend_from_slice(b"+cafe\n");
        let d = parse(&src).unwrap();
        assert_eq!(d.line_text(&d.lines[0]), "caf\u{fffd}");
    }

    #[test]
    fn a_diff_past_what_its_offsets_reach_is_too_large() {
        let patch = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@ f()\n-aaaa\n+bbbb\n";
        assert!(parse_within(patch, 100).is_ok());
        // Text that can grow threefold (invalid UTF-8) counts as such.
        assert!(matches!(parse_within(patch, 10), Err(ParseError::TooLarge)));
        assert!(matches!(parse_within(b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-\xff\n+b\n", 3), Err(ParseError::TooLarge)));
    }

    #[test]
    fn bad_hunk_header_is_an_error() {
        let src = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ nonsense @@\n";
        assert_eq!(parse(src), Err(ParseError::BadHunkHeader { line: 4 }));
    }

    impl FileDiff {
        fn lines_numbers(&self, d: &Diff) -> Vec<(u32, u32)> {
            let r = self.line_range();
            d.lines[r.start as usize..r.end as usize].iter().map(|l| (l.old_no, l.new_no)).collect()
        }
    }

    impl PartialEq for Diff {
        fn eq(&self, o: &Self) -> bool {
            self.files == o.files && self.lines == o.lines && self.text == o.text
        }
    }

    /// A changed line ending is the only change there may be.
    #[test]
    fn line_endings_that_differ_are_known() {
        let file = |old: &str, new: &str| format!("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n same\r\n-{old}\n+{new}\n");
        let of = |old, new| parse(file(old, new).as_bytes()).unwrap();
        let d = of("foo", "foo\r");
        assert_eq!(d.lines.iter().map(|l| (d.line_text(l), l.cr)).collect::<Vec<_>>(), [("same", true), ("foo", false), ("foo", true)]);
        assert!(d.mixed_endings(0));
        assert!(of("foo\r", "foo").mixed_endings(0));
        assert!(!of("foo\r", "bar\r").mixed_endings(0));
        assert!(!of("foo", "bar").mixed_endings(0));
    }
}

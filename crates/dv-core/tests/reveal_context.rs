mod common;

use common::*;
use dv_core::doc::{FileDisplay, NO_ROW};
use dv_core::highlight::Style;
use dv_core::model::LineKind;
use dv_core::search::{SearchOptions, search};
use dv_core::worddiff;
use dv_core::{DiffDocument, DiffSpec, Layout, Repo, RowKind, parse};

fn old_line(i: u32) -> String {
    format!("const v{i} = {i};")
}

/// Old: 30 lines. New (31 lines): line 5 removed; line 15 changed and two lines added after it.
/// With 2 lines of context the diff has hunks `-3,5 +3,4` and `-13,5 +12,7`, which leave
/// new-side lines 1-2, 7-11 and 19-31 hidden.
fn sides() -> (String, String) {
    let old: String = (1..=30).map(|i| old_line(i) + "\n").collect();
    let mut new = String::new();
    for i in 1..=30 {
        match i {
            5 => {}
            15 => new.push_str("let m15 = 15;\nlet x = 0;\nlet y = 0;\n"),
            _ => new.push_str(&(old_line(i) + "\n")),
        }
    }
    (old, new)
}

/// The document of `sides()` for x.ts, and the new side's text as read back from the repository.
fn load(r: &std::path::Path) -> (DiffDocument, String) {
    let (old, new) = sides();
    write(r, "x.ts", old.as_bytes());
    let c1 = commit_all(r, "old", 1_000);
    write(r, "x.ts", new.as_bytes());
    let c2 = commit_all(r, "new", 2_000);
    let repo = Repo::new(r);
    let spec = DiffSpec { context: 2, ..DiffSpec::direct(&c1, &c2) };
    let (doc, _) = DiffDocument::load(&repo, &spec).unwrap();
    let text = String::from_utf8(repo.read_file(Some(&c2), "x.ts").unwrap().unwrap()).unwrap();
    assert_eq!(text, new);
    (doc, text)
}

/// (old_no, new_no) of the lines of all Line rows, in row order; split rows give the old side
/// then the new side.
fn numbers(d: &DiffDocument) -> (Vec<u32>, Vec<u32>) {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for r in d.rows.iter().filter(|r| r.kind == RowKind::Line) {
        let sides: Vec<u32> = if r.right == NO_ROW || r.right == r.index { vec![r.index] } else { vec![r.index, r.right] };
        for li in sides.into_iter().filter(|&l| l != NO_ROW) {
            let l = &d.diff.lines[li as usize];
            if l.old_no != 0 {
                old.push(l.old_no);
            }
            if l.new_no != 0 {
                new.push(l.new_no);
            }
        }
    }
    (old, new)
}

fn kinds(d: &DiffDocument) -> Vec<(RowKind, u32)> {
    d.rows.iter().map(|r| (r.kind, r.index)).collect()
}

#[test]
fn hidden_lines_of_each_gap() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (d, _) = load(&r);
    let h = &d.diff.files[0].hunks;
    assert_eq!((h[0].old_start, h[0].old_count, h[0].new_start, h[0].new_count), (3, 5, 3, 4));
    assert_eq!((h[1].old_start, h[1].old_count, h[1].new_start, h[1].new_count), (13, 5, 12, 7));
    assert_eq!(d.hidden_lines(0, 0, None), Some(1..=2));
    assert_eq!(d.hidden_lines(0, 1, None), Some(7..=11));
    assert_eq!(d.hidden_lines(0, 2, None), None);
    assert_eq!(d.hidden_lines(0, 2, Some(31)), Some(19..=31));
    assert_eq!(d.hidden_lines(0, 2, Some(18)), None);
    assert_eq!(d.hidden_lines(0, 3, Some(31)), None);
}

#[test]
fn reveals_every_gap_in_place_with_both_line_numbers() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (mut d, text) = load(&r);
    let patch_lines = d.diff.lines.len() as u32;
    assert_eq!(patch_lines, 13);

    // Between the hunks, nearest to the second hunk first.
    assert_eq!(d.reveal_context(0, 1, &text, Some(2)), 2);
    assert_eq!(d.hidden_lines(0, 1, None), Some(7..=9));
    let l = &d.diff.lines[13];
    assert_eq!((l.kind, l.old_no, l.new_no, d.diff.line_text(l)), (LineKind::Context, 11, 10, "const v11 = 11;"));
    // The header is where lines are still hidden, and covers the ones shown below it.
    assert_eq!(kinds(&d)[6..10], [(RowKind::Line, 4), (RowKind::HunkHeader, 1), (RowKind::Line, 13), (RowKind::Line, 14)]);
    assert_eq!(d.hunk_label(&d.rows[7]), "@@ -11,7 +10,9 @@");
    assert_eq!(d.row_text(&d.rows[7]), "", "the function it was for is the hunk's");
    assert_eq!(d.line_row(13), Some(8));
    assert_eq!(d.line_row(14), Some(9));
    assert_eq!(d.file_of_line(14), 0);

    // The rest of that gap goes above the first batch; nothing is hidden, so the header is
    // the hunk's own again.
    assert_eq!(d.reveal_context(0, 1, &text, None), 3);
    assert_eq!(d.hidden_lines(0, 1, None), None);
    assert_eq!(d.reveal_context(0, 1, &text, None), 0);
    let lines = |ix: &[u32]| ix.iter().map(|&i| (RowKind::Line, i)).collect::<Vec<_>>();
    assert_eq!(kinds(&d)[7..12], lines(&[15, 16, 17, 13, 14]));
    assert_eq!(kinds(&d)[12], (RowKind::HunkHeader, 1));

    // Above the first hunk.
    assert_eq!(d.reveal_context(0, 0, &text, None), 2);
    assert_eq!(kinds(&d)[..4], [(RowKind::FileHeader, 0), (RowKind::Line, 18), (RowKind::Line, 19), (RowKind::HunkHeader, 0)]);
    assert_eq!(d.hidden_lines(0, 0, None), None);

    // After the last hunk, nearest to it first.
    assert_eq!(d.reveal_context(0, 2, &text, Some(5)), 5);
    assert_eq!(d.hidden_lines(0, 2, Some(31)), Some(24..=31));
    let l = &d.diff.lines[20];
    assert_eq!((l.old_no, l.new_no, d.diff.line_text(l)), (18, 19, "const v18 = 18;"));
    assert_eq!(d.reveal_context(0, 2, &text, None), 8);
    assert_eq!(d.hidden_lines(0, 2, Some(31)), None);
    assert_eq!(d.reveal_context(0, 2, &text, None), 0);
    assert_eq!(d.rows.last().map(|r| r.index), Some(d.diff.lines.len() as u32 - 1));

    // Now the whole file shows, in order, on both sides.
    let (old, new) = numbers(&d);
    assert_eq!(old, (1..=30).collect::<Vec<_>>());
    assert_eq!(new, (1..=31).collect::<Vec<_>>());
    let new_side: Vec<&str> = d
        .rows
        .iter()
        .filter(|r| r.kind == RowKind::Line && d.diff.lines[r.index as usize].new_no != 0)
        .map(|r| d.row_text(r))
        .collect();
    assert_eq!(new_side, text.lines().collect::<Vec<_>>());
    for li in patch_lines..d.diff.lines.len() as u32 {
        assert_eq!(d.file_of_line(li), 0);
        let row = d.line_row(li).unwrap();
        assert_eq!(d.rows[row as usize].index, li);
    }

    // Split shows the same lines on both sides; switching back restores the unified rows.
    let unified = d.rows.clone();
    d.set_layout(Layout::Split);
    assert_eq!(numbers(&d), (old, new));
    for li in patch_lines..d.diff.lines.len() as u32 {
        let r = d.rows[d.line_row(li).unwrap() as usize];
        assert_eq!((r.index, r.right), (li, li));
    }
    d.set_layout(Layout::Unified);
    assert_eq!(d.rows, unified);
}

#[test]
fn reveals_in_split_and_keeps_them_across_layouts() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (mut d, text) = load(&r);
    d.set_layout(Layout::Split);
    assert_eq!(d.reveal_context(0, 1, &text, Some(1)), 1);
    let row = d.line_row(13).unwrap() as usize;
    assert_eq!((d.rows[row].index, d.rows[row].right), (13, 13));
    assert_eq!((d.rows[row - 1].kind, d.rows[row - 1].index), (RowKind::HunkHeader, 1));
    d.set_layout(Layout::Unified);
    let row = d.line_row(13).unwrap() as usize;
    assert_eq!((d.rows[row].index, d.rows[row].right), (13, NO_ROW));
    assert_eq!(d.hidden_lines(0, 1, None), Some(7..=10));
}

#[test]
fn folded_files_keep_revealed_lines_for_later() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (mut d, text) = load(&r);
    d.set_folded(0, true);
    assert_eq!(d.reveal_context(0, 0, &text, None), 2);
    assert_eq!(d.rows.len(), 1);
    assert_eq!(d.line_row(13), None);
    assert_eq!(d.reveal_line(13), Some(1));
    assert_eq!(d.display(0), FileDisplay::Lines);
}

#[test]
fn text_shorter_than_the_hunks_claim() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (mut d, text) = load(&r);
    let first = |n: usize| text.lines().take(n).map(|l| l.to_owned() + "\n").collect::<String>();
    // Line 11, next to the second hunk, is missing: nothing to show there.
    assert_eq!(d.reveal_context(0, 1, &first(9), None), 0);
    assert_eq!(d.reveal_context(0, 1, "", None), 0);
    // After the last hunk: what exists.
    assert_eq!(d.hidden_lines(0, 2, Some(25)), Some(19..=25));
    assert_eq!(d.reveal_context(0, 2, &first(25), None), 7);
    assert_eq!(d.reveal_context(0, 2, &first(10), None), 0);
    assert_eq!(d.reveal_context(0, 2, &text, None), 6);
    assert_eq!(numbers(&d).1.last(), Some(&31));
}

#[test]
fn crlf_and_a_missing_final_newline() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (mut d, text) = load(&r);
    let crlf = text.trim_end().replace('\n', "\r\n");
    assert_eq!(d.reveal_context(0, 2, &crlf, None), 13);
    assert_eq!(d.reveal_context(0, 0, &crlf, Some(1)), 1);
    let texts: Vec<&str> = (13..d.diff.lines.len()).map(|i| d.diff.line_text(&d.diff.lines[i])).collect();
    assert_eq!(texts[0], "const v18 = 18;");
    assert_eq!(texts[12], "const v30 = 30;");
    assert_eq!(texts[13], "const v2 = 2;");
    assert!(texts.iter().all(|t| !t.contains('\r')));
}

#[test]
fn revealed_lines_are_highlighted_but_not_searched() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let (mut d, text) = load(&r);
    let before = search(&d, "const", SearchOptions::default()).unwrap().matches.len();
    assert_eq!(d.reveal_context(0, 1, &text, None), 5);
    assert_eq!(d.reveal_context(0, 2, &text, None), 13);
    assert_eq!(d.highlights.len(), d.diff.lines.len());
    assert_eq!(d.emphasis.len(), d.diff.lines.len());
    assert!(d.highlight_pending());
    assert!(d.highlights.line(13).is_empty(), "highlighted when asked");
    d.highlight_all();
    assert!(!d.highlight_pending());
    for li in 13..d.diff.lines.len() {
        assert_eq!(d.highlights.line(li).first().map(|s| s.style), Some(Style::Keyword), "line {li}");
        assert_eq!(d.emphasis[li], worddiff::NONE);
    }
    // Search covers the patch only.
    assert_eq!(search(&d, "const", SearchOptions::default()).unwrap().matches.len(), before);
    assert!(search(&d, "v9 ", SearchOptions::default()).unwrap().matches.is_empty());
}

/// a.ts (lines 0-2), three binary files, z.ts (lines 3-4).
const WITH_BINARIES: &[u8] = b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -10,2 +10,2 @@\n keep\n-a\n+b\ndiff --git a/b1.png b/b1.png\nBinary files a/b1.png and b/b1.png differ\ndiff --git a/b2.png b/b2.png\nBinary files a/b2.png and b/b2.png differ\ndiff --git a/b3.png b/b3.png\nBinary files a/b3.png and b/b3.png differ\ndiff --git a/z.ts b/z.ts\n--- a/z.ts\n+++ b/z.ts\n@@ -5 +5 @@\n-p\n+q\n";

#[test]
fn file_of_line_with_binaries_and_revealed_lines() {
    let mut d = DiffDocument::new(parse::parse(WITH_BINARIES).unwrap());
    let files: Vec<usize> = (0..5).map(|l| d.file_of_line(l)).collect();
    assert_eq!(files, [0, 0, 0, 4, 4]);
    let a: String = (1..=12).map(|i| format!("a{i}\n")).collect();
    let z: String = (1..=6).map(|i| format!("z{i}\n")).collect();
    assert_eq!(d.reveal_context(0, 0, &a, Some(3)), 3);
    assert_eq!(d.reveal_context(4, 1, &z, None), 1);
    assert_eq!(d.reveal_context(0, 0, &a, None), 6);
    assert_eq!(d.reveal_context(0, 1, &a, None), 1);
    let files: Vec<usize> = (5..d.diff.lines.len() as u32).map(|l| d.file_of_line(l)).collect();
    assert_eq!(files, [0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
    // The new numbers continue around z.ts's hunk; a.ts's last line is 12.
    assert_eq!(d.diff.lines[8].new_no, 6);
    assert_eq!(d.diff.lines[15].new_no, 12);
    // Binary files have no gaps.
    assert_eq!(d.hidden_lines(1, 0, Some(10)), None);
    assert_eq!(d.reveal_context(1, 0, &a, None), 0);
}

#[test]
fn added_and_deleted_files_have_no_gaps() {
    let src = b"diff --git a/new.ts b/new.ts\nnew file mode 100644\n--- /dev/null\n+++ b/new.ts\n@@ -0,0 +1,2 @@\n+a\n+b\ndiff --git a/old.ts b/old.ts\ndeleted file mode 100644\n--- a/old.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
    let mut d = DiffDocument::new(parse::parse(src).unwrap());
    for file in 0..2 {
        for gap in 0..2 {
            assert_eq!(d.hidden_lines(file, gap, Some(5)), None);
            assert_eq!(d.reveal_context(file, gap, "a\nb\nc\nd\ne\n", None), 0);
        }
    }
}

#[test]
fn a_whole_file_is_one_run_of_unchanged_lines() {
    let mut d = DiffDocument::of_file("src/generated/Cargo.lock", "a = 1\r\n\nlast");
    assert_eq!(kinds(&d), [(RowKind::FileHeader, 0), (RowKind::HunkHeader, 0), (RowKind::Line, 0), (RowKind::Line, 1), (RowKind::Line, 2)], "lines, not a card");
    assert_eq!(numbers(&d), (vec![1, 2, 3], vec![1, 2, 3]));
    assert_eq!((d.display_text(0), d.display_text(1), d.display_text(2)), ("a = 1", "", "last"));
    d.set_layout(Layout::Split);
    assert!(!d.split_file(0), "one column in split view too");
    let d = DiffDocument::of_file("empty.rs", "");
    assert!(d.diff.lines.is_empty() && d.rows.iter().all(|r| r.kind != RowKind::Line));
}

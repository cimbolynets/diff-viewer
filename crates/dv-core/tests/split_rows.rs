use dv_core::doc::{FileDisplay, NO_ROW};
use dv_core::{DiffDocument, Layout, Row, RowKind, parse};

const N: u32 = NO_ROW;

/// One hunk with every kind of run: context, 3 removed + 2 added, removed only, added only.
/// Lines: 0 c1, 1-3 r1-r3, 4-5 a1-a2, 6 c2, 7 r4, 8 c3, 9-10 a3-a4, 11 c4.
const RUNS: &[u8] = b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,8 +1,8 @@\n c1\n-r1\n-r2\n-r3\n+a1\n+a2\n c2\n-r4\n c3\n+a3\n+a4\n c4\n";

fn doc(src: &[u8]) -> DiffDocument {
    DiffDocument::new(parse::parse(src).unwrap())
}

/// (index, right) of every Line row.
fn pairs(d: &DiffDocument) -> Vec<(u32, u32)> {
    d.rows.iter().filter(|r| r.kind == RowKind::Line).map(|r| (r.index, r.right)).collect()
}

#[test]
fn unified_rows_have_no_right_side() {
    let d = doc(RUNS);
    assert_eq!(d.layout(), Layout::Unified);
    assert!(d.rows.iter().all(|r| r.right == N));
    assert_eq!(pairs(&d), (0..12).map(|i| (i, N)).collect::<Vec<_>>());
    assert_eq!(d.rows[2].line(), Some(0));
    assert_eq!(d.rows[0].line(), None);
}

#[test]
fn split_pairs_removed_and_added_runs() {
    let mut d = doc(RUNS);
    d.set_layout(Layout::Split);
    assert_eq!(d.layout(), Layout::Split);
    assert_eq!(
        pairs(&d),
        vec![(0, 0), (1, 4), (2, 5), (3, N), (6, 6), (7, N), (8, 8), (N, 9), (N, 10), (11, 11)]
    );
    // Headers keep their shape.
    assert_eq!((d.rows[0].kind, d.rows[0].right), (RowKind::FileHeader, N));
    assert_eq!((d.rows[1].kind, d.rows[1].index, d.rows[1].right), (RowKind::HunkHeader, 0, N));
    // Every line maps to its row, on either side.
    let rows: Vec<Option<u32>> = (0..12).map(|l| d.line_row(l)).collect();
    assert_eq!(rows, [2, 3, 4, 5, 3, 4, 6, 7, 8, 9, 10, 11].map(Some));
    // Text and kind of a split row: the old side, or the new side when there is none.
    let added_only = d.rows[9];
    assert_eq!(added_only.line(), Some(9));
    assert_eq!(d.row_text(&added_only), "a3");
    assert_eq!(d.line_kind(&added_only), Some(dv_core::model::LineKind::Added));
    assert_eq!(d.row_text(&d.rows[3]), "r1");
}

#[test]
fn no_newline_markers_sit_below_their_line_on_its_side() {
    // Both sides lose the newline: markers pair up.
    let both = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n keep\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
    let mut d = doc(both);
    d.set_layout(Layout::Split);
    assert_eq!(pairs(&d), vec![(0, 0), (1, 3), (2, 4)]);

    // Only the old side lacked it: its marker is paired with the next added line.
    let old_only = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1,2 @@\n-x\n\\ No newline at end of file\n+x\n+y\n";
    let mut d = doc(old_only);
    d.set_layout(Layout::Split);
    assert_eq!(pairs(&d), vec![(0, 2), (1, 3)]);

    // Only the new side lacks it.
    let new_only = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1 @@\n-x\n-y\n+z\n\\ No newline at end of file\n";
    let mut d = doc(new_only);
    d.set_layout(Layout::Split);
    assert_eq!(pairs(&d), vec![(0, 2), (1, 3)]);

    // After a context line the marker belongs to both sides.
    let context = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n-a\n+b\n end\n\\ No newline at end of file\n";
    let mut d = doc(context);
    d.set_layout(Layout::Split);
    assert_eq!(pairs(&d), vec![(0, 1), (2, 2), (3, 3)]);
    assert_eq!((0..4).map(|l| d.line_row(l)).collect::<Vec<_>>(), [2, 2, 3, 4].map(Some));
}

/// a.ts (lines), pnpm-lock.yaml (card), z.ts (lines). Display order: a.ts, pnpm-lock.yaml, z.ts.
const FILES: &[u8] = b"diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,2 +1,2 @@\n const a = 1;\n-let b = 'x';\n+let b = 'y';\ndiff --git a/pnpm-lock.yaml b/pnpm-lock.yaml\n--- a/pnpm-lock.yaml\n+++ b/pnpm-lock.yaml\n@@ -1 +1,2 @@\n-x\n+y\n+z\ndiff --git a/z.ts b/z.ts\n--- a/z.ts\n+++ b/z.ts\n@@ -1 +1 @@\n-p\n+q\n";

#[test]
fn folding_and_cards_in_split() {
    let mut d = doc(FILES);
    d.set_layout(Layout::Split);
    let kinds: Vec<(RowKind, u32)> = d.rows.iter().map(|r| (r.kind, r.file)).collect();
    assert_eq!(
        kinds,
        vec![
            (RowKind::FileHeader, 0),
            (RowKind::HunkHeader, 0),
            (RowKind::Line, 0),
            (RowKind::Line, 0),
            (RowKind::FileHeader, 1),
            (RowKind::Card, 1),
            (RowKind::FileHeader, 2),
            (RowKind::HunkHeader, 2),
            (RowKind::Line, 2),
        ]
    );
    // Lines hidden by the card have no row; revealing the new-side line opens the card.
    assert_eq!(d.line_row(5), None);
    let row = d.reveal_line(5).unwrap();
    assert!(d.is_card_open(1));
    assert_eq!((d.rows[row as usize].index, d.rows[row as usize].right), (N, 5));
    assert_eq!(pairs(&d)[2..], [(3, 4), (N, 5), (6, 7)]);
    // Folding hides both sides; revealing an old-side line unfolds.
    d.set_folded(2, true);
    assert_eq!(d.display(2), FileDisplay::Folded);
    assert_eq!((d.line_row(6), d.line_row(7)), (None, None));
    let row = d.reveal_line(6).unwrap();
    assert_eq!((d.rows[row as usize].index, d.rows[row as usize].right), (6, 7));
    assert_eq!(d.line_row(7), Some(row));
    d.set_all_folded(true);
    assert_eq!(d.rows.len(), 3);
}

#[test]
fn switching_layouts_keeps_folding_and_round_trips() {
    let mut d = doc(FILES);
    d.set_folded(2, true);
    d.set_card_open(1, true);
    let unified: Vec<Row> = d.rows.clone();
    let unified_lines: Vec<Option<u32>> = (0..d.diff.lines.len() as u32).map(|l| d.line_row(l)).collect();
    let headers = |d: &DiffDocument| d.rows.iter().filter(|r| r.kind != RowKind::Line).copied().collect::<Vec<_>>();
    let unified_headers = headers(&d);

    d.set_layout(Layout::Split);
    assert!(d.is_folded(2) && d.is_card_open(1));
    assert_eq!(headers(&d), unified_headers);
    assert_eq!(d.line_row(7), None);
    d.set_layout(Layout::Split);
    d.set_layout(Layout::Unified);
    assert_eq!(d.rows, unified);
    assert_eq!((0..d.diff.lines.len() as u32).map(|l| d.line_row(l)).collect::<Vec<_>>(), unified_lines);
}

//! Markdown shown as it reads: in the diff, and whole in a tab of its own.

use super::comments::{comment_on, leave, threads, write};
use super::*;
use crate::commits_view::Selection;
use crate::selection::{SelSide, row_text};
use dv_core::RowKind;
use dv_core::comments::Side;
use gpui::{Modifiers, MouseButton, Pixels, Point, point};

/// A guide of 40 sections of 4 lines, section 20 worded otherwise.
fn sections(changed: &str) -> String {
    let one = |i: usize| format!("## Part {i}\n\nWhat part {i} is about{}.\n\n", if i == 20 { changed } else { "" });
    (1..=40).map(one).collect()
}

const OLD: &str = "# Guide\n\nRetries happen three times, with a pause.\n\nSee [the reference](reference.md) or [the end](#the-end).\n\n* one\n* two\n\n```ts\n\tlet a = 1;\n```\n\n## The end\n\nDone.\n";
const NEW: &str = "# Guide\n\nRetries happen five times, with a pause.\n\nSee [the reference](reference.md) or [the end](#the-end).\n\n- one\n- two\n\n```ts\n\tlet a = 1;\n```\n\n## The end\n\nDone.\n";

fn repo() -> Fixture {
    let reference = "# Reference\n\nAll of it.\n".to_owned();
    Fixture::new(&[
        ("docs/guide.md", OLD.into(), NEW.into()),
        ("docs/long.md", sections(""), sections(", in short")),
        ("docs/reference.md", reference.clone(), reference),
        ("src/a.ts", "one\n".into(), "two\n".into()),
    ])
}

fn preview(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str) {
    review.update(cx, |r, cx| {
        let f = file_index(r, path);
        r.toggle_preview(f, cx)
    });
    cx.run_until_parked();
}

/// What each row of `path` says, on the new side where there are two.
fn says(r: &Review, path: &str) -> Vec<String> {
    let doc = r.shown.doc.as_ref().unwrap();
    let rows = crate::diff_pane::file_span(doc, file_index(r, path));
    let one = |row: usize| match doc.rows[row].kind {
        RowKind::Read => doc.said(row, true).or(doc.said(row, false)).map_or("~".to_owned(), |s| s.text.to_string()),
        RowKind::FileHeader => "#".to_owned(),
        _ => format!("line {}", row_text(doc, row, SelSide::Unified).unwrap_or_default()),
    };
    rows.map(one).collect()
}

/// The row of `path` that says `text`.
fn passage(r: &Review, path: &str, text: &str) -> usize {
    let doc = r.shown.doc.as_ref().unwrap();
    let mut rows = crate::diff_pane::file_span(doc, file_index(r, path));
    rows.find(|&row| [true, false].iter().any(|&new| doc.said(row, new).is_some_and(|s| s.text.contains(text)))).unwrap_or_else(|| panic!("no {text}: {:?}", says(r, path)))
}

/// Where the middle of `word` is drawn, in the passage of `path` that has it.
fn place(r: &Review, path: &str, word: &str, side: SelSide) -> Point<Pixels> {
    let row = passage(r, path, word);
    let at = r.shown.doc.as_ref().unwrap().said(row, side == SelSide::New).unwrap().text.find(word).unwrap();
    let b = r.read_boxes(row, side, &(at..at + word.len()))[0];
    let left = r.code_left(file_index(r, path), side);
    r.diff_scroll.bounds().origin + b.center() + point(px(left), px(r.shown.layout.top(row) - r.scroll_y()))
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

fn selected(r: &Review) -> String {
    r.shown.text_sel.as_ref().map(|s| crate::selection::selected_text(r.shown.doc.as_ref().unwrap(), s)).unwrap_or_default()
}

#[gpui::test]
fn p_shows_the_file_as_it_reads_and_its_lines_again(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let lines = review.read_with(cx, |r, _| says(r, "docs/guide.md"));
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "docs/guide.md"), cx));
    focus_diff(&review, cx);
    let header = |r: &Review| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file_index(r, "docs/guide.md")] as usize) - r.scroll_y();
    let was = review.read_with(cx, |r, _| header(r));
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let read = says(r, "docs/guide.md");
        assert_eq!(&read[..3], ["#", "Guide", "Retries happen three\u{2009}five times, with a pause."], "{read:?}");
        assert!(says(r, "docs/long.md").iter().skip(1).all(|s| s.starts_with("line") || s == "~"), "the other file isn't");
        assert_eq!(header(r), was, "its header stays where it was");
    });
    cx.simulate_keystrokes("p");
    review.read_with(cx, |r, _| assert_eq!(says(r, "docs/guide.md"), lines));

    review.update(cx, |r, cx| r.go_to_file(file_index(r, "src/a.ts"), cx));
    cx.simulate_keystrokes("p");
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("Only Markdown has a preview")));
}

#[gpui::test]
fn text_is_selected_and_copied_as_it_reads(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let at = |cx: &mut VisualTestContext, word: &str| review.read_with(cx, |r, _| place(r, "docs/guide.md", word, SelSide::Unified));
    let (from, to) = (at(cx, "Retries"), at(cx, "pause"));
    drag(cx, from, to);
    let half = review.read_with(cx, |r, _| selected(r));
    assert!(half.contains(" happen five times, with a ") && !half.contains("three"), "what is struck out isn't copied: {half:?}");

    // A word, and the block.
    let word = |cx: &mut VisualTestContext, word: &str, n: usize| {
        let position = at(cx, word);
        cx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: n, first_mouse: false });
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    };
    word(cx, "happen", 2);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-c");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("happen"));
    word(cx, "three", 2);
    review.read_with(cx, |r, _| assert_eq!(selected(r), "three", "it alone is"));
    word(cx, "happen", 3);
    review.read_with(cx, |r, _| assert_eq!(selected(r), "Retries happen five times, with a pause."));

    // All of it: a tab in its code is one.
    review.update(cx, |r, cx| r.select_file_at(file_index(r, "docs/guide.md"), cx));
    review.read_with(cx, |r, _| {
        let all = selected(r);
        assert!(all.starts_with("Guide\nRetries happen five times"), "{all:?}");
        assert!(all.contains("\n\tlet a = 1;"), "{all:?}");
    });
}

/// The lines that the rows of `path` begin with, on the old side and on the new one.
fn starts(r: &Review, path: &str) -> Vec<(u32, u32)> {
    let doc = r.shown.doc.as_ref().unwrap();
    crate::diff_pane::file_span(doc, file_index(r, path)).filter_map(|row| doc.read_row(row)).map(|r| (r.old.0, r.new.0)).collect()
}

#[gpui::test]
fn only_what_matches_is_level_side_by_side(cx: &mut TestAppContext) {
    // The third paragraph became the last one, past an unchanged title.
    let old = "# Guide\n\n## Mountains\n\nGranite\n\nSlate is split along its planes\n\n## Shared\n\nWheat\n";
    let new = "# Guide\n\nOcean\n\nCoral\n\nPluto\n\n## Shared\n\nSlate is split along all its planes\n\nVenus\n";
    let repo = Fixture::new(&[("a.md", old.into(), new.into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    let unified = review.read_with(cx, |r, _| says(r, "a.md"));
    let (slate, now) = ("Slate is split along its planes", "Slate is split along all its planes");
    assert_eq!(unified, ["#", "Guide", "Mountains", "Granite", slate, "Ocean", "Coral", "Pluto", "Shared", "Wheat", now, "Venus"]);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(starts(r, "a.md"), [(1, 1), (3, 3), (5, 5), (7, 7), (9, 9), (11, 11), (0, 13)]);
        // The two sides begin as far down, and go on by themselves until they match again.
        let at = |word: &str, side| f32::from(place(r, "a.md", word, side).y);
        assert!((at("Mountains", SelSide::Old) - at("Ocean", SelSide::New)).abs() < 5.);
        assert!((at("Granite", SelSide::Old) - at("Coral", SelSide::New)).abs() > 5.);
        assert_eq!(at("Shared", SelSide::Old), at("Shared", SelSide::New));
        // Nothing is left clear between blocks that go on by themselves.
        let clear = |text: &str| r.shown.previews.clear(0, r.shown.doc.as_ref().unwrap().rows[passage(r, "a.md", text)].index as usize);
        assert!(clear("Ocean") > 0. && clear("Wheat") > 0.);
        assert_eq!((clear("Coral"), clear("Pluto"), clear("Venus")), (0., 0., 0.));
    });
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(says(r, "a.md"), unified));
}

#[gpui::test]
fn what_matches_has_clear_space_over_it(cx: &mut TestAppContext) {
    let old = "# Guide\n\nRetries happen three times, with a pause.\n\nErrors are written to the old log file.\n\n- The first of the items here\n- The second of the items here\n";
    let new = "# Guide\n\nRetries happen five times, with a pause.\n\nErrors are written to the new log file.\n\n- The first of the entries here\n- The second of the entries here\n";
    let repo = Fixture::new(&[("a.md", old.into(), new.into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    for _ in ["unified", "split"] {
        review.read_with(cx, |r, _| {
            let clear = |text: &str| r.shown.previews.clear(0, r.shown.doc.as_ref().unwrap().rows[passage(r, "a.md", text)].index as usize);
            assert!(clear("Retries") > 0. && clear("Errors") > 0. && clear("first") > 0.);
            assert_eq!(clear("second"), 0., "no blank line is over it");
        });
        cx.simulate_keystrokes("s");
        cx.run_until_parked();
    }
}

#[gpui::test]
fn one_block_in_place_of_another_is_as_high_as_what_it_says(cx: &mut TestAppContext) {
    let long = "Granite and slate are quarried in the mountains, ".repeat(12);
    let repo = Fixture::new(&[("a.md", format!("# Guide\n\n{long}\n\n## Shared\n"), "# Guide\n\nOcean\n\n## Shared\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let row = passage(r, "a.md", "Ocean");
        let high = |side| r.cell_bounds(row, side).expect("on its own").1;
        assert!(high(SelSide::New) < high(SelSide::Old) / 2.);
        assert_eq!(place(r, "a.md", "Shared", SelSide::Old).y, place(r, "a.md", "Shared", SelSide::New).y);
    });
}

#[gpui::test]
fn each_side_is_selected_by_itself(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    for (side, word, says) in [(SelSide::Old, "three", "Retries happen three times, with a pause."), (SelSide::New, "five", "Retries happen five times, with a pause.")] {
        let position = review.read_with(cx, |r, _| place(r, "docs/guide.md", word, side));
        cx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: 3, first_mouse: false });
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!(selected(r), says));
    }
}

#[gpui::test]
fn the_search_goes_to_what_it_finds_wherever_that_is(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    preview(&review, cx, "docs/long.md");
    let find = |cx: &mut VisualTestContext, text: &str| {
        cx.simulate_keystrokes("cmd-shift-f");
        cx.simulate_input(text);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-shift-f");
        cx.simulate_keystrokes("cmd-a");
    };
    find(cx, "five times");
    review.read_with(cx, |r, _| {
        let row = passage(r, "docs/guide.md", "five");
        let m = r.highlights().1.expect("a match");
        assert_eq!(r.shown.doc.as_ref().unwrap().line_row(m.line), Some(row as u32));
        assert!(r.read_match_at(row, m).is_some(), "it is lit where it is said");
        assert!(on_screen(r, row));
    });
    // Its line is one of those that differ only in the source.
    find(cx, "* two");
    review.read_with(cx, |r, _| {
        let m = r.highlights().1.expect("a match");
        let doc = r.shown.doc.as_ref().unwrap();
        let row = doc.line_row(m.line).unwrap() as usize;
        assert_eq!((doc.rows[row].kind, on_screen(r, row)), (RowKind::Line, true), "{:?}", says(r, "docs/guide.md"));
    });
}

#[gpui::test]
fn a_comment_is_on_the_lines_of_what_it_is_under(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let position = review.read_with(cx, |r, _| place(r, "docs/guide.md", "happen", SelSide::Unified));
    drag(cx, position, position + point(px(20.), px(0.)));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    cx.simulate_input("why five?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    assert_eq!((t.path.as_str(), t.side, t.start, t.end), ("docs/guide.md", Side::New, 3, 3));
    let row = review.read_with(cx, |r, _| passage(r, "docs/guide.md", "happen"));
    review.read_with(cx, |r, _| assert!(r.comments.slot(row).is_some(), "its card is under that"));

    // One on lines of code in it is under all of the code.
    comment_on(&review, cx, "docs/guide.md", Side::New, (11, 11));
    cx.simulate_input("a?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.comments.slot(passage(r, "docs/guide.md", "let a")).is_some()));
}

#[gpui::test]
fn a_comment_among_unrelated_blocks_moves_only_its_own_side(cx: &mut TestAppContext) {
    let old = "# Guide\n\nGranite\n\nSlate\n\nBasalt\n\n## Shared\n";
    let new = "# Guide\n\nOcean\n\nCoral\n\nPluto\n\n## Shared\n";
    let repo = Fixture::new(&[("a.md", old.into(), new.into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    let (left, right) = (["Granite", "Slate", "Basalt", "Shared"], ["Ocean", "Coral", "Pluto", "Shared"]);
    let tops = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| {
            let at = |word: &str, side| f32::from(place(r, "a.md", word, side).y);
            (left.map(|w| at(w, SelSide::Old)), right.map(|w| at(w, SelSide::New)))
        })
    };
    let moved = |was: [f32; 4], now: [f32; 4]| [0, 1, 2, 3].map(|i| (now[i] - was[i]).round());
    let high = |r: &Review, id| r.comments.heights[&crate::comments::CardId::Thread(id)].round();
    let was = tops(cx);
    let ocean = review.read_with(cx, |r, _| r.cell_bounds(passage(r, "a.md", "Ocean"), SelSide::New).unwrap().1);

    comment_on(&review, cx, "a.md", Side::New, (3, 3));
    cx.simulate_input("how deep?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let (id, now) = (threads(&repo)[0].id, tops(cx));
    let h = review.read_with(cx, |r, _| high(r, id));
    assert_eq!(moved(was.1, now.1), [0., h, h, h], "what is under the comment makes room for it");
    assert_eq!(moved(was.0, now.0), [0., 0., 0., h], "the other side goes on until both match");
    let card = cx.debug_bounds("comment-1").expect("it is drawn");
    review.read_with(cx, |r, _| {
        let at = |word: &str| place(r, "a.md", word, SelSide::New);
        assert!(card.top() > at("Ocean").y && card.bottom() < at("Coral").y, "right under what it is on");
        assert!(card.left() > r.diff_scroll.bounds().center().x);
        assert_eq!(r.comment_at(card.center()), Some(id));
        let (top, high) = r.card_top(crate::comments::CardId::Thread(id)).unwrap();
        let middle = f32::from(card.center().y - r.diff_scroll.bounds().top()) + r.scroll_y();
        assert!((middle - (top + high / 2.)).abs() < 1., "it is drawn where it is gone to");
        assert_eq!(r.cell_bounds(passage(r, "a.md", "Ocean"), SelSide::New).unwrap().1, ocean, "a card isn't part of the change");
    });

    // One on the other side: each has its own.
    comment_on(&review, cx, "a.md", Side::Old, (5, 5));
    cx.simulate_input("how old?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let (both, second) = (tops(cx), threads(&repo).iter().map(|t| t.id).max().unwrap());
    let g = review.read_with(cx, |r, _| high(r, second));
    assert_eq!(moved(now.1, both.1)[..3], [0., 0., 0.]);
    assert_eq!(moved(now.0, both.0)[..3], [0., 0., g]);
    assert_eq!(both.0[3], both.1[3]);
}

#[gpui::test]
fn a_field_among_unrelated_blocks_is_typed_in_out_of_view(cx: &mut TestAppContext) {
    let (repo, _ws, review, cx) = rewritten(cx, blocks("granite", 60, 1), blocks("ocean", 60, 1));
    comment_on(&review, cx, "a.md", Side::New, (5, 5));
    cx.simulate_input("half ");
    let card = |r: &Review| r.card_top(crate::comments::CardId::Draft(r.comments.drafts[0].id)).unwrap();
    let seen = |r: &Review| (0. ..r.viewport_height()).contains(&(card(r).0 - r.scroll_y()));
    review.read_with(cx, |r, _| assert!(seen(r)));
    scroll_to(&review, cx, |r| r.max_scroll());
    review.read_with(cx, |r, _| assert!(!seen(r)));
    cx.simulate_input("a comment");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo).iter().map(|t| t.messages[0].text.as_str()).collect::<Vec<_>>(), ["half a comment"]);
}

/// `n` paragraphs of one word and its number, each `rows` lines long as they are shown.
fn blocks(word: &str, n: usize, rows: usize) -> String {
    (1..=n).map(|i| vec![format!("{word}{i}"); rows].join("  \n") + "\n\n").collect()
}

/// `a.md`, of which nothing is left, side by side: `old` beside `new`.
fn rewritten(cx: &mut TestAppContext, old: String, new: String) -> (Fixture, Entity<Workspace>, Entity<Review>, &mut VisualTestContext) {
    let code = |word: &str| lines(80, |i| format!("{word}{i}"));
    let repo = Fixture::new(&[("a.md", old, new), ("b.ts", code("a"), code("b"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    (repo, ws, review, cx)
}

#[gpui::test]
fn a_right_click_among_unrelated_blocks_is_on_the_line_there(cx: &mut TestAppContext) {
    let (_repo, _ws, review, cx) = rewritten(cx, blocks("granite", 9, 1), blocks("ocean", 4, 3));
    review.read_with(cx, |r, _| {
        let line = |at| {
            let crate::review::MenuTarget::File { line, .. } = r.target_at(at).unwrap() else { panic!() };
            line
        };
        for (word, no) in [("ocean1", 1), ("ocean2", 5), ("ocean4", 13)] {
            let at = place(r, "a.md", word, SelSide::New);
            assert_eq!(line(at), Some(no), "{word}");
            // On what was removed: the line beside it.
            let beside = point(place(r, "a.md", "granite1", SelSide::Old).x, at.y);
            assert_eq!(line(beside), Some(no), "beside {word}");
        }
    });
}

#[gpui::test]
fn a_file_opens_at_the_line_that_is_read_among_unrelated_blocks(cx: &mut TestAppContext) {
    let (_repo, _ws, review, cx) = rewritten(cx, blocks("granite", 9, 1), blocks("ocean", 12, 5));
    for (word, no) in [("ocean2", 7), ("ocean8", 43)] {
        scroll_to(&review, cx, |r| r.scroll_y() + f32::from(place(r, "a.md", word, SelSide::New).y - r.diff_scroll.bounds().top()) - r.head_h() - 20.);
        review.read_with(cx, |r, _| assert_eq!(r.current_line(file_index(r, "a.md")), Some(no), "{word}"));
    }
}

#[gpui::test]
fn find_stays_in_the_file_whose_match_is_in_view(cx: &mut TestAppContext) {
    // The last of the long blocks is far under what is beside it.
    let old = blocks("granite", 12, 6) + "granite and a tail\n\nslate\n";
    let (_repo, _ws, review, cx) = rewritten(cx, old, blocks("ocean", 14, 1));
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("tail");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let tail = |r: &Review| f32::from(place(r, "a.md", "tail", SelSide::Old).y - r.diff_scroll.bounds().top());
    // At the top, with the next file in the middle of the view.
    scroll_to(&review, cx, |r| r.scroll_y() + tail(r) - r.head_h() - 60.);
    review.read_with(cx, |r, _| {
        assert!(tail(r) > r.head_h() && r.current_file() == Some(file_index(r, "b.ts")));
        assert_eq!(current_text(r).as_deref(), Some("granite and a tail"));
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(current_text(r).as_deref(), Some("granite and a tail")));
}

#[gpui::test]
fn what_is_written_stays_where_it_is_when_the_file_changes(cx: &mut TestAppContext) {
    let new = blocks("ocean", 12, 1);
    let (repo, _ws, review, cx) = rewritten(cx, blocks("granite", 8, 6), new.clone());
    comment_on(&review, cx, "a.md", Side::New, (11, 11));
    cx.simulate_input("half ");
    let top = |r: &Review| r.card_top(crate::comments::CardId::Draft(r.comments.drafts[0].id)).unwrap().0 - r.scroll_y();
    scroll_to(&review, cx, |r| r.scroll_y() + top(r) - 200.);
    let was = review.read_with(cx, |r, _| top(r));
    write(&repo, "a.md", &new.replacen("ocean2\n", "ocean2\n\nA reef\n\nA lagoon\n", 1));
    git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(says(r, "a.md").contains(&"A lagoon".to_owned()));
        assert!((top(r) - was).abs() < 1., "{} {was}", top(r));
    });
}

#[gpui::test]
fn what_is_written_stays_where_it_is_when_a_comment_over_it_grows(cx: &mut TestAppContext) {
    let (repo, ws, review, cx) = rewritten(cx, blocks("granite", 8, 6), blocks("ocean", 12, 3));
    comment_on(&review, cx, "a.md", Side::New, (1, 3));
    cx.simulate_input("how deep?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    comment_on(&review, cx, "a.md", Side::New, (29, 31));
    cx.simulate_input("half ");
    let top = |r: &Review| r.card_top(crate::comments::CardId::Draft(r.comments.drafts[0].id)).unwrap().0 - r.scroll_y();
    // With either side's block nearer the top of the view.
    for down in [200., 260., 320., 380., 440.] {
        scroll_to(&review, cx, |r| r.scroll_y() + top(r) - down);
        let was = review.read_with(cx, |r, _| (top(r), r.shown.layout.total()));
        super::comments::store(&repo).reply(1, Some("Claude"), "Very.\n\nAs deep as it gets.\n\nAnd then some.").unwrap();
        super::comments::tell(&ws, cx, &repo);
        review.read_with(cx, |r, _| {
            assert!(r.shown.layout.total() > was.1, "the comment is higher");
            assert!((top(r) - was.0).abs() < 1., "{} {}", top(r), was.0);
        });
    }
}

#[gpui::test]
fn one_side_stays_when_what_is_at_the_top_of_the_view_changes(cx: &mut TestAppContext) {
    let new = blocks("ocean", 20, 1);
    let (repo, _ws, review, cx) = rewritten(cx, blocks("granite", 12, 6), new.clone());
    let y = |r: &Review, word: &str, side| f32::from(place(r, "a.md", word, side).y - r.diff_scroll.bounds().top());
    scroll_to(&review, cx, |r| r.scroll_y() + y(r, "ocean9", SelSide::New) - r.head_h() - 20.);
    let at = |r: &Review| (y(r, "ocean12", SelSide::New), y(r, "granite5", SelSide::Old));
    let was = review.read_with(cx, |r, _| at(r));
    // That, and something high over it.
    let text = new.replacen("ocean9\n", "A reef\n", 1).replacen("ocean2\n", &format!("ocean2\n\n{}", blocks("lagoon", 1, 5)), 1);
    write(&repo, "a.md", &text);
    git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(says(r, "a.md").contains(&"A reef".to_owned()));
        let now = at(r);
        assert!((now.0 - was.0).abs() < 1. || (now.1 - was.1).abs() < 1., "{now:?} {was:?}");
    });
}

#[gpui::test]
fn the_source_is_shown_where_the_preview_was_read(cx: &mut TestAppContext) {
    let (_repo, _ws, review, cx) = rewritten(cx, blocks("granite", 12, 6), blocks("ocean", 24, 1));
    for (word, side) in [("granite5", SelSide::Old), ("ocean20", SelSide::New)] {
        scroll_to(&review, cx, |r| r.scroll_y() + f32::from(place(r, "a.md", word, side).y - r.diff_scroll.bounds().top()) - r.head_h() - 20.);
        cx.simulate_keystrokes("p");
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            let doc = r.shown.doc.as_ref().unwrap();
            let first = (r.top_row()..doc.rows.len()).find_map(|row| row_text(doc, row, side).filter(|t| !t.is_empty())).unwrap();
            assert_eq!((r.is_previewed(file_index(r, "a.md")), first.trim()), (false, word));
        });
        cx.simulate_keystrokes("p");
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            let y = f32::from(place(r, "a.md", word, side).y - r.diff_scroll.bounds().top()) - r.head_h();
            assert!((-60. ..80.).contains(&y), "{word} at {y}");
        });
    }
}

#[gpui::test]
fn what_is_written_in_a_file_out_of_sight_isnt_in_view(cx: &mut TestAppContext) {
    let (_repo, ws, review, cx) = rewritten(cx, blocks("granite", 4, 6), blocks("ocean", 9, 1));
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    comment_on(&review, cx, "a.md", Side::New, (3, 3));
    cx.simulate_input("half ");
    review.read_with(cx, |r, _| assert!(r.written_at().is_some()));
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "b.ts"), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.current_file(), r.written_at()), (Some(file_index(r, "b.ts")), None)));
}

#[gpui::test]
fn lines_that_differ_only_in_the_source_open_to_the_diffs(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let band = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        crate::diff_pane::file_span(doc, file_index(r, "docs/guide.md")).find(|&row| doc.read_row(row).is_some_and(|r| !r.lines.is_empty())).expect("a band")
    };
    let row = review.read_with(cx, |r, _| band(r));
    let lines = |r: &Review| says(r, "docs/guide.md").into_iter().filter(|s| s.starts_with("line")).collect::<Vec<_>>();
    review.read_with(cx, |r, _| assert_eq!(lines(r), Vec::<String>::new()));
    click(cx, &format!("read-source-{row}"));
    review.read_with(cx, |r, _| assert_eq!(lines(r), ["line * one", "line * two", "line - one", "line - two"], "those of a list at once"));
    click(cx, &format!("read-source-{row}"));
    review.read_with(cx, |r, _| assert_eq!(lines(r), Vec::<String>::new()));
}

/// How many passages of the long guide are shown, and the rows of what is left out.
fn shown(r: &Review) -> (usize, Vec<usize>) {
    let doc = r.shown.doc.as_ref().unwrap();
    let rows = crate::diff_pane::file_span(doc, file_index(r, "docs/long.md")).filter(|&row| doc.rows[row].kind == RowKind::Read);
    let (said, left): (Vec<_>, Vec<_>) = rows.partition(|&row| doc.said(row, true).is_some());
    (said.len(), left)
}

/// Clicks the button at the start of a row that says what is left out.
fn open_gap(cx: &mut VisualTestContext, row: usize, modifiers: Modifiers) {
    let row = cx.debug_bounds(Box::leak(format!("read-gap-{row}").into_boxed_str())).expect("on screen");
    cx.simulate_click(row.origin + point(px(20.), row.size.height / 2.), modifiers);
    cx.run_until_parked();
}

#[gpui::test]
fn what_is_left_out_opens_a_part_at_a_time(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/long.md");
    let (few, left) = review.read_with(cx, |r, _| shown(r));
    assert_eq!((few, left.len()), (5, 2), "two around what changed");
    scroll_to(&review, cx, |r| r.shown.layout.top(left[0]) - 200.);
    open_gap(cx, left[0], Modifiers::default());
    let (more, left) = review.read_with(cx, |r, _| shown(r));
    assert!((few + 5..few + 20).contains(&more) && left.len() == 2, "{more}");
    review.read_with(cx, |r, _| assert!(says(r, "docs/long.md").contains(&"Part 15".to_owned()), "what is next to the change: {:?}", says(r, "docs/long.md")));

    // It is as it was after the file changed elsewhere.
    write(&repo, "docs/long.md", &(sections(", in short") + "And an end.\n"));
    git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
    refresh(&review, cx);
    let (now, _) = review.read_with(cx, |r, _| shown(r));
    assert_eq!(now, more + 3, "with what is new, and two before it");

    // All of it with ⌥.
    scroll_to(&review, cx, |r| r.shown.layout.top(left[0]) - 200.);
    open_gap(cx, left[0], Modifiers::alt());
    review.read_with(cx, |r, _| assert!(says(r, "docs/long.md").contains(&"Part 1".to_owned())));
}

#[gpui::test]
fn a_file_that_changes_is_shown_as_it_reads_all_the_time(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let position = review.read_with(cx, |r, _| place(r, "docs/guide.md", "Done", SelSide::Unified));
    drag(cx, position - point(px(60.), px(0.)), position + point(px(60.), px(0.)));
    review.read_with(cx, |r, _| assert_eq!(selected(r), "Done."));
    write(&repo, "docs/guide.md", &NEW.replace("five", "six").replace("# Guide\n", "# Guide\n\nFirst of all.\n"));
    git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
    // A preview that was read only after the diff would wait here.
    let held = hold("preview");
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        let read = says(r, "docs/guide.md");
        assert_eq!(&read[1..4], ["Guide", "First of all.", "Retries happen three\u{2009}six times, with a pause."]);
        assert_eq!(selected(r), "Done.", "it stays selected");
    });
    drop(held);
}

#[gpui::test]
fn it_is_shown_as_it_reads_in_a_commit_and_back(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "docs/guide.md", &NEW.replace("Done", "All done"));
    git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let all = review.read_with(cx, |r, _| says(r, "docs/guide.md"));
    let held = hold("preview");
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let read = says(r, "docs/guide.md");
        assert!(read.contains(&"All done.".to_owned()) && !read.iter().any(|s| s.contains("three")), "only what that one changed: {read:?}");
    });
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(says(r, "docs/guide.md"), all));
    drop(held);
}

#[gpui::test]
fn links_go_to_titles_and_to_files(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let press = |cx: &mut VisualTestContext, word: &str| {
        let at = review.read_with(cx, |r, _| place(r, "docs/guide.md", word, SelSide::Unified));
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    };
    press(cx, "the end");
    review.read_with(cx, |r, _| {
        assert_eq!(r.notice, None);
        assert!(on_screen(r, passage(r, "docs/guide.md", "The end")));
    });
    scroll_to(&review, cx, |r| r.shown.layout.top(passage(r, "docs/guide.md", "the reference")) - 200.);
    press(cx, "the reference");
    let tab = active(&ws, cx);
    tab.read_with(cx, |r, _| {
        assert_eq!(r.file.as_ref().map(|f| f.path.as_str()), Some("docs/reference.md"));
        assert_eq!(says(r, "docs/reference.md"), ["#", "Reference", "All of it."], "it reads there too");
    });
}

#[gpui::test]
fn a_link_to_nothing_says_so(cx: &mut TestAppContext) {
    let text = |n: &str| format!("Look at [this file](gone.md) or [that title](#gone), {n} of them.\n");
    let repo = Fixture::new(&[("a.md", text("one"), text("two"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    for (word, says) in [("this file", "No file gone.md"), ("that title", "No title #gone")] {
        let at = review.read_with(cx, |r, _| place(r, "a.md", word, SelSide::Unified));
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some(says)));
    }
}

/// A picture `w` by `h`, of one colour.
fn png(w: u32, h: u32, color: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([color, 0, 0, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[gpui::test]
fn pictures_are_those_of_each_version(cx: &mut TestAppContext) {
    let text = |n: &str| format!("# Look\n\n![Plan](img/plan.png)\n\n{n}\n");
    let repo = Fixture::new(&[("docs/a.md", text("One."), text("Two.")), ("docs/img/x", String::new(), String::new())]);
    let put = |bytes: Vec<u8>| std::fs::write(repo.path.join("docs/img/plan.png"), bytes).unwrap();
    git(&repo.path, &["checkout", "-q", "main"]);
    put(png(300, 100, 1));
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "plan"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["merge", "-q", "--no-edit", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/a.md");
    let rows = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        crate::diff_pane::file_span(doc, file_index(r, "docs/a.md")).filter(|&row| doc.said(row, true).is_some_and(|s| &*s.text == "Plan")).map(|row| r.shown.layout.height(row)).collect::<Vec<_>>()
    };
    let one = review.read_with(cx, |r, _| rows(r));
    assert!(one.len() == 1 && (100. ..130.).contains(&one[0]), "as large as it is: {one:?}");

    // Another picture at the same place is a change of the document.
    put(png(300, 200, 2));
    git(&repo.path, &["commit", "-q", "-a", "-m", "another"]);
    refresh(&review, cx);
    let two = review.read_with(cx, |r, _| rows(r));
    assert!(two.len() == 2 && (200. ..230.).contains(&two[1]), "that before, and that after: {two:?}");

    // Read again with the file, they are the ones that are shown already.
    let shown = |r: &Review| r.shown.previews.pictures_shown();
    let before = review.read_with(cx, |r, _| shown(r));
    assert_eq!(before.len(), 2);
    write(&repo, "docs/a.md", &text("Three."));
    git(&repo.path, &["commit", "-q", "-a", "-m", "words"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(says(r, "docs/a.md").iter().any(|s| s.contains("Three.")));
        assert_eq!(shown(r), before);
    });
}

#[gpui::test]
fn a_file_opened_whole_from_its_preview_is_one_there(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/long.md");
    let held = hold("preview");
    review.update(cx, |r, cx| r.open_file(file_index(r, "docs/long.md"), Some(79), cx));
    cx.run_until_parked();
    let tab = active(&ws, cx);
    tab.read_with(cx, |r, _| {
        assert!(r.file.is_some());
        let read = says(r, "docs/long.md");
        assert_eq!((read.len(), read[1].as_str(), read[80].as_str()), (81, "Part 1", "What part 40 is about."), "all of it");
        assert!(on_screen(r, passage(r, "docs/long.md", "in short")), "at the line it was opened at");
    });
    drop(held);
}

#[gpui::test]
fn only_what_is_new_since_it_was_viewed_is_told(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/guide.md");
    let file = review.read_with(cx, |r, _| file_index(r, "docs/guide.md"));
    review.update(cx, |r, cx| r.toggle_viewed(file, cx));
    cx.run_until_parked();
    write(&repo, "docs/guide.md", &NEW.replace("with a pause", "with a long pause"));
    git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
    refresh(&review, cx);
    let retries = |r: &Review| says(r, "docs/guide.md").into_iter().find(|s| s.starts_with("Retries"));
    review.read_with(cx, |r, _| assert_eq!(retries(r).as_deref(), Some("Retries happen three\u{2009}five times, with a long pause.")));
    click(cx, &format!("since-viewed-{file}"));
    review.read_with(cx, |r, _| assert_eq!(retries(r).as_deref(), Some("Retries happen five times, with a long pause.")));
}

#[gpui::test]
fn a_line_asked_for_is_shown_though_it_was_left_out(cx: &mut TestAppContext) {
    let repo = repo();
    // On what part 5 is about.
    let id = leave(&repo, "docs/long.md", Side::New, (19, 19), "sure?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/long.md");
    let card = crate::comments::CardId::Thread(id);
    let under = |r: &Review| r.comments.slots.iter().find(|s| s.cards.contains(&card)).map(|s| s.row as usize);
    let (file, few) = review.read_with(cx, |r, _| {
        let (few, left) = shown(r);
        assert_eq!((under(r), r.comments.off_lines.contains(&card)), (Some(left[0]), true), "what it is on isn't shown");
        (file_index(r, "docs/long.md"), few)
    });
    review.update(cx, |r, cx| r.go_to_line(file, 19, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let row = passage(r, "docs/long.md", "What part 5 is");
        assert!(on_screen(r, row));
        assert!(shown(r).0 < few + 10, "not all that was left out");
        assert_eq!((under(r), r.comments.off_lines.contains(&card)), (Some(row), false), "its card is under it now");
    });
}

#[gpui::test]
fn the_view_stays_where_it_is_side_by_side_and_back(cx: &mut TestAppContext) {
    // The first text is over the lines that the diff has, and takes more rows side by side.
    let long = "What this is all about, said at some length so that it takes more than a row. ".repeat(5);
    let text = |n: &str| format!("{long}\n\nShort.\n\n\n\n\nThat makes {n} of them.\n");
    let repo = Fixture::new(&[
        ("a.ts", lines(80, |i| format!("a{i}")), lines(80, |i| format!("b{i}"))),
        ("b.md", text("one"), text("two")),
        ("c.ts", lines(80, |i| format!("a{i}")), lines(80, |i| format!("b{i}"))),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "b.md");
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "b.md"), cx));
    focus_diff(&review, cx);
    let top = |r: &Review| r.shown.layout.top(passage(r, "b.md", "at some length")) - r.scroll_y();
    let high = |r: &Review| r.shown.layout.height(passage(r, "b.md", "at some length"));
    let (was, one) = review.read_with(cx, |r, _| (top(r), high(r)));
    for side_by_side in [true, false] {
        cx.simulate_keystrokes("s");
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            assert_eq!(high(r) > one, side_by_side);
            assert_eq!(top(r), was, "side by side: {side_by_side}");
        });
    }
}

/// Also when the row behind the file's header turns out to have another height than guessed.
#[gpui::test]
fn what_is_under_the_header_stays_there_in_the_other_layout(cx: &mut TestAppContext) {
    let part = |i: usize, w: &str| format!("- {}\n\nShort {i}{w}.\n\n", "Wide MMMM words, and ill ones. ".repeat(i % 7 + 1));
    let all = |w: &str| (1..=60).map(|i| part(i, w)).collect::<String>();
    let repo = Fixture::new(&[("long.md", all(""), all(", now"))]);
    saved_by_default(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let at = |r: &Review, i: usize| (r.shown.layout.top(passage(r, "long.md", &format!("Short {i},"))) - r.scroll_y()).round();
    let mut moved = Vec::new();
    for i in 10..50 {
        ws.update(cx, |w, cx| w.set_split(true, cx));
        cx.run_until_parked();
        // The long one before it is behind the header.
        scroll_to(&review, cx, |r| r.shown.layout.top(passage(r, "long.md", &format!("Short {i},"))) - r.head_h());
        cx.run_until_parked();
        let was = review.read_with(cx, |r, _| at(r, i));
        ws.update(cx, |w, cx| w.set_split(false, cx));
        cx.run_until_parked();
        let now = review.read_with(cx, |r, _| at(r, i));
        if now != was {
            moved.push((i, was, now));
        }
    }
    assert!(moved.is_empty(), "{moved:?}");
}

/// What is under the header, and how far it is from the top of the view.
fn read_at(r: &Review) -> (String, i32) {
    let doc = r.shown.doc.as_ref().unwrap();
    let row = r.top_row();
    let text = doc.said(row, true).or(doc.said(row, false)).map_or_else(|| doc.row_text(&doc.rows[row]).to_owned(), |s| s.text.to_string());
    (text, (r.shown.layout.top(row) - r.scroll_y()).round() as i32)
}

/// Texts and tables, which take more room than guessed: the end of the diff is further down than it
/// seems until they are measured.
fn tables() -> Fixture {
    let rows = |i: usize| (0..i % 5 + 2).map(|k| format!("| {k} | {} |\n", "cell with words in it ".repeat(i % 12 + 1))).collect::<String>();
    let part = |i: usize, w: &str| format!("Text {i}{w}. {}\n\n| a | b |\n|---|---|\n{}\n", "Some words of it. ".repeat(i % 9 + 1), rows(i));
    let all = |w: &str| (1..=40).map(|i| part(i, w)).collect::<String>();
    let code = |w: &str| lines(200, |i| if i % 4 == 0 { format!("let {w}{i} = {i};") } else { format!("let a{i} = {i};") });
    let repo = Fixture::new(&[("a.md", all(""), all(", now")), ("b.ts", code("a"), code("b"))]);
    saved_by_default(&repo);
    repo
}

/// One file at a time, `path` from each of `from_end` over its end, begun in both layouts.
fn at_the_end_of(path: &str, from_end: &[f32], cx: &mut TestAppContext, check: impl Fn(&Entity<Workspace>, &Entity<Review>, bool, &mut VisualTestContext) -> Option<String>) {
    let repo = tables();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    review.update(cx, |r, cx| r.go_to_file(file_index(r, path), cx));
    let mut moved = Vec::new();
    for split in [true, false] {
        for from_end in from_end {
            ws.update(cx, |w, cx| w.set_split(split, cx));
            cx.run_until_parked();
            scroll_to(&review, cx, |r| (r.max_scroll() - from_end).round());
            cx.run_until_parked();
            moved.extend(check(&ws, &review, split, cx).map(|what| format!("{from_end} over the end, side by side: {split}: {what}")));
        }
    }
    assert!(moved.is_empty(), "{path}\n{}", moved.join("\n"));
}

const NEAR_THE_END: [f32; 8] = [0., 40., 100., 200., 300., 450., 600., 900.];

/// Only the end of the diff, where that is once all is measured, moves it.
#[gpui::test]
fn what_is_read_near_the_end_stays_in_the_other_layout(cx: &mut TestAppContext) {
    at_the_end_of("a.md", &NEAR_THE_END, cx, |ws, review, split, cx| {
        let top = |r: &Review| r.shown.layout.top(r.top_row()) - r.scroll_y();
        let (block, was) = review.read_with(cx, |r, _| (r.shown.doc.as_ref().unwrap().read_row(r.top_row()).unwrap().blocks[1], top(r)));
        ws.update(cx, |w, cx| w.set_split(!split, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            let row = r.shown.doc.as_ref().unwrap().block_row(0, false, block).unwrap();
            let (now, at_end) = (r.shown.layout.top(row) - r.scroll_y(), r.scroll_y() >= r.max_scroll() - 0.5);
            // Its height can be less than what was over the view.
            let seen = was + r.shown.layout.height(row) > r.head_h();
            ((now - was).abs() > 0.5 && !at_end && seen).then(|| format!("{was} -> {now}, scrolled to {} of {}", r.scroll_y(), r.max_scroll()))
        })
    });
}

#[gpui::test]
fn the_other_layout_and_back_is_where_it_was_read(cx: &mut TestAppContext) {
    for path in ["a.md", "b.ts"] {
        at_the_end_of(path, &NEAR_THE_END, cx, |ws, review, split, cx| {
            let was = review.read_with(cx, |r, _| (read_at(r), r.scroll_y()));
            for to in [!split, split, !split, split] {
                ws.update(cx, |w, cx| w.set_split(to, cx));
                cx.run_until_parked();
            }
            let now = review.read_with(cx, |r, _| (read_at(r), r.scroll_y()));
            (now != was).then(|| format!("{:?} -> {:?}", (was.0.0.chars().take(20).collect::<String>(), was.0.1, was.1), (now.0.0.chars().take(20).collect::<String>(), now.0.1, now.1)))
        });
    }
}

/// The end of a file that is followed by others can't be reached in all of them, nor its start that is
/// under others by itself.
#[gpui::test]
fn a_file_by_itself_and_among_others_again_is_where_it_was_read(cx: &mut TestAppContext) {
    for path in ["a.md", "b.ts"] {
        at_the_end_of(path, &NEAR_THE_END, cx, |ws, review, _, cx| {
            let was = review.read_with(cx, |r, _| (read_at(r), r.scroll_y()));
            for on in [false, true] {
                ws.update(cx, |w, cx| w.set_one_file(on, cx));
                cx.run_until_parked();
            }
            let now = review.read_with(cx, |r, _| (read_at(r), r.scroll_y()));
            (now != was).then(|| format!("{} -> {}, {:?} -> {:?}", was.1, now.1, was.0.1, now.0.1))
        });
    }
}

/// Lines shown over what was at the top move it down, with nothing scrolled.
#[gpui::test]
fn lines_shown_since_stay_in_view_in_the_other_layout(cx: &mut TestAppContext) {
    let code = |w: &str| lines(300, |i| if [20, 21, 150, 280].contains(&i) { format!("let {w}{i} = {i};") } else { format!("let a{i} = {i};") });
    let repo = Fixture::new(&[("a.ts", code("a"), code("b")), ("b.ts", code("a"), code("b"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let second = |r: &Review| (0..r.shown.doc.as_ref().unwrap().rows.len()).filter(|&row| r.shown.doc.as_ref().unwrap().rows[row].kind == RowKind::HunkHeader).nth(1).unwrap();
    scroll_to(&review, cx, |r| r.shown.layout.top(second(r)) - r.head_h());
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.expand(0, 1, false, cx));
    cx.run_until_parked();
    let was = review.read_with(cx, |r, _| read_at(r));
    ws.update(cx, |w, cx| w.set_split(false, cx));
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| read_at(r)), was);
}

/// Scrolled since, the other layout is of what is read now.
#[gpui::test]
fn the_other_layout_is_where_it_was_scrolled_to(cx: &mut TestAppContext) {
    at_the_end_of("b.ts", &[0.], cx, |ws, review, split, cx| {
        ws.update(cx, |w, cx| w.set_split(!split, cx));
        cx.run_until_parked();
        scroll_to(review, cx, |r| r.max_scroll() - 1000.);
        let was = review.read_with(cx, |r, _| read_at(r));
        ws.update(cx, |w, cx| w.set_split(split, cx));
        cx.run_until_parked();
        let now = review.read_with(cx, |r, _| read_at(r));
        (now.1 != was.1 || now.0.trim_start_matches("let ")[1..] != was.0.trim_start_matches("let ")[1..]).then(|| format!("{was:?} -> {now:?}"))
    });
}

#[gpui::test]
fn what_is_read_stays_where_it_is_when_the_file_changes_around_it(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "docs/long.md");
    let left = review.read_with(cx, |r, _| shown(r).1);
    scroll_to(&review, cx, |r| r.shown.layout.top(left[0]) - 200.);
    open_gap(cx, left[0], Modifiers::alt());
    // Nothing in view is of the diff's lines.
    scroll_to(&review, cx, |r| r.shown.layout.top(passage(r, "docs/long.md", "What part 6 is")) - 100.);
    let top = |r: &Review| r.shown.layout.top(passage(r, "docs/long.md", "What part 6 is")) - r.scroll_y();
    let was = review.read_with(cx, |r, _| top(r));
    let mut text = sections(", in short");
    // Over it, and further down.
    for part in ["## Part 2\n", "## Part 17\n"] {
        text = text.replacen(part, &format!("{part}\nNew in {part}\nAnd more.\n"), 1);
        write(&repo, "docs/long.md", &text);
        git(&repo.path, &["commit", "-q", "-a", "-m", "more"]);
        refresh(&review, cx);
        review.read_with(cx, |r, _| {
            assert_eq!(says(r, "docs/long.md").iter().filter(|s| *s == "And more.").count(), text.matches("And more.").count());
            assert_eq!(top(r), was, "with more in {part}");
        });
    }
}

#[gpui::test]
fn a_picture_drawn_anew_is_shown_though_the_diff_is_the_same(cx: &mut TestAppContext) {
    let text = "![Plan](plan.png)\n\nWords.\n".to_owned();
    let repo = Fixture::new(&[("a.md", text.clone(), text.clone()), ("b.ts", "one\n".into(), "two\n".into())]);
    let put = |bytes: Vec<u8>| std::fs::write(repo.path.join("plan.png"), bytes).unwrap();
    put(png(300, 100, 1));
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "plan"]);
    write(&repo, "a.md", &text.replace("Words", "Other words"));
    put(png(300, 150, 2));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    let high = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        let rows = crate::diff_pane::file_span(doc, file_index(r, "a.md"));
        rows.filter(|&row| doc.said(row, true).is_some_and(|s| &*s.text == "Plan")).map(|row| r.shown.layout.height(row)).fold(0., f32::max)
    };
    let was = review.read_with(cx, |r, _| high(r));
    put(png(300, 250, 3));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(high(r), was + 100.));
}

#[gpui::test]
fn a_match_is_told_of_on_the_side_that_has_it(cx: &mut TestAppContext) {
    let text = |n: &str| format!("It happens {n} times, see [the plan](plan-{n}.md) for why.\n");
    let repo = Fixture::new(&[("a.md", text("three"), text("five"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    let hides = |cx: &mut VisualTestContext, query: &str| {
        cx.simulate_keystrokes("cmd-shift-f cmd-a");
        cx.simulate_input(query);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            assert!(r.highlights().1.is_some(), "{query} is found");
            let row = passage(r, "a.md", "It happens");
            [SelSide::Old, SelSide::New].map(|side| r.hides_match(row, side))
        })
    };
    assert_eq!(hides(cx, "three times"), [false, false], "it is lit on the old side");
    assert_eq!(hides(cx, "five times"), [false, false]);
    assert_eq!(hides(cx, "plan-three"), [true, false], "where a link leads isn't shown");
    assert_eq!(hides(cx, "plan-five"), [false, true]);
}

fn by_default(cx: &mut VisualTestContext, on: bool) {
    cx.update(|_, cx| crate::settings::update(cx, |s| s.markdown_preview = on));
    cx.run_until_parked();
}

/// The Markdown files of the diff that are shown as they read.
fn previewed(r: &Review) -> Vec<String> {
    let doc = r.shown.doc.as_ref().unwrap();
    let is = |f: &usize| crate::diff_pane::file_span(doc, *f).any(|row| doc.rows[row].kind == RowKind::Read);
    (0..doc.diff.files.len()).filter(is).map(|f| doc.diff.files[f].path().to_owned()).collect()
}

#[gpui::test]
fn the_setting_says_how_files_are_shown_that_nothing_was_chosen_for(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| previewed(r));
    assert_eq!(shown(cx), Vec::<String>::new());
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    super::settings::scroll_to(&ws, cx, "markdown-preview");
    click(cx, "markdown-preview");
    cx.run_until_parked();
    assert_eq!(shown(cx), ["docs/guide.md", "docs/long.md"], "at once, and nothing else");
    cx.simulate_keystrokes("escape");

    // What is chosen for one stays, whatever the others are.
    preview(&review, cx, "docs/guide.md");
    assert_eq!(shown(cx), ["docs/long.md"]);
    refresh(&review, cx);
    assert_eq!(shown(cx), ["docs/long.md"]);
    by_default(cx, false);
    assert_eq!(shown(cx), Vec::<String>::new());
    preview(&review, cx, "docs/long.md");
    assert_eq!(shown(cx), ["docs/long.md"]);
    by_default(cx, true);
    assert_eq!(shown(cx), ["docs/guide.md", "docs/long.md"]);
    // What was turned on and off again is as the others are.
    by_default(cx, false);
    preview(&review, cx, "docs/guide.md");
    preview(&review, cx, "docs/guide.md");
    by_default(cx, true);
    assert_eq!(shown(cx), ["docs/guide.md", "docs/long.md"]);
}

#[gpui::test]
fn by_default_a_diff_opens_with_its_previews(cx: &mut TestAppContext) {
    let repo = repo();
    saved_by_default(&repo);
    // Read with the diff, not after it.
    let held = hold("preview");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert_eq!(previewed(r), ["docs/guide.md", "docs/long.md"]));
    drop(held);

    // Whole, and at the line asked for.
    let open_whole = |cx: &mut VisualTestContext, path: &str, line: Option<u32>| {
        let from = active(&ws, cx);
        from.update(cx, |r, cx| {
            let file = crate::file_tab::FileRef { path: path.into(), version: r.version(false).unwrap() };
            cx.emit(crate::review::ReviewEvent::OpenFile { file, line, keep: true, preview: None });
        });
        cx.run_until_parked();
        active(&ws, cx)
    };
    let tab = open_whole(cx, "docs/long.md", Some(4 * 29 + 1));
    tab.read_with(cx, |r, _| {
        assert_eq!(previewed(r), ["docs/long.md"]);
        assert!(on_screen(r, passage(r, "docs/long.md", "Part 30")), "at {}", r.scroll_y());
    });
    let tab = open_whole(cx, "src/a.ts", None);
    tab.read_with(cx, |r, _| assert_eq!(previewed(r), Vec::<String>::new()));

    // By its lines from where it is.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    preview(&review, cx, "docs/guide.md");
    review.update(cx, |r, cx| r.open_whole(file_index(r, "docs/guide.md"), None, true, cx));
    cx.run_until_parked();
    let tab = active(&ws, cx);
    assert_ne!(tab, review);
    tab.read_with(cx, |r, _| assert_eq!(previewed(r), Vec::<String>::new()));
}

#[gpui::test]
fn a_tab_out_of_sight_follows_the_setting_when_shown(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.open_whole(file_index(r, "src/a.ts"), None, true, cx));
    cx.run_until_parked();
    by_default(cx, true);
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(previewed(r), ["docs/guide.md", "docs/long.md"]));
}

#[gpui::test]
fn nothing_is_said_of_an_empty_file_that_wasnt_asked_for(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("empty.md", "[a]: b\n".into(), "[a]: c\n".into()), ("full.md", "One.\n".into(), "Two.\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    by_default(cx, true);
    review.read_with(cx, |r, _| {
        assert_eq!((previewed(r), r.notice.as_deref()), (vec!["full.md".to_owned()], None));
        assert!(!r.is_previewed(file_index(r, "empty.md")), "its button isn't lit");
    });
    preview(&review, cx, "empty.md");
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("Nothing to preview")));
}

/// Settings saved before the app starts that say nothing of previews: they are on.
fn saved_by_default(repo: &Fixture) {
    std::fs::create_dir_all(repo.path.join(".git/dv-state")).unwrap();
    std::fs::write(repo.path.join(".git/dv-state/settings.json"), "{}").unwrap();
}

/// What is at the top of the view and where, and whether all that is in view is as high as what it says.
fn in_view(r: &Review) -> (String, f32, bool) {
    let doc = r.shown.doc.as_ref().unwrap();
    let text = |row: usize| doc.said(row, true).or(doc.said(row, false)).map(|s| s.text.to_string());
    let top = r.top_row();
    let rows = r.shown.layout.visible(r.scroll_y(), r.viewport_height(), 0);
    (text(top).unwrap_or_default(), r.shown.layout.top(top) - r.scroll_y(), rows.into_iter().filter(|&row| doc.rows[row].kind == RowKind::Read).all(|row| r.shown.previews.is_as_high_as_shown(doc.rows[row].file as usize, doc.rows[row].index as usize)))
}

#[gpui::test]
fn what_is_out_of_view_is_measured_later_and_moves_nothing(cx: &mut TestAppContext) {
    // Paragraphs of all lengths, and tables, which no guess is right about.
    let part = |i: usize, w: &str| format!("## Part {i}\n\n{}\n\n|a|b|\n|-|-|\n|{}|{w}|\n\n", "Wide MMMM words, and ill ones. ".repeat(i % 23 + 1), "cell of it ".repeat(i % 40));
    let all = |w: &str| (1..=300).map(|i| part(i, w)).collect::<String>();
    let repo = Fixture::new(&[("long.md", all("old"), all("new"))]);
    saved_by_default(&repo);
    let laying = hold("laying");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let held_at = |cx: &mut VisualTestContext| {
        let (guesses, seen) = review.read_with(cx, |r, _| (r.shown.previews.guesses(), in_view(r)));
        assert!(guesses > 100, "{guesses}");
        assert!(seen.2, "what is in view is as high as it is: {seen:?}");
        (seen.0, seen.1)
    };
    held_at(cx);
    scroll_to(&review, cx, |r| r.max_scroll() / 2.);
    let was = held_at(cx);
    let before = review.read_with(cx, |r, _| r.shown.layout.total());
    release(laying, cx);
    let after = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.previews.guesses(), in_view(r)));
    let (guesses, seen) = after(cx);
    assert_eq!((guesses, (seen.0, seen.1)), (0, was));
    assert_ne!(review.read_with(cx, |r, _| r.shown.layout.total()), before, "the guesses weren't right");

    // The same at another width.
    let laying = hold("laying");
    cx.simulate_resize(size(px(900.), px(900.)));
    cx.run_until_parked();
    let was = held_at(cx);
    release(laying, cx);
    let (guesses, seen) = after(cx);
    assert_eq!((guesses, (seen.0, seen.1)), (0, was));
}

#[gpui::test]
fn a_picture_is_drawn_once_it_is_near_the_view(cx: &mut TestAppContext) {
    let text = |w: &str| format!("![First](1.png)\n\n{}\n\n![Last](2.png)\n\n{w}\n", (0..200).map(|i| format!("Line {i}, {w}.\n\n")).collect::<String>());
    let repo = Fixture::new(&[("a.md", text("old"), text("new"))]);
    for (name, w) in [("1.png", 300), ("2.png", 310)] {
        std::fs::write(repo.path.join(name), png(w, 100, 1)).unwrap();
    }
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "pictures"]);
    saved_by_default(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let drawn = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.previews.pictures_shown().len(), r.shown.layout.total()));
    let (n, total) = drawn(cx);
    assert_eq!(n, 1);
    scroll_to(&review, cx, |r| r.max_scroll());
    assert_eq!(drawn(cx), (2, total), "its room was there already");
}

#[gpui::test]
fn a_file_that_stays_the_same_is_not_read_anew(cx: &mut TestAppContext) {
    let repo = repo();
    saved_by_default(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let reading = |r: &Review, path: &str| r.shown.previews.reading_of(file_index(r, path)).unwrap();
    let gap = review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        crate::diff_pane::file_span(doc, file_index(r, "docs/long.md")).find(|&row| doc.read_row(row).is_some_and(|r| r.says.iter().all(Option::is_none))).unwrap()
    });
    open_gap(cx, gap, Modifiers::default());
    review.update(cx, |r, cx| r.select_file_at(file_index(r, "docs/long.md"), cx));
    let state = |r: &Review| (reading(r, "docs/long.md"), says(r, "docs/long.md"), selected(r));
    let (long, guide) = review.read_with(cx, |r, _| (state(r), reading(r, "docs/guide.md")));
    assert!(long.2.contains("Part 20"));
    // One file more over it, and another one changed.
    write(&repo, "a.ts", "new\n");
    write(&repo, "docs/guide.md", &NEW.replace("Done", "All done"));
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "more"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(file_index(r, "a.ts"), 0);
        assert_eq!(state(r), long);
        assert_ne!(reading(r, "docs/guide.md"), guide);
        assert!(says(r, "docs/guide.md").iter().any(|s| s.contains("All done")));
    });
}

#[gpui::test]
fn a_version_that_cant_be_read_is_not_a_change(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.md", OLD.into(), OLD.into()), ("b.ts", "one\n".into(), "two\n".into())]);
    write(&repo, "a.md", NEW);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let lines = review.read_with(cx, |r, _| says(r, "a.md"));
    std::fs::remove_file(repo.path.join("a.md")).unwrap();
    preview(&review, cx, "a.md");
    review.read_with(cx, |r, _| {
        assert_eq!(says(r, "a.md"), lines, "not all of it as removed");
        assert_eq!(r.notice.as_deref(), Some("Nothing to preview"));
    });
}

#[gpui::test]
fn copying_mixed_blocks_omits_deleted_rows_and_keeps_tabs(cx: &mut TestAppContext) {
    use crate::selection::{TextPos, TextSelection, selected_text};
    let old = "```ts\n\tlet n = 1;\nlet answer = n + 4;\n```\n\n| Key | Qty |\n| --- | --- |\n| ball | 2 |\n| 🍉 | 4 |\n| 🍐 | 8 |\n";
    let new = "```ts\n\tlet n = 2;\nlet answer = n + 4;\n```\n\n| Key | Qty |\n| --- | --- |\n| 🍉 | 4 |\n";
    let repo = Fixture::new(&[("a.md", old.into(), new.into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let copy = |text: &str, first: bool| {
            let row = passage(r, "a.md", text) as u32;
            let shown = &doc.said(row as usize, false).unwrap().text;
            let end = if first { shown.find('\n').unwrap() } else { shown.len() };
            selected_text(doc, &TextSelection::new(doc, TextPos { row, offset: 0 }, TextPos { row, offset: end as u32 }, SelSide::Unified))
        };
        assert_eq!(copy("let n", false), "\tlet n = 2;\nlet answer = n + 4;");
        assert_eq!(copy("let n", true), "\tlet n = 1;");
        assert_eq!(copy("Qty", false), "Key\tQty\n🍉\t4");
    });
}

/// A file with lines removed only is in one column in either layout.
#[gpui::test]
fn copying_a_file_in_one_column_omits_what_was_removed(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.md", "Alpha\nold\nomega\n".into(), "Alpha\nomega\n".into()), ("b.md", "Was.\n".into(), "Is.\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ["a.md", "b.md"].iter().for_each(|path| preview(&review, cx, path));
    for split in [false, true] {
        ws.update(cx, |w, cx| w.set_split(split, cx));
        cx.run_until_parked();
        review.update(cx, |r, cx| r.select_file_at(file_index(r, "a.md"), cx));
        review.read_with(cx, |r, _| assert_eq!(selected(r), "Alpha omega", "side by side: {split}"));
    }
    // The old column says what was there.
    review.update(cx, |r, _| {
        let row = passage(r, "b.md", "Was.") as u32;
        let end = |offset| crate::selection::TextPos { row, offset };
        r.shown.text_sel = Some(crate::selection::TextSelection::new(r.shown.doc.as_ref().unwrap(), end(0), end(4), SelSide::Old));
        assert_eq!(selected(r), "Was.");
    });
}

#[gpui::test]
fn a_selection_into_what_is_left_out_stays_in_another_width(cx: &mut TestAppContext) {
    let text = |name: &str| format!("{name} name\n\n") + &(1..=40).map(|i| format!("tail{i}\n\n")).collect::<String>();
    let repo = Fixture::new(&[("a.md", text("Old") + "End.\n", text("New") + "The end.\n")]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    let gap = |r: &Review, row: usize| {
        let left = f32::from(r.diff_scroll.bounds().left()) + r.code_left(0, SelSide::Unified);
        point(px(left + 60.), r.diff_scroll.bounds().top() + px(r.shown.layout.top(row) + r.shown.layout.height(row) / 2. - r.scroll_y()))
    };
    let (row, down, up) = review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let row = (0..doc.rows.len()).find(|&row| doc.rows[row].kind == RowKind::Read && doc.said(row, false).is_none()).unwrap();
        (row, (place(r, "a.md", "il1", SelSide::Unified), gap(r, row)), (place(r, "a.md", "il40", SelSide::Unified), gap(r, row)))
    });
    // Out of the part over it, and out of the part under it.
    for ((from, to), width) in [(down, 1040.), (up, 1440.)] {
        drag(cx, from, to);
        let was = review.read_with(cx, |r, _| selected(r));
        assert!(was.contains("tail") && !was.contains("name") && !was.contains("end"), "over row {row}: {was}");
        cx.simulate_resize(size(px(width), px(900.)));
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| selected(r)), was);
    }
}

/// The plus of a passage, and its menu, comment on what is selected in it as C does.
#[gpui::test]
fn every_way_to_comment_is_on_the_version_selected(cx: &mut TestAppContext) {
    let text = |n: &str| format!("Retries happen {n} times, with a pause.\n");
    let repo = Fixture::new(&[("a.md", text("three"), text("five"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    for (word, side) in [("three", Side::Old), ("five", Side::New)] {
        review.update(cx, |r, _| {
            let row = passage(r, "a.md", word);
            let doc = r.shown.doc.as_ref().unwrap();
            let at = doc.said(row, false).unwrap().text.find(word).unwrap() as u32;
            let end = |offset| crate::selection::TextPos { row: row as u32, offset };
            r.shown.text_sel = Some(crate::selection::TextSelection::new(doc, end(at), end(at + word.len() as u32), SelSide::Unified));
            assert_eq!(r.plus_lines(row, SelSide::Unified), Some((file_index(r, "a.md"), side, 1, 1)), "{word}");
        });
    }
}

/// The numbers of a list take more room once one has another digit: its texts have less.
#[gpui::test]
fn a_list_whose_numbers_grow_is_as_high_as_it_reads(cx: &mut TestAppContext) {
    let list = |n: usize| (1..=n).map(|i| format!("{i}. {}\n", "iiii ".repeat(i * 3 + 20))).collect::<String>();
    let repo = Fixture::new(&[("a.md", String::new(), list(9))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    let mut wrong = Vec::new();
    for width in (900..1000).step_by(4) {
        cx.simulate_resize(size(px(width as f32), px(900.)));
        for n in [9, 10] {
            write(&repo, "a.md", &list(n));
            git(&repo.path, &["commit", "-q", "-a", "--allow-empty", "-m", "more"]);
            refresh(&review, cx);
            review.read_with(cx, |r, _| {
                let doc = r.shown.doc.as_ref().unwrap();
                let shown = |row: &usize| doc.rows[*row].kind == RowKind::Read;
                wrong.extend((0..doc.rows.len()).filter(shown).filter(|&row| !r.shown.previews.is_as_high_as_shown(0, doc.rows[row].index as usize)).map(|row| (width, n, row)));
            });
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Items count on from the first: only that one's number is told of.
#[gpui::test]
fn a_list_that_begins_with_another_number_is_a_change(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[
        ("a.md", "9. Payment due\n10. Reminder\n".into(), "10. Payment due\n11. Reminder\n".into()),
        ("b.md", "1. One\n2. Two\n".into(), "1. None\n2. One\n3. Two\n".into()),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ["a.md", "b.md"].iter().for_each(|path| preview(&review, cx, path));
    review.read_with(cx, |r, _| {
        assert_eq!(says(r, "a.md"), ["#", "Payment due", "Payment due", "Reminder"]);
        assert_eq!(says(r, "b.md"), ["#", "None", "One", "Two"]);
        let changed = |path: &str| crate::diff_pane::file_span(r.shown.doc.as_ref().unwrap(), file_index(r, path)).filter(|&row| r.is_change(row)).count();
        assert_eq!((changed("a.md"), changed("b.md")), (2, 1));
    });
}

#[gpui::test]
fn precise_comments_use_the_selected_code_line(cx: &mut TestAppContext) {
    let code = |n| format!("```rust\nlet x = {n};\nlet total = x + 3;\n```\n");
    let repo = Fixture::new(&[("a.md", code(2), code(4))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    let pos = review.read_with(cx, |r, _| place(r, "a.md", "total", SelSide::Unified));
    drag(cx, pos, pos + point(px(18.), px(0.)));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    cx.simulate_input("only the total");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    assert_eq!((t.side, t.start, t.end), (Side::New, 3, 3));
}

#[gpui::test]
fn inserted_code_and_table_rows_leave_the_next_match_level(cx: &mut TestAppContext) {
    let source =
        |insert: &str, row: &str| format!("```\nstart\n{insert}prepare\nfinish\n```\n\n| Key | Qty |\n| --- | --- |\n| first | 1 |\n{row}| second | 4 |\n");
    let repo = Fixture::new(&[("a.md", source("", "") + "\nObsolete.\n", source("extra\n", "| inserted | 3 |\n"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        for word in ["prepare", "second"] {
            let at = |side| place(r, "a.md", word, side);
            assert_eq!(at(SelSide::Old).y, at(SelSide::New).y, "{word}");
            let row = passage(r, "a.md", word);
            let old = &r.shown.doc.as_ref().unwrap().said(row, false).unwrap().text;
            assert!(!old.contains("extra") && !old.contains("inserted") && !old.contains("\n\n"));
        }
    });
}

#[gpui::test]
fn a_list_goes_on_beside_a_tall_block(cx: &mut TestAppContext) {
    let old = "# Guide\n\n```\na\nb\nc\nd\ne\nf\ng\nh\n```\nGranite\n\n## Shared\n";
    let new = "# Guide\n\n- Ocean\n- Coral\n- Beach\n\n## Shared\n";
    let repo = Fixture::new(&[("a.md", old.into(), new.into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    let at = |r: &Review, word, side| place(r, "a.md", word, side);
    review.read_with(cx, |r, _| {
        assert!(at(r, "Beach", SelSide::New).y < at(r, "Granite", SelSide::Old).y);
        assert_eq!(at(r, "Shared", SelSide::Old).y, at(r, "Shared", SelSide::New).y);
    });
    for (side, word) in [(SelSide::New, "Beach"), (SelSide::Old, "Granite")] {
        let position = review.read_with(cx, |r, _| at(r, word, side));
        cx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: 3, first_mouse: false });
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!(selected(r), word));
    }
    cx.simulate_resize(size(px(1040.), px(900.)));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(selected(r), "Granite"));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    cx.simulate_input("This was on the left");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    assert_eq!((t.side, t.start, t.end), (Side::Old, 13, 13));
}

#[gpui::test]
fn blocks_on_the_same_source_line_keep_their_own_selection(cx: &mut TestAppContext) {
    use crate::selection::{TextPos, TextSelection};
    let repo = Fixture::new(&[("a.md", "Old\n".into(), "![First](one.png) ![Second](two.png)\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    review.update(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let row = passage(r, "a.md", "Second") as u32;
        r.shown.text_sel = Some(TextSelection::new(doc, TextPos { row, offset: 0 }, TextPos { row, offset: 6 }, SelSide::Unified));
        r.rows_changed();
        assert_eq!(selected(r), "Second");
    });
}

#[gpui::test]
fn large_rewrites_load_pictures_near_their_actual_position(cx: &mut TestAppContext) {
    let old = format!("# Guide\n\n```\n{}```\n\nGranite\n\n## End\n", "x\n".repeat(220));
    let new = format!("# Guide\n\n{}![Lake](lake.png)\n\n{}## End\n", "Coral\n\n".repeat(120), "Anemone\n\n".repeat(280));
    let repo = Fixture::new(&[("a.md", old, new)]);
    std::fs::write(repo.path.join("lake.png"), png(300, 100, 1)).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "picture"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    preview(&review, cx, "a.md");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    let drawn = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.previews.pictures_shown().len());
    assert_eq!(drawn(cx), 0);
    let laying = hold("laying");
    cx.simulate_resize(size(px(1000.), px(900.)));
    cx.run_until_parked();
    scroll_to(&review, cx, |r| {
        let row = passage(r, "a.md", "Lake");
        r.shown.layout.top(row) + r.block_offset(row, false) - r.head_h()
    });
    let pos = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| {
            let row = passage(r, "a.md", "Lake");
            r.shown.layout.top(row) + r.block_offset(row, false) - r.scroll_y()
        })
    };
    let was = pos(cx);
    release(laying, cx);
    assert!((pos(cx) - was).abs() < 1.);
    assert_eq!(drawn(cx), 1);
    cx.simulate_keystrokes("cmd-=");
    cx.run_until_parked();
    assert!(pos(cx).abs() < 100.);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("Granite");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let pos = place(r, "a.md", "Granite", SelSide::Old);
        assert!(r.diff_scroll.bounds().contains(&pos));
        let m = r.highlights().1.unwrap();
        assert!(r.read_match_at(passage(r, "a.md", "Granite"), m).is_some());
    });
}

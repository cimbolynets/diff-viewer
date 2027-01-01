//! What is drawn and what acts on it agree: menus and drags over a diff that changes, lines that
//! are cut or wrapped, characters of other widths, and places out of view.

use super::*;
use crate::selection::{SelSide, TextPos, TextSelection};
use crate::theme::metrics;
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, point};

fn write(repo: &Fixture, name: &str, text: &str) {
    std::fs::write(repo.path.join(name), text).unwrap();
}

/// Window point over column `col` of `path`'s line `no`.
fn over(r: &Review, path: &str, no: u32, col: f32) -> Point<Pixels> {
    let (x, y) = (r.code_x0(SelSide::Unified) + col * metrics().char_w, r.shown.layout.top(row_of(r, path, no)) - r.scroll_y() + 5.);
    r.diff_scroll.bounds().origin + point(px(x), px(y))
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton, click_count: usize) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(MouseDownEvent { position: at, click_count, button, ..Default::default() });
    cx.simulate_event(MouseUpEvent { position: at, click_count, button, ..Default::default() });
    cx.run_until_parked();
}

/// `main` with b.txt changed on disk, and what else a test changes there.
fn three() -> Fixture {
    let file = |t: &str| (t.to_owned(), t.to_owned());
    let (b, c) = (file("b\n"), file("c\n"));
    let repo = Fixture::new(&[("a.txt", "start\n".into(), "new\n".into()), ("b.txt", b.0, b.1), ("c.txt", c.0, c.1)]);
    write(&repo, "b.txt", "after\n");
    repo
}

/// How far below the pointer Comment is in the menu of a name: under Copy, Select All and Search
/// Repository.
const COMMENT: f32 = 115.;

#[gpui::test]
fn an_open_menu_never_acts_on_another_file(cx: &mut TestAppContext) {
    // Select All and Comment, by how far below the pointer they are.
    for (item, others) in [(43., false), (COMMENT, true)] {
        let repo = three();
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
        let review = active(&ws, cx);
        let at = review.read_with(cx, |r, _| over(r, "b.txt", 1, 1.));
        press(cx, at, MouseButton::Right, 1);
        write(&repo, "b.txt", "b\n");
        if others {
            write(&repo, "c.txt", "totally different\n");
        }
        refresh(&review, cx);
        press(cx, at + point(px(60.), px(item)), MouseButton::Left, 1);
        review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty() && r.selection_text().is_none()));
    }
}

/// A path both deleted and added: the menu opens the one it was opened on, also once the diff is
/// read again.
#[gpui::test]
fn a_menu_opens_the_one_of_two_files_at_a_path_it_was_opened_on(cx: &mut TestAppContext) {
    use dv_core::tree::TreeRowKind;
    for (added, again) in [(true, false), (false, false), (true, true)] {
        let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into())]);
        git(&repo.path, &["rm", "-q", "--cached", "a.ts"]);
        write(&repo, "a.ts", "new content\nat path\n");
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
        let review = active(&ws, cx);
        review.update(cx, |r, cx| r.select(crate::commits_view::Selection::Wip, cx));
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| r.shown.sel.clone()), crate::commits_view::Selection::Wip);
        let row = review.read_with(cx, |r, _| {
            let files = &r.shown.doc.as_ref().unwrap().diff.files;
            r.shown.tree_rows.iter().position(|row| matches!(row.kind, TreeRowKind::File { file } if files[file].old_path.is_none() == added)).unwrap()
        });
        let at = super::explorer::bounds(cx, &format!("tree-row-{row}")).unwrap().center();
        press(cx, at, MouseButton::Right, 1);
        if again {
            write(&repo, "b.ts", "other\n");
            refresh(&review, cx);
        }
        cx.press("down enter");
        cx.run_until_parked();
        let text = if added { "new content\nat path\n" } else { "base\nfirst\n" };
        active(&ws, cx).read_with(cx, |r, _| assert_eq!((r.file.is_some(), contents(r).as_str()), (true, text), "added {added}, again {again}"));
    }
}

/// The file it was opened on gone since: it acts on no other at its path.
#[gpui::test]
fn a_menu_on_a_file_gone_since_acts_on_no_other_at_its_path(cx: &mut TestAppContext) {
    use dv_core::tree::TreeRowKind;
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into())]);
    git(&repo.path, &["rm", "-q", "--cached", "a.ts"]);
    write(&repo, "a.ts", "new content\nat path\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(crate::commits_view::Selection::Wip, cx));
    cx.run_until_parked();
    let row = review.read_with(cx, |r, _| {
        let files = &r.shown.doc.as_ref().unwrap().diff.files;
        r.shown.tree_rows.iter().position(|row| matches!(row.kind, TreeRowKind::File { file } if files[file].old_path.is_none())).unwrap()
    });
    let at = super::explorer::bounds(cx, &format!("tree-row-{row}")).unwrap().center();
    press(cx, at, MouseButton::Right, 1);
    std::fs::remove_file(repo.path.join("a.ts")).unwrap();
    refresh(&review, cx);
    cx.press("down enter");
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert!(r.file.is_none() && r.notice.as_ref().is_some_and(|n| n.contains("Not in this diff")), "{:?}", r.notice));
}

#[gpui::test]
fn a_menu_acts_on_its_line_wherever_that_is_by_now(cx: &mut TestAppContext) {
    let repo = three();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let at = review.read_with(cx, |r, _| over(r, "b.txt", 1, 1.));
    press(cx, at, MouseButton::Right, 1);
    write(&repo, "a.txt", "new\nand\nthree\nmore\n");
    refresh(&review, cx);
    press(cx, at + point(px(60.), px(COMMENT)), MouseButton::Left, 1);
    review.read_with(cx, |r, _| match r.comments.drafts.first().expect("a composer").on() {
        crate::comments::DraftOn::New(on) => assert_eq!(on.at.path, "b.txt"),
        other => panic!("{other:?}"),
    });
}

/// The thumb of the diff's scrollbar is round: its ends are over and under the marks of what is in view.
#[gpui::test]
fn the_diffs_scrollbar_is_dragged_by_either_end_of_its_thumb(cx: &mut TestAppContext) {
    let repo = three();
    write(&repo, "b.txt", &"b\n".repeat(900));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let y = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.scroll_y());
    let (marks, max) = review.read_with(cx, |r, _| (r.ruler.bounds.get().unwrap(), r.max_scroll()));
    let at = |y: Pixels| point(marks.center().x, y);
    let (over, under) = (at(marks.top() - px(4.)), at(marks.bottom() + px(4.)));
    for (from, to, before, after) in [(over, under + point(px(0.), px(200.)), 0., max), (under, over - point(px(0.), px(200.)), max, 0.)] {
        cx.simulate_mouse_move(from, None, Modifiers::default());
        cx.simulate_event(MouseDownEvent { position: from, click_count: 1, button: MouseButton::Left, ..Default::default() });
        cx.run_until_parked();
        assert_eq!(y(cx), before, "a press alone moves nothing");
        for part in [0.1, 0.5, 1.] {
            cx.simulate_mouse_move(from + (to - from) * part, Some(MouseButton::Left), Modifiers::default());
        }
        cx.simulate_event(MouseUpEvent { position: to, button: MouseButton::Left, ..Default::default() });
        cx.run_until_parked();
        assert_eq!(y(cx), after);
    }
}

#[gpui::test]
fn a_scrollbar_dragged_while_its_file_goes_away(cx: &mut TestAppContext) {
    let repo = three();
    write(&repo, "b.txt", &format!("{}\n", "b".repeat(900)));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let at = review.read_with(cx, |r, _| {
        let (x, y) = (r.code_x0(SelSide::Unified) + 10., r.shown.layout.total() - r.scroll_y() - 5.);
        r.diff_scroll.bounds().origin + point(px(x), px(y))
    });
    let to = |cx: &mut VisualTestContext, dx: f32| cx.simulate_mouse_move(at + point(px(dx), px(0.)), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(MouseDownEvent { position: at, click_count: 1, button: MouseButton::Left, ..Default::default() });
    to(cx, 12.);
    to(cx, 35.);
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.file_x(file_index(r, "b.txt")) > 0.));
    write(&repo, "b.txt", "b\n");
    refresh(&review, cx);
    to(cx, 41.);
    cx.run_until_parked();
}

#[gpui::test]
fn the_keys_comment_on_nothing_under_the_pinned_header(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/a.ts", 60)));
    let at = review.read_with(cx, |r, _| r.diff_scroll.bounds().origin + point(px(400.), px(r.head_h() / 2.)));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    focus_diff(&review, cx);
    cx.press("c");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert!(r.comments.drafts.is_empty());
        let crate::review::MenuTarget::File { path, line, .. } = r.target_at(at).unwrap() else { panic!() };
        assert_eq!((path.as_str(), line), ("src/a.ts", None));
    });
}

#[gpui::test]
fn find_goes_on_in_the_file_shown(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", "old\n".into(), "a only word\n".into()), ("b.txt", "old\n".into(), "b only word\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    focus_diff(&review, cx);
    cx.press("shift-j cmd-f");
    cx.simulate_input("word");
    cx.press("enter");
    review.read_with(cx, |r, _| assert_eq!(current_text(r).as_deref(), Some("b only word")));
    focus_diff(&review, cx);
    cx.press("shift-k cmd-g");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((current_text(r).as_deref(), r.current_file()), (Some("a only word"), Some(0))));
    // Nothing is found in what is filtered out, and it is once that is back.
    set_filter(&review, cx, "nothing-like-this");
    focus_diff(&review, cx);
    cx.press("cmd-g");
    review.read_with(cx, |r, _| assert_eq!(current_text(r), None));
    set_filter(&review, cx, "");
    focus_diff(&review, cx);
    cx.press("cmd-g");
    review.read_with(cx, |r, _| assert!(current_text(r).is_some()));
}

/// What lays out every tab lays out a tab out of sight when it is shown again, as the one in
/// sight, at the line it was at.
#[gpui::test]
fn a_tab_out_of_sight_is_laid_out_when_shown_again(cx: &mut TestAppContext) {
    let long = |i| if i % 10 == 0 { format!("{i} {}", "x".repeat(300)) } else { format!("ln {i}") };
    let repo = Fixture::new(&[("a.txt", lines(200, |i| format!("ln {i}")), lines(200, long))]);
    let (ws, cx) = open(cx, &repo.path);
    cx.simulate_resize(size(px(1000.), px(600.)));
    cx.run_until_parked();
    let first = active(&ws, cx);
    first.update(cx, |r, _| r.set_scroll_y(r.shown.layout.top(row_of(r, "a.txt", 121))));
    let top = |r: &Entity<Review>, cx: &mut VisualTestContext| r.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().rows[r.top_row()].line());
    let at = top(&first, cx);
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(first.read(cx).tab_spec(cx), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    let looks = |r: &Entity<Review>, cx: &mut VisualTestContext| r.read_with(cx, |r, _| (r.shown.doc.as_ref().unwrap().layout(), r.shown.layout.total()));
    let (shown, before) = (looks(&second, cx), looks(&first, cx));
    assert_eq!(shown.0, dv_core::Layout::Split);
    assert_eq!(before.0, dv_core::Layout::Unified, "out of sight, as it was");
    assert!(shown.1 > before.1, "wrapped");
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    assert_eq!(looks(&first, cx), shown);
    assert_eq!(top(&first, cx), at);
}

#[gpui::test]
fn a_match_far_down_a_wrapped_line_is_in_view(cx: &mut TestAppContext) {
    let long = |i| if i == 50 { format!("{}NEEDLE", "x".repeat(900)) } else { format!("ln {i}") };
    let repo = Fixture::new(&[("a.txt", String::new(), lines(100, long))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_resize(size(px(1000.), px(600.)));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    cx.press("cmd-f");
    cx.simulate_input("NEEDLE");
    cx.press("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let m = r.highlights().1.unwrap();
        let doc = r.shown.doc.as_ref().unwrap();
        let cuts = crate::wrap::breaks(doc.display_text(m.line as usize), r.file_wrap_cols(0).unwrap());
        let k = cuts.iter().filter(|&&b| b <= m.start as usize).count();
        assert!(k > 3, "far down");
        let y = r.shown.layout.top(doc.line_row(m.line).unwrap() as usize) + k as f32 * metrics().line_h - r.nav_y();
        assert!(y >= r.head_h() && y + metrics().line_h <= r.viewport_height(), "{y} of {}", r.viewport_height());
    });
}

#[gpui::test]
fn lines_shown_around_the_hunks_stay_when_another_file_changes(cx: &mut TestAppContext) {
    let base = lines(500, |i| format!("// content {i}"));
    let changed = base.replace("content 10\n", "first\n").replace("content 490\n", "last\n");
    let repo = Fixture::new(&[("a.ts", base, changed), ("b.ts", "base\n".into(), "new\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.expand(0, 1, true, cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(200) - r.head_h());
    let reading = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        (doc.row_text(&doc.rows[r.top_row()]).to_owned(), r.scroll_y())
    };
    let before = review.read_with(cx, |r, _| reading(r));
    write(&repo, "b.ts", "more\n");
    git(&repo.path, &["commit", "-q", "-am", "other"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("more\n"));
        assert_eq!(reading(r), before);
    });
}

#[gpui::test]
fn a_file_open_already_goes_to_the_line_as_it_is_now(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.open_file(file_index(r, "src/b.ts"), Some(1), cx));
    cx.run_until_parked();
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    let b = std::fs::read_to_string(repo.path.join("src/b.ts")).unwrap();
    write(&repo, "src/b.ts", &(lines(90, |i| format!("// above {i}")) + &b));
    git(&repo.path, &["commit", "-q", "-am", "above"]);
    refresh(&review, cx);
    review.update(cx, |r, cx| r.open_file(file_index(r, "src/b.ts"), Some(90), cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "src/b.ts", 90))));
}

#[gpui::test]
fn what_a_cut_line_leaves_out_is_said_and_not_copied_unseen(cx: &mut TestAppContext) {
    let start = format!(" {} token", "x".repeat(993));
    let repo = Fixture::new(&[("a.txt", format!("{start}; old\n"), format!("{start}; UNSEEN\n"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, _| {
        let row = row_of(r, "a.txt", 1);
        let doc = r.shown.doc.as_ref().unwrap();
        let line = doc.rows[row].index as usize;
        assert_eq!(crate::diff_pane::shown_text(doc, line), format!("{start} ⋯ 8 more, changed"));
        let copied = |from: usize, to: usize| {
            let at = |offset: usize| TextPos { row: row as u32, offset: offset as u32 };
            crate::selection::selected_text(doc, &TextSelection::new(doc, at(from), at(to), SelSide::Unified))
        };
        assert_eq!(copied(995, 1000), "token");
        assert_eq!(copied(0, 1000), format!("{start}; UNSEEN"), "the whole line is");
        // Its end can be scrolled to.
        let end = (start.len() + " ⋯ 8 more, changed".chars().count()) as f32 * metrics().char_w;
        assert!(r.max_x(0) + r.code_width(0) >= end - 0.5);
    });
}

#[gpui::test]
fn narrow_panes_show_the_ends_of_their_lines(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", "old text on the left\n".into(), "new text on right\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    let room = |r: &Review| {
        let m = metrics();
        (r.row_w() - 1.) / 2. - m.gutter_w - m.sign_w
    };
    review.update(cx, |r, _| {
        let (room, longest) = (room(r), 20. * metrics().char_w);
        assert!(room < 8. * metrics().char_w && room > metrics().char_w, "{room}");
        assert!(r.max_x(0) + room >= longest, "{} + {room} of {longest}", r.max_x(0));
    });
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.file_wrap_cols(0).unwrap() as f32 * metrics().char_w <= room(r)));
}

#[gpui::test]
fn a_changed_line_ending_is_shown(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[
        ("a.txt", "foo\nsame\n".into(), "foo\r\nsame\n".into()),
        ("dos.txt", "foo\r\nsame\r\n".into(), "bar\r\nsame\r\n".into()),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let shown = |path: &str| doc.diff.files[file_index(r, path)].line_range().map(|l| crate::diff_pane::shown_text(doc, l as usize).into_owned()).collect::<Vec<_>>();
        assert_eq!(shown("a.txt"), ["foo", "foo␍", "same"]);
        assert_eq!(shown("dos.txt"), ["foo", "bar", "same"], "nothing to tell apart");
    });
    // Undone, the same text is another diff.
    write(&repo, "a.txt", "foo\nsame\n");
    git(&repo.path, &["commit", "-q", "-am", "undone"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().diff.files.iter().all(|f| f.path() != "a.txt")));
}

/// One character can be everywhere: what is kept of a search has a limit.
#[gpui::test]
fn a_search_that_matches_everything_stays_small(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", String::new(), lines(2_000, |_| "x".repeat(60))), ("b.txt", String::new(), "x\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update_in(cx, |r, window, cx| r.set_query_text("x", window, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!((r.search.matches.len(), r.search.more), (crate::review::MAX_MATCHES, true));
        assert_eq!(r.results_summary().as_ref(), "100,000+ in 1 file");
    });
    review.update_in(cx, |r, window, cx| r.step_match(true, window, cx));
    review.read_with(cx, |r, _| assert_eq!(r.results_summary().as_ref(), "1 / 100,000+"));
    // Across commits too.
    search_commits(&review, cx, "");
    cx.run_until_parked();
    review.update(cx, |r, cx| r.rerun_commit_search(cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.all_hits.as_ref().unwrap().total, crate::review::MAX_MATCHES);
        assert_eq!(r.all_hits_summary().unwrap().as_ref(), "100,000+ in 1 commit");
    });
}

#[gpui::test]
fn patches_read_for_a_search_go_once_it_is_over(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "first");
    cx.run_until_parked();
    let over = |cx: &mut VisualTestContext, secs: u64| {
        cx.executor().advance_clock(std::time::Duration::from_secs(secs));
        cx.run_until_parked();
        review.read_with(cx, |r, _| r.patches.is_none() && r.patches_loading.is_none())
    };
    assert!(!over(cx, 600), "still searching");
    review.update_in(cx, |r, window, cx| r.set_query_text("", window, cx));
    assert!(!over(cx, 5), "typing again needs them");
    review.update_in(cx, |r, window, cx| r.set_query_text("second", window, cx));
    assert!(!over(cx, 600));
    review.update_in(cx, |r, window, cx| r.set_query_text("", window, cx));
    assert!(over(cx, 120));
    review.update_in(cx, |r, window, cx| r.set_query_text("second", window, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.all_hits.as_ref().unwrap().total > 0));
}

/// A class, with a method added in its body or not.
fn class(added: bool) -> String {
    let mut s = String::from("export class Templates {\n  constructor(private storage: Storage) {}\n\n");
    s += "  async list(owner: string): Promise<Template[]> {\n    const rows = await this.storage.list(owner);\n    return rows.map(toTemplate);\n  }\n\n";
    if added {
        s += "  readTemplate(template: Template): Promise<Buffer> {\n    return this.storage.downloadBlob(template.blobPath);\n  }\n\n";
    }
    s + "  async getMetadata(taskId: string): Promise<Response> {\n    await this.requireApp(taskId);\n    return toResponse(await this.getTemplate(taskId));\n  }\n}\n"
}

/// The spans each line of `path` shows; those it has highlighted from the start of `text`, its
/// new side; and those of its hunks alone.
fn highlighted(r: &Review, path: &str, text: &str) -> [Vec<Vec<dv_core::highlight::Span>>; 3] {
    let doc = r.shown.doc.as_ref().unwrap();
    let f = file_index(r, path);
    let per_line = |s: dv_core::highlight::FileSpans| {
        let mut at = 0;
        s.counts.iter().map(|&n| (s.spans[at..at + n as usize].to_vec(), at += n as usize).0).collect()
    };
    [
        doc.diff.files[f].line_range().map(|l| doc.highlights.line(l as usize).to_vec()).collect(),
        per_line(dv_core::highlight::highlight_file_head_in(&doc.diff, f, u32::MAX, Some(text))),
        per_line(dv_core::highlight::highlight_file_head_in(&doc.diff, f, u32::MAX, None)),
    ]
}

#[gpui::test]
fn hunks_are_highlighted_as_in_their_files_first_and_later_and_in_a_commit(cx: &mut TestAppContext) {
    // src/a.ts is on the first screen; src/z.ts comes after more than a screen of src/m.ts.
    let repo = Fixture::new(&[
        ("src/a.ts", class(false), class(true)),
        ("src/m.ts", String::new(), lines(200, |i| format!("export const m{i} = {i};"))),
        ("src/z.ts", class(false), class(true)),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let check = |cx: &mut VisualTestContext, what: &str, paths: &[&str]| {
        review.read_with(cx, |r, _| {
            for path in paths {
                let [shown, read, alone] = highlighted(r, path, &class(true));
                assert_ne!(read, alone, "the class makes a difference");
                assert_eq!(shown, read, "{what}: {path} as in its file");
            }
        })
    };
    let pending = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().highlight_pending());
    // The first screen, as the diff was read; the rest in the background (after the first frame).
    check(cx, "the first screen", &["src/a.ts"]);
    assert!(pending(cx));
    review.update(cx, |r, cx| r.highlight(cx));
    cx.run_until_parked();
    assert!(!pending(cx));
    check(cx, "later", &["src/a.ts", "src/z.ts"]);
    // A commit's first screen.
    cx.press("ctrl-2");
    click(cx, "commit-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, nth(r, 0)));
    check(cx, "the commit", &["src/a.ts"]);
}

/// Of a lock file, a folded one and one that is filtered out, nothing is highlighted until it shows.
#[gpui::test]
fn what_doesnt_show_is_highlighted_once_it_does(cx: &mut TestAppContext) {
    let text = |name: &str| lines(80, |i| format!("const {name}{i} = 'text';"));
    let repo = Fixture::new(&[("a.ts", String::new(), text("a")), ("b.ts", String::new(), text("b")), ("c.ts", String::new(), text("c")), ("package-lock.json", String::new(), lines(80, |i| format!("\"d{i}\": \"text\",")))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let coloured = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            let doc = r.shown.doc.as_ref().unwrap();
            let is = |f: &dv_core::model::FileDiff| f.line_range().all(|l| !doc.highlights.line(l as usize).is_empty());
            doc.diff.files.iter().map(is).collect::<Vec<_>>()
        })
    };
    // Before the first frame's work is done, two go out of sight.
    review.update_in(cx, |r, window, cx| {
        r.toggle_fold(1, cx);
        r.set_filter_for_script("!c.ts", window, cx);
        r.highlight(cx);
    });
    assert_eq!(coloured(cx), [true, false, false, false]);
    review.update(cx, |r, cx| r.toggle_fold(1, cx));
    assert_eq!(coloured(cx), [true, true, false, false]);
    review.update_in(cx, |r, window, cx| r.set_filter_for_script("", window, cx));
    assert_eq!(coloured(cx), [true, true, true, false]);
    review.update(cx, |r, cx| r.toggle_card(3, cx));
    assert_eq!(coloured(cx), [true, true, true, true]);
}

/// The rows of a wrapped line go on under its first character: what is pointed at there, and where
/// a name is drawn, is what is seen.
#[gpui::test]
fn a_wrapped_line_is_pointed_at_where_it_is_drawn(cx: &mut TestAppContext) {
    let long = |word: &str| format!("fn a() {{\n\t\tlet {word} = call(first_argument, second_argument, third_argument, fourth_argument, fifth_argument);\n}}\n");
    let repo = Fixture::new(&[("a.rs", long("one"), long("other"))]);
    let (ws, cx) = open(cx, &repo.path);
    cx.simulate_resize(size(px(1300.), px(700.)));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_split(true, cx));
    focus_diff(&review, cx);
    cx.press("alt-z");
    assert!(review.read_with(cx, |r, _| r.wrap));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let row = row_of(r, "a.rs", 2);
        let side = SelSide::New;
        let text = crate::selection::row_text(r.shown.doc.as_ref().unwrap(), row, side).unwrap().to_owned();
        let m = crate::theme::metrics();
        let (origin, first) = (r.diff_scroll.bounds().origin, r.boxes(row, side, &(2..3))[0]);
        let mut rows = std::collections::BTreeSet::new();
        for (i, _) in text.char_indices().skip(2) {
            let b = r.boxes(row, side, &(i..i + 1))[0];
            rows.insert(b.y as i32);
            assert!(b.x >= first.x - 0.5, "{i}: {b:?} is left of the line's first character");
            let p = origin + gpui::point(px(b.x + b.w * 0.25), px(b.y - r.nav_y() + m.line_h / 2.));
            assert_eq!(r.pos_at(p, side, true).unwrap().offset as usize, i, "at {b:?}");
        }
        assert!(rows.len() > 2, "it is wrapped");
        assert_eq!(r.shown.layout.height(row), rows.len() as f32 * m.line_h);
    });
}

/// A diff of 80 files in eight folders, more than the tree has room for.
fn many_files(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let files: Vec<(String, String, String)> = (10..90).map(|i| (format!("src/part{}/f{i}.ts", i / 10), String::new(), lines(30, |l| format!("{i} {l}")))).collect();
    let files: Vec<(&str, String, String)> = files.iter().map(|(p, a, b)| (p.as_str(), a.clone(), b.clone())).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    (repo, ws, cx)
}

/// Which file is read is marked in the tree, which stays where it is scrolled to: also after another
/// list was in its place.
#[gpui::test]
fn the_tree_is_scrolled_by_hand_alone(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = many_files(cx);
    let review = active(&ws, cx);
    let y = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| f32::from(-r.list_scroll().offset().y));
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/part8/f85.ts", 2)));
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/part8/f85.ts"))));
    assert_eq!(y(cx), 0.);
    let to = |at: f32, cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| {
            r.list_scroll().set_offset(gpui::point(px(0.), px(-at)));
            cx.notify();
        });
        cx.run_until_parked();
    };
    to(300., cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/part1/f11.ts", 20)));
    assert_eq!(y(cx), 300.);
    for panel in [crate::commits_view::Panel::Commits, crate::commits_view::Panel::Comments] {
        for (panel, there) in [(panel, 0.), (crate::commits_view::Panel::Files, 300.)] {
            review.update(cx, |r, cx| r.set_panel(panel, cx));
            cx.run_until_parked();
            assert_eq!(y(cx), there);
        }
    }
    for (query, there) in [("75 1", 0.), ("", 300.)] {
        review.update_in(cx, |r, window, cx| r.set_query_text(query, window, cx));
        cx.run_until_parked();
        assert_eq!(y(cx), there);
    }
}

/// The tree is where it was left after a commit too, and what isn't about it leaves it there.
#[gpui::test]
fn the_tree_is_where_it_was_left(cx: &mut TestAppContext) {
    use crate::commits_view::{Panel, Selection};
    let (_repo, ws, cx) = many_files(cx);
    let review = active(&ws, cx);
    let y = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| f32::from(-r.list_scroll().offset().y));
    let to = |at: f32, cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| {
            r.list_scroll().set_offset(gpui::point(px(0.), px(-at)));
            cx.notify();
        });
        cx.run_until_parked();
    };
    let panel = |panel: Panel, cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.set_panel(panel, cx));
        cx.run_until_parked();
    };
    let select = |sel: Selection, cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.select(sel.clone(), cx));
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| r.shown.sel.clone()), sel);
    };
    to(300., cx);
    let first = nth_of(&review, cx, 0);
    for other in [Panel::Commits, Panel::Comments, Panel::Files] {
        panel(other, cx);
        select(first.clone(), cx);
        select(Selection::All, cx);
        panel(Panel::Files, cx);
        assert_eq!(y(cx), 300., "{other:?}");
    }
    // A commit's own files, which two of the panel's tabs list.
    select(first, cx);
    assert_eq!(y(cx), 0., "from the top");
    to(200., cx);
    for other in [Panel::Commits, Panel::Files, Panel::Comments, Panel::Files] {
        panel(other, cx);
        assert_eq!(y(cx), if other == Panel::Comments { 0. } else { 200. }, "{other:?}");
    }
    select(Selection::All, cx);
    assert_eq!(y(cx), 300.);
    // How to search, with nothing searched for.
    review.update(cx, |r, cx| r.toggle_search_opt(|o| o.case_sensitive = !o.case_sensitive, cx));
    cx.run_until_parked();
    assert_eq!(y(cx), 300.);
    for scope in [crate::found::Scope::Repository, crate::found::Scope::Diff] {
        review.update_in(cx, |r, window, cx| r.pick_scope(scope, window, cx));
        cx.run_until_parked();
        assert_eq!(y(cx), 300., "{scope:?}");
    }
}

/// Going to a file of a kind that is hidden adds its row, and the others stay where they are.
#[gpui::test]
fn the_tree_stays_in_place_as_a_hidden_file_is_shown(cx: &mut TestAppContext) {
    let mut files: Vec<(String, String, String)> = (10..90).map(|i| (format!("src/part{}/f{i}.ts", i / 10), String::new(), format!("{i}\n"))).collect();
    files.push(("src/part2/f20.test.ts".into(), String::new(), "test\n".into()));
    let repo = Fixture::new(&files.iter().map(|(p, a, b)| (p.as_str(), a.clone(), b.clone())).collect::<Vec<_>>());
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![crate::file_mark::Kind::Test]));
    cx.run_until_parked();
    let at = |r: &Review, label: &str| r.shown.tree_rows.iter().position(|t| t.label == label).map(|ix| r.shown.tree_layout.top(ix) + f32::from(r.list_scroll().offset().y));
    review.update(cx, |r, cx| {
        let row = r.shown.tree_rows.iter().position(|t| t.label == "f55.ts").unwrap();
        r.list_scroll().set_offset(gpui::point(px(0.), px(100. - r.shown.tree_layout.top(row))));
        cx.notify();
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((at(r, "f55.ts"), at(r, "f20.test.ts")), (Some(100.), None)));
    review.update(cx, |r, cx| r.show_hidden(&[file_index(r, "src/part2/f20.test.ts")], cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(at(r, "f55.ts"), Some(100.));
        assert!(at(r, "f20.test.ts").is_some());
    });
}

/// A file clicked in the tree is seen there already: its row stays under the pointer.
#[gpui::test]
fn a_file_cut_off_in_the_tree_stays_there_when_clicked(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = many_files(cx);
    let review = active(&ws, cx);
    // At the bottom of the view, half of it cut off.
    let (row, name) = review.update(cx, |r, cx| {
        let view = f32::from(r.list_scroll().bounds().size.height);
        let row = (0..r.shown.tree_rows.len()).find(|&i| r.shown.tree_layout.top(i) > view && matches!(r.shown.tree_rows[i].kind, dv_core::tree::TreeRowKind::File { .. })).unwrap();
        r.list_scroll().set_offset(point(px(0.), px(view - r.shown.tree_layout.top(row) - r.shown.tree_layout.height(row) / 2.)));
        cx.notify();
        (row, format!("tree-row-{row}"))
    });
    cx.run_until_parked();
    let y = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.list_scroll().offset().y);
    let (before, at) = (y(cx), cx.debug_bounds(Box::leak(name.into_boxed_str())).unwrap());
    cx.simulate_click(at.origin + point(px(60.), px(4.)), Modifiers::default());
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(matches!(r.shown.tree_rows[row].kind, dv_core::tree::TreeRowKind::File { file } if r.current_file() == Some(file)), "gone to"));
    assert_eq!(y(cx), before);
}

/// What is read again leaves the tree where it is.
#[gpui::test]
fn the_tree_keeps_its_place_when_the_diff_is_read_again(cx: &mut TestAppContext) {
    let (repo, ws, cx) = many_files(cx);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.list_scroll().set_offset(gpui::point(px(0.), px(-300.)));
        cx.notify();
    });
    cx.run_until_parked();
    git(&repo.path, &["checkout", "-q", "feature"]);
    write(&repo, "src/part2/f20.ts", "other\n");
    git(&repo.path, &["commit", "-q", "-am", "other"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("other"), "read again");
        assert_eq!(f32::from(r.list_scroll().offset().y), -300.);
    });
    // Files that came, or went, over what is seen of it.
    let at = |r: &Review| r.shown.tree_rows.iter().position(|t| t.label == "f35.ts").map(|ix| r.shown.tree_layout.top(ix) + f32::from(r.list_scroll().offset().y));
    let was = review.read_with(cx, |r, _| at(r));
    for go in ["came", "went"] {
        match go {
            "came" => write(&repo, "src/part1/new.ts", "new\n"),
            _ => ["new", "f11", "f12"].iter().for_each(|f| std::fs::remove_file(repo.path.join(format!("src/part1/{f}.ts"))).unwrap()),
        }
        git(&repo.path, &["add", "-A"]);
        git(&repo.path, &["commit", "-q", "-m", go]);
        refresh(&review, cx);
        assert_eq!(review.read_with(cx, |r, _| at(r)), was, "{go}");
    }
}

/// What is drawn after a line's text wraps with it: what is pointed at there is what is seen.
#[gpui::test]
fn what_is_said_at_the_end_of_a_line_is_wrapped_with_it(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", "x\n".into(), "one two three four five six seven eight nine ten\r\nx\nlast".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    let mut widths = std::collections::BTreeSet::new();
    for w in (560..1100).step_by(4) {
        cx.simulate_resize(size(px(w as f32), px(700.)));
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            let Some(cols) = r.file_wrap_cols(0).filter(|&n| n >= 12) else { return };
            widths.insert(cols);
            let (doc, row) = (r.shown.doc.as_ref().unwrap(), row_of(r, "a.txt", 1));
            let line = crate::selection::side_line(doc, row, SelSide::Unified).unwrap() as usize;
            // As it is drawn: with the sign at its end.
            let drawn = crate::diff_pane::shown_text(doc, line).into_owned();
            assert!(drawn.ends_with('␍'));
            let start = drawn.find("ten").unwrap();
            let k = crate::wrap::breaks(&drawn, cols).iter().filter(|&&b| b <= start).count();
            let at = r.boxes(row, SelSide::Unified, &(start..start + 3))[0];
            assert_eq!(at.y, r.shown.layout.top(row) + k as f32 * metrics().line_h, "at {cols} columns");
            let p = r.diff_scroll.bounds().origin + point(px(at.x + 2.), px(at.y - r.nav_y() + 5.));
            assert_eq!(r.pos_at(p, SelSide::Unified, true).unwrap().offset as usize, start, "at {cols} columns");
            // What git says of the last line takes the one row it is drawn in.
            let note = row_of(r, "a.txt", 3) + 1;
            assert!(r.shown.layout.height(note) < 2. * metrics().line_h, "at {cols} columns");
        });
    }
    assert!(widths.first().unwrap() < &20 && widths.contains(&48), "{widths:?}");
}

/// A drag over the line numbers selects whole lines, from the one it starts on to the one it ends
/// on, either way.
#[gpui::test]
fn a_drag_over_line_numbers_takes_every_line_it_is_on(cx: &mut TestAppContext) {
    let long = |i: usize| if i == 24 { format!("line {i} {}end", "of many words ".repeat(20)) } else { format!("line {i}") };
    // One that is shown in two columns side by side, and one with nothing removed, in one.
    let changed = |i: usize| if i == 18 { "other".to_owned() } else { long(i) };
    let repo = Fixture::new(&[("a.txt", lines(20, |i| format!("line {i}")), lines(40, changed)), ("b.txt", lines(20, |i| format!("line {i}")), lines(40, long))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_resize(size(px(1400.), px(1100.)));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    for (split, path) in [(false, "a.txt"), (true, "a.txt"), (true, "b.txt")] {
        review.update(cx, |r, cx| {
            r.set_split(split, cx);
            r.go_to_file(file_index(r, path), cx);
        });
        cx.run_until_parked();
        let side = if split { SelSide::New } else { SelSide::Unified };
        // On the number of line `no`, `down` its row.
        let number = |cx: &mut VisualTestContext, no: u32, down: f32| {
            review.read_with(cx, |r, _| {
                let row = row_of(r, path, no);
                let (x, y) = (r.code_left(file_index(r, path), side) - metrics().sign_w - 12., r.shown.layout.top(row) - r.scroll_y() + r.shown.layout.height(row) * down);
                r.diff_scroll.bounds().origin + point(px(x), px(y))
            })
        };
        let drag = |cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>| {
            cx.simulate_mouse_move(from, None, Modifiers::default());
            cx.simulate_event(MouseDownEvent { position: from, click_count: 1, button: MouseButton::Left, ..Default::default() });
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
            cx.simulate_event(MouseUpEvent { position: to, button: MouseButton::Left, modifiers: Modifiers::default(), click_count: 1 });
            cx.run_until_parked();
        };
        let lines_of = |cx: &mut VisualTestContext| {
            review.read_with(cx, |r, _| {
                let copied = r.selection_text().unwrap_or_default();
                let on = r.plus_lines(row_of(r, path, 24), side).map(|(_, _, a, b)| (a, b));
                (copied.lines().count(), copied.ends_with("end") || copied.ends_with(|c: char| c.is_ascii_digit()), on)
            })
        };
        // To the last row of a line that is wrapped, and from it.
        for down in [0.1, 0.9] {
            let (from, to) = (number(cx, 22, 0.5), number(cx, 24, down));
            drag(cx, from, to);
            assert_eq!(lines_of(cx), (3, true, Some((22, 24))), "{path}, split: {split}, down to {down}");
            let (from, to) = (number(cx, 24, down), number(cx, 22, 0.5));
            drag(cx, from, to);
            assert_eq!(lines_of(cx), (3, true, Some((22, 24))), "{path}, split: {split}, up from {down}");
        }
        // On to a file's header, or up to its own, that isn't one of them.
        let header = |cx: &mut VisualTestContext, path: &str| {
            review.read_with(cx, |r, _| {
                let y = r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file_index(r, path)] as usize) - r.scroll_y() + 12.;
                r.diff_scroll.bounds().origin + point(px(r.code_left(file_index(r, path), side) - metrics().sign_w - 12.), px(y))
            })
        };
        if path == "a.txt" {
            scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "a.txt", 36)));
            let (from, to) = (number(cx, 38, 0.5), header(cx, "b.txt"));
            drag(cx, from, to);
            review.read_with(cx, |r, _| assert_eq!(r.selection_text().unwrap_or_default().trim_end(), "line 38\nline 39\nline 40", "split: {split}"));
            review.update(cx, |r, cx| r.go_to_file(file_index(r, path), cx));
            cx.run_until_parked();
        }
        // A click alone selects nothing.
        let at = number(cx, 24, 0.5);
        drag(cx, at, at);
        review.read_with(cx, |r, _| assert!(r.shown.text_sel.is_none()));
        // One that starts in the code takes what it is over, as before.
        let (from, to) = (number(cx, 22, 0.5) + point(px(metrics().sign_w + 12. + 5. * metrics().char_w), px(0.)), number(cx, 24, 0.1));
        drag(cx, from, to);
        review.read_with(cx, |r, _| assert_eq!(r.selection_text().as_deref(), Some("22\nline 23\n")));
    }
}

/// A folder pinned over the tree has a menu of its own, whatever had one before.
#[gpui::test]
fn a_pinned_folder_has_its_own_menu(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = many_files(cx);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.list_scroll().set_offset(gpui::point(px(0.), px(-150.)));
        cx.notify();
    });
    cx.run_until_parked();
    let list = review.read_with(cx, |r, _| r.list_scroll().bounds());
    let mut copied = |row: f32| {
        let at = list.origin + gpui::point(px(60.), px((row + 0.5) * crate::theme::ux(24.)));
        cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
        cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
        // Mark Viewed, then the paths.
        cx.press("down down down enter");
        cx.run_until_parked();
        cx.read_from_clipboard().and_then(|c| c.text())
    };
    assert_eq!([copied(0.), copied(1.), copied(0.)].map(Option::unwrap), ["src", "src/part1", "src"]);
}

/// The lowest of the rows `name` gives the names of that is drawn, against the end of `panel`.
fn short_by(cx: &mut VisualTestContext, panel: &'static str, name: impl Fn(usize) -> String) -> f32 {
    let mut end = 0f32;
    for i in 0.. {
        let Some(row) = cx.debug_bounds(Box::leak(name(i).into_boxed_str())) else { break };
        end = end.max(f32::from(row.bottom()));
    }
    f32::from(cx.debug_bounds(panel).unwrap().bottom()) - end
}

/// A list isn't laid out yet in its first frame, and is as high as before in the first one of a
/// higher window: nothing draws it again until it changes.
#[gpui::test]
fn a_list_is_drawn_to_its_end_from_its_first_frame(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..120).map(|i| format!("file_{i:03}.txt")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), "a\n".into(), "b\n".into())).collect();
    let repo = Fixture::new(&files);
    for i in 0..120 {
        git(&repo.path, &["branch", &format!("topic-{i:03}"), "main"]);
    }
    let (ws, cx) = open(cx, &repo.path);
    let show = |cx: &mut VisualTestContext, on: bool| {
        ws.update(cx, |_, cx| {
            crate::ui::set_panels(cx, |p| (p.sidebar_open, p.side_open) = (on, on));
            cx.notify();
        });
        cx.run_until_parked();
    };
    show(cx, false);
    let ended = |cx: &mut VisualTestContext, when: &str| {
        for (panel, short) in [("workspace-panel", short_by(cx, "workspace-panel", |i| format!("feature-0-{i}"))), ("side-panel", short_by(cx, "side-panel", |i| format!("tree-row-{i}")))] {
            assert!(short <= 0., "{panel} {when}: {short} px are empty");
        }
    };
    cx.simulate_resize(size(px(1440.), px(1200.)));
    cx.run_until_parked();
    show(cx, true);
    ended(cx, "opened");
    cx.simulate_resize(size(px(1440.), px(1900.)));
    cx.run_until_parked();
    ended(cx, "in a higher window");
}

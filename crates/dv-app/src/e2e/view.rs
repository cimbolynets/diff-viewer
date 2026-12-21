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
    let (x, y) = (r.code_x0(SelSide::Unified) + col * metrics().char_w, r.layout.top(row_of(r, path, no)) - r.scroll_y() + 5.);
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
        assert_eq!(review.read_with(cx, |r, _| r.shown), crate::commits_view::Selection::Wip);
        let row = review.read_with(cx, |r, _| {
            let files = &r.doc.as_ref().unwrap().diff.files;
            r.tree_rows.iter().position(|row| matches!(row.kind, TreeRowKind::File { file } if files[file].old_path.is_none() == added)).unwrap()
        });
        let at = super::explorer::bounds(cx, &format!("tree-row-{row}")).unwrap().center();
        press(cx, at, MouseButton::Right, 1);
        if again {
            write(&repo, "b.ts", "other\n");
            refresh(&review, cx);
        }
        cx.simulate_keystrokes("down enter");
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
        let files = &r.doc.as_ref().unwrap().diff.files;
        r.tree_rows.iter().position(|row| matches!(row.kind, TreeRowKind::File { file } if files[file].old_path.is_none())).unwrap()
    });
    let at = super::explorer::bounds(cx, &format!("tree-row-{row}")).unwrap().center();
    press(cx, at, MouseButton::Right, 1);
    std::fs::remove_file(repo.path.join("a.ts")).unwrap();
    refresh(&review, cx);
    cx.simulate_keystrokes("down enter");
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
        crate::comments::DraftOn::New { at, .. } => assert_eq!(at.path, "b.txt"),
        other => panic!("{other:?}"),
    });
}

#[gpui::test]
fn a_scrollbar_dragged_while_its_file_goes_away(cx: &mut TestAppContext) {
    let repo = three();
    write(&repo, "b.txt", &format!("{}\n", "b".repeat(900)));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let at = review.read_with(cx, |r, _| {
        let (x, y) = (r.code_x0(SelSide::Unified) + 10., r.layout.total() - r.scroll_y() - 5.);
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
    scroll_to(&review, cx, |r| r.layout.top(row_of(r, "src/a.ts", 60)));
    let at = review.read_with(cx, |r, _| r.diff_scroll.bounds().origin + point(px(400.), px(r.head_h() / 2.)));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    focus_diff(&review, cx);
    cx.simulate_keystrokes("c");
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
    cx.simulate_keystrokes("shift-j cmd-f");
    cx.simulate_input("word");
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert_eq!(current_text(r).as_deref(), Some("b only word")));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("shift-k cmd-g");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((current_text(r).as_deref(), r.current_file()), (Some("a only word"), Some(0))));
    // Nothing is found in what is filtered out, and it is once that is back.
    set_filter(&review, cx, "nothing-like-this");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-g");
    review.read_with(cx, |r, _| assert_eq!(current_text(r), None));
    set_filter(&review, cx, "");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-g");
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
    first.update(cx, |r, _| r.set_scroll_y(r.layout.top(row_of(r, "a.txt", 121))));
    let top = |r: &Entity<Review>, cx: &mut VisualTestContext| r.read_with(cx, |r, _| r.doc.as_ref().unwrap().rows[r.top_row()].line());
    let at = top(&first, cx);
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(TabSpec::from_state(&first.read(cx).tab_state()), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    let looks = |r: &Entity<Review>, cx: &mut VisualTestContext| r.read_with(cx, |r, _| (r.doc.as_ref().unwrap().layout(), r.layout.total()));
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
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("NEEDLE");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let m = r.highlights().1.unwrap();
        let doc = r.doc.as_ref().unwrap();
        let cuts = crate::wrap::breaks(doc.display_text(m.line as usize), r.file_wrap_cols(0).unwrap());
        let k = cuts.iter().filter(|&&b| b <= m.start as usize).count();
        assert!(k > 3, "far down");
        let y = r.layout.top(doc.line_row(m.line).unwrap() as usize) + k as f32 * metrics().line_h - r.nav_y();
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
    scroll_to(&review, cx, |r| r.layout.top(200) - r.head_h());
    let reading = |r: &Review| {
        let doc = r.doc.as_ref().unwrap();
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
        let doc = r.doc.as_ref().unwrap();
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
        let doc = r.doc.as_ref().unwrap();
        let shown = |path: &str| doc.diff.files[file_index(r, path)].line_range().map(|l| crate::diff_pane::shown_text(doc, l as usize).into_owned()).collect::<Vec<_>>();
        assert_eq!(shown("a.txt"), ["foo", "foo␍", "same"]);
        assert_eq!(shown("dos.txt"), ["foo", "bar", "same"], "nothing to tell apart");
    });
    // Undone, the same text is another diff.
    write(&repo, "a.txt", "foo\nsame\n");
    git(&repo.path, &["commit", "-q", "-am", "undone"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.doc.as_ref().unwrap().diff.files.iter().all(|f| f.path() != "a.txt")));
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
    let doc = r.doc.as_ref().unwrap();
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
    let pending = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.doc.as_ref().unwrap().highlight_pending());
    // The first screen, as the diff was read; the rest in the background (after the first frame).
    check(cx, "the first screen", &["src/a.ts"]);
    assert!(pending(cx));
    review.update(cx, |r, cx| r.highlight(cx));
    cx.run_until_parked();
    assert!(!pending(cx));
    check(cx, "later", &["src/a.ts", "src/z.ts"]);
    // A commit's first screen.
    cx.simulate_keystrokes("ctrl-2");
    click(cx, "commit-row-1");
    assert_eq!(review.read_with(cx, |r, _| r.shown), crate::commits_view::Selection::Commit(0));
    check(cx, "the commit", &["src/a.ts"]);
}

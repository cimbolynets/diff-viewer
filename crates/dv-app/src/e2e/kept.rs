//! The diff is read again while it is read: only what changed changes.

use super::comments::comment_on;
use super::*;
use crate::selection::{SelSide, TextPos, TextSelection};
use dv_core::comments::Side;
use dv_core::marks::View;

/// `main` with uncommitted changes in three files, at two places of the second.
fn at_work() -> Fixture {
    let base = |p: &str| lines(90, |i| format!("let {p}{i} = {i}; // {p}"));
    let repo = Fixture::new(&["a.ts", "b.ts", "c.ts", "feature.ts"].map(|p| (p, base(&p[..1]), base(&p[..1]) + if p == "feature.ts" { "more\n" } else { "" })));
    git(&repo.path, &["checkout", "-q", "main"]);
    edit(&repo, "a.ts", |i, l| if i == 5 { "let changed = 5;\n".into() } else { l });
    edit(&repo, "b.ts", |i, l| if i == 20 || i == 60 { format!("let changed = {i};\n") } else { l });
    edit(&repo, "c.ts", |i, l| if i == 5 { "let changed = 6;\n".into() } else { l });
    repo
}

/// Writes `path` with each line as `to` makes it.
fn edit(repo: &Fixture, path: &str, to: impl Fn(usize, String) -> String) {
    let file = repo.path.join(path);
    let now: String = std::fs::read_to_string(&file).unwrap().split_inclusive('\n').enumerate().map(|(i, l)| to(i + 1, l.to_owned())).collect();
    std::fs::write(file, now).unwrap();
}

/// The row of line `no` of `path`, also one shown around the hunks.
fn row_at(r: &Review, path: &str, no: u32) -> usize {
    let doc = r.shown.doc.as_ref().unwrap();
    doc.line_numbered(file_index(r, path), false, no).and_then(|l| doc.line_row(l)).unwrap() as usize
}

fn text_of(r: &Review, m: dv_core::Match) -> String {
    let d = &r.shown.doc.as_ref().unwrap().diff;
    let l = &d.lines[m.line as usize];
    format!("{}:{}", l.new_no, d.line_text(l))
}

#[gpui::test]
fn what_is_held_on_to_stays_as_other_lines_change(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    // Lines shown around the second hunk of b.ts, one of them selected, and another found.
    review.update(cx, |r, cx| {
        let b = file_index(r, "b.ts");
        r.expand(b, 1, false, cx);
    });
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| r.set_query_text("// b", window, cx));
    cx.run_until_parked();
    // And in the find bar, which looks through the lines shown around too.
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "b.ts"), cx));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("50; //");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let at = review.update(cx, |r, cx| {
        let ix = r.search.matches.iter().position(|&m| text_of(r, m).starts_with("58:")).unwrap();
        r.select_match(ix, cx);
        let (row, end) = (row_at(r, "b.ts", 48), row_at(r, "b.ts", 58));
        let pos = |row: usize, offset| TextPos { row: row as u32, offset };
        r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), pos(row, 4), pos(end, 7), SelSide::Unified));
        r.current()
    });
    cx.run_until_parked();
    let held = |r: &Review| {
        let find = r.find.as_ref().and_then(crate::find::Find::current_match).map(|m| text_of(r, m).split_once(':').unwrap().1.to_owned());
        (r.selection_text().unwrap(), find, r.current().map(|m| text_of(r, m).split_once(':').unwrap().1.to_owned()))
    };
    let was = review.read_with(cx, |r, _| held(r));
    assert!(at.is_some() && was.0.lines().count() == 11 && was.1.as_deref() == Some("let b50 = 50; // b"), "{was:?}");
    // More in the file before it, and two lines more over the first hunk of its own.
    edit(&repo, "a.ts", |i, l| if i == 70 { format!("{l}let more = 1;\n") } else { l });
    edit(&repo, "b.ts", |i, l| if i == 19 { format!("{l}let two = 1;\nlet three = 2;\n") } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("let three = 2;"));
        assert_eq!(held(r), was);
        assert!(r.results_summary().contains(" / "), "{}", r.results_summary());
        let lit = |no: u32| {
            let d = r.shown.doc.as_ref().unwrap();
            !d.highlights.line(d.line_numbered(file_index(r, "b.ts"), false, no).unwrap() as usize).is_empty()
        };
        assert!(lit(52) && lit(62));
    });
    // The line that is selected to, and found, is changed itself: both are let go.
    edit(&repo, "b.ts", |i, l| if i == 60 { "other\n".into() } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.shown.text_sel.is_none() && r.current().is_none()));
}

/// What is written in stays where it is, whatever is added over it in view.
#[gpui::test]
fn a_text_being_written_stays_in_place(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "b.ts", Side::New, (60, 60));
    cx.simulate_input("half a sen");
    cx.run_until_parked();
    let composer = |cx: &mut VisualTestContext| cx.debug_bounds("composer").expect("the composer is drawn");
    let was = composer(cx);
    let first = review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().rows[r.top_row()].file);
    assert_eq!(first, 0, "a.ts is at the top of the view");
    edit(&repo, "b.ts", |i, l| if i == 59 || i == 21 { format!("{l}let more{i} = 1;\nlet still{i} = 1;\n") } else { l });
    let held = hold("read-comments");
    refresh(&review, cx);
    assert_eq!(composer(cx), was, "before the comments are looked for");
    release(held, cx);
    assert_eq!(composer(cx), was);
    cx.simulate_input("tence");
    review.read_with(cx, |r, cx| assert_eq!(r.comments.drafts[0].input.read(cx).value().to_string(), "half a sentence"));
}

/// The file gone to is still the current one, whichever is in the middle of the view.
#[gpui::test]
fn the_current_file_stays(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    for file in 0..3 {
        review.update(cx, |r, cx| r.go_to_file(file, cx));
        cx.run_until_parked();
        edit(&repo, "c.ts", |i, l| if i == 5 { format!("{l}let more{file} = 1;\n") } else { l });
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file)));
        cx.simulate_keystrokes("v");
        review.read_with(cx, |r, _| assert_eq!(r.view(file), View::Yes));
        review.update(cx, |r, cx| r.toggle_viewed(file, cx));
        cx.run_until_parked();
    }
}

fn on_disk(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, Entity<Review>, &mut VisualTestContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    (repo, ws, review, cx)
}

/// How far down the view line `no` of `path` is.
fn height_of(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str, no: u32) -> f32 {
    review.read_with(cx, |r, _| r.shown.layout.top(row_at(r, path, no)) - r.scroll_y())
}

fn shows_line(r: &Review, path: &str, no: u32) -> bool {
    r.shown.doc.as_ref().unwrap().line_numbered(file_index(r, path), false, no).is_some()
}

/// Once it was gone to, a place left is forgotten: a later read stays where the reader is by then.
#[gpui::test]
fn a_place_left_is_gone_back_to_once(cx: &mut TestAppContext) {
    let repo = at_work();
    git(&repo.path, &["checkout", "-q", "-b", "work"]);
    git(&repo.path, &["commit", "-q", "-am", "first"]);
    edit(&repo, "c.ts", |i, l| if i == 60 { "let changed = 60;\n".into() } else { l });
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(crate::commits_view::Selection::Wip, cx));
    cx.run_until_parked();
    // The whole comparison is the same after it.
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, crate::commits_view::Selection::All));
    super::scroll_to(&review, cx, |r| r.shown.layout.top(row_at(r, "a.ts", 4)));
    let was = height_of(&review, cx, "a.ts", 4);
    edit(&repo, "b.ts", |i, l| if i == 60 { "let other = 1;\n".into() } else { l });
    refresh(&review, cx);
    assert_eq!(height_of(&review, cx, "a.ts", 4), was);
}

/// The file at the top of the view, or the only one shown, is committed: what is under it stays.
#[gpui::test]
fn a_file_that_leaves_the_diff_takes_nothing_with_it(cx: &mut TestAppContext) {
    let (repo, _ws, review, cx) = on_disk(cx);
    for path in ["d.ts", "e.ts"] {
        std::fs::write(repo.path.join(path), lines(40, |i| format!("let {path}{i} = {i};"))).unwrap();
    }
    cx.simulate_resize(size(px(1440.), px(400.)));
    refresh(&review, cx);
    // Its last line and a half.
    super::scroll_to(&review, cx, |r| r.shown.layout.top(row_at(r, "b.ts", 63)) - r.head_h() + 10.);
    let was = height_of(&review, cx, "c.ts", 4);
    git(&repo.path, &["commit", "-q", "-m", "b", "b.ts"]);
    refresh(&review, cx);
    assert_eq!(height_of(&review, cx, "c.ts", 4), was);
    // All in view leaves: the next is shown from its header on.
    super::scroll_to(&review, cx, |r| r.shown.layout.top(row_at(r, "d.ts", 10)));
    git(&repo.path, &["add", "d.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "d"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.scroll_y(), r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file_index(r, "e.ts")] as usize)));
    // So it is where one file is shown at a time.
    review.update(cx, |r, cx| {
        r.set_one_file(true, cx);
        r.go_to_file(file_index(r, "c.ts"), cx);
    });
    cx.run_until_parked();
    git(&repo.path, &["commit", "-q", "-m", "c", "c.ts"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.shown.doc.as_ref().unwrap().diff.files[r.shown.view_file].path(), "e.ts"));
}

/// Lines shown around the hunks stay shown, whichever hunks there are by then.
#[gpui::test]
fn lines_shown_around_stay_as_hunks_come(cx: &mut TestAppContext) {
    let (repo, _ws, review, cx) = on_disk(cx);
    // Under the only hunk of a.ts, and all between the two of b.ts.
    review.update(cx, |r, cx| {
        r.expand(file_index(r, "a.ts"), 1, false, cx);
        r.expand(file_index(r, "b.ts"), 1, true, cx);
    });
    cx.run_until_parked();
    let shown = |r: &Review, path: &str| (1..=90).filter(|&no| shows_line(r, path, no)).collect::<Vec<u32>>();
    review.read_with(cx, |r, _| assert_eq!((shown(r, "a.ts"), shown(r, "b.ts")), ((2..=28).collect(), (17..=63).collect())));
    super::scroll_to(&review, cx, |r| r.shown.layout.top(row_at(r, "a.ts", 20)));
    let was = height_of(&review, cx, "a.ts", 25);
    edit(&repo, "a.ts", |i, l| if i == 80 { "let more = 80;\n".into() } else { l });
    edit(&repo, "b.ts", |i, l| if i == 40 { "let more = 40;\n".into() } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((shown(r, "a.ts"), shown(r, "b.ts")), ((2..=28).chain(77..=83).collect(), (17..=63).collect())));
    assert_eq!(height_of(&review, cx, "a.ts", 25), was);
    // What is between is still there to be shown, and once it is, all is.
    review.update(cx, |r, cx| r.expand(file_index(r, "a.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown(r, "a.ts"), (2..=83).collect::<Vec<_>>()));
    // Hunks that grow into the lines shown take only those.
    edit(&repo, "b.ts", |i, l| if i == 18 { l + &lines(20, |k| format!("let grown{k} = 1;")) } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(shown(r, "b.ts"), (16..=83).collect::<Vec<_>>()));
    // And as a hunk goes, those around it stay.
    git(&repo.path, &["commit", "-q", "-m", "b", "b.ts"]);
    refresh(&review, cx);
    edit(&repo, "b.ts", |i, l| if i == 30 || i == 60 { "let last = 1;\n".into() } else { l });
    refresh(&review, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    git(&repo.path, &["checkout", "-q", "b.ts"]);
    edit(&repo, "b.ts", |i, l| if i == 60 { "let last = 2;\n".into() } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(shown(r, "b.ts"), (27..=63).collect::<Vec<_>>()));
}

/// Lines asked for while the diff is read again are shown in what was read.
#[gpui::test]
fn lines_asked_for_during_a_read_are_shown(cx: &mut TestAppContext) {
    let (repo, _ws, review, cx) = on_disk(cx);
    edit(&repo, "c.ts", |i, l| if i == 70 { "let more = 70;\n".into() } else { l });
    let held = hold("refresh");
    refresh(&review, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "a.ts"), 1, false, cx));
    cx.run_until_parked();
    release(held, cx);
    review.read_with(cx, |r, _| assert!(shows_line(r, "a.ts", 28) && shows_line(r, "c.ts", 70)));
    // Not read yet when the diff is.
    edit(&repo, "c.ts", |i, l| if i == 70 { "let more = 71;\n".into() } else { l });
    let held = hold("refresh");
    refresh(&review, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 2, false, cx));
    held.send(()).unwrap();
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(shows_line(r, "b.ts", 83) && contents(r).contains("let more = 71;")));
}

/// In split view what is selected is one side's: when that line changes it is let go.
#[gpui::test]
fn a_selection_is_of_its_own_side(cx: &mut TestAppContext) {
    let (repo, _ws, review, cx) = on_disk(cx);
    review.update(cx, |r, cx| r.set_split(true, cx));
    cx.run_until_parked();
    let select = |r: &mut Review, side| {
        let row = row_at(r, "a.ts", 5) as u32;
        r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), TextPos { row, offset: 4 }, TextPos { row, offset: 6 }, side));
    };
    review.update(cx, |r, _| select(r, SelSide::New));
    edit(&repo, "a.ts", |i, l| if i == 5 { "let \u{17e}\u{17e}\u{17e}anged = 6;\n".into() } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.selection_text(), None));
    // The other side's stays.
    review.update(cx, |r, _| select(r, SelSide::Old));
    edit(&repo, "a.ts", |i, l| if i == 5 { "let changed = 7;\n".into() } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.selection_text().as_deref(), Some("a5")));
}

/// One file at a time, the file read in what was uncommitted is the one shown once it is committed.
#[gpui::test]
fn a_commit_leaves_the_only_file_shown(cx: &mut TestAppContext) {
    let repo = at_work();
    git(&repo.path, &["checkout", "-q", "-b", "work"]);
    git(&repo.path, &["commit", "-q", "-am", "first"]);
    edit(&repo, "c.ts", |i, l| if i == 60 { "let changed = 60;\n".into() } else { l });
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.set_one_file(true, cx);
        r.select(crate::commits_view::Selection::Wip, cx);
    });
    cx.run_until_parked();
    let shown = |r: &Review| r.shown.doc.as_ref().unwrap().diff.files[r.shown.view_file].path().to_owned();
    review.read_with(cx, |r, _| assert_eq!(shown(r), "c.ts"));
    cx.simulate_resize(size(px(1440.), px(300.)));
    cx.run_until_parked();
    let was = height_of(&review, cx, "c.ts", 60);
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), shown(r)), (crate::commits_view::Selection::All, "c.ts".to_owned())));
    assert_eq!(height_of(&review, cx, "c.ts", 60), was);
}

/// The card of a file that isn't shown as lines, at the top of the view, doesn't move what is under it.
#[gpui::test]
fn a_card_at_the_top_stays(cx: &mut TestAppContext) {
    let repo = at_work();
    std::fs::write(repo.path.join("a.lock"), lines(2_000, |i| format!("package {i}"))).unwrap();
    std::fs::write(repo.path.join("a.png"), b"\x89PNG\0\0").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    super::scroll_to(&review, cx, |r| {
        let d = r.shown.doc.as_ref().unwrap();
        r.shown.layout.top(d.file_rows[file_index(r, "a.png")] as usize + 1) - 10.
    });
    review.read_with(cx, |r, _| assert!(r.scroll_y() > 0. && r.shown.doc.as_ref().unwrap().rows[r.top_row()].line().is_none()));
    let was = height_of(&review, cx, "b.ts", 20);
    edit(&repo, "c.ts", |i, l| if i == 70 { "let more = 70;\n".into() } else { l });
    refresh(&review, cx);
    assert_eq!(height_of(&review, cx, "b.ts", 20), was);
}

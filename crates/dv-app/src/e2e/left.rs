//! What is begun in one diff isn't gone on with in the next, whose files have the same numbers; and
//! what goes on in the same diff goes on as it is read again.

use super::comments::{on_line, start_again, store, write};
use super::reader::change;
use super::state::{ask, check, listed, reading};
use super::*;
use crate::commits_view::{Panel, Selection};
use crate::entrance::Arrival;
use dv_core::comments::{NewThread, Side};
use dv_core::marks::View;
use gpui::{Modifiers, MouseButton, point};

const FILES: [&str; 3] = ["a.ts", "b.ts", "c.ts"];

/// Three files of `n` lines, those of `first` changed in the first commit and those of `second` in
/// the second.
fn twice(n: usize, first: &[usize], second: &[usize]) -> Fixture {
    let text = |p: &str| lines(n, |i| format!("const {}{i} = {i};", &p[..1]));
    let repo = Fixture::new(&FILES.map(|p| (p, text(p), text(p).replace(" = 1;", " = one;"))));
    for (at, subject) in [(first, "first"), (second, "second")] {
        FILES.iter().for_each(|p| at.iter().for_each(|&no| change(&repo, p, no, &format!("const {subject}{no} = 0;"))));
        git(&repo.path, &["commit", "-q", "-am", subject]);
    }
    repo
}

fn show(review: &Entity<Review>, cx: &mut VisualTestContext, subject: &str) {
    review.update(cx, |r, cx| r.select(listed(r, subject), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| check(r, false));
}

/// The one last gone to is the current one while it can't be at the top.
#[gpui::test]
fn the_file_gone_to_is_the_current_one_only_there(cx: &mut TestAppContext) {
    let repo = twice(4, &[2], &[3]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show(&review, cx, "first");
    review.update(cx, |r, cx| r.go_to_file(2, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.current_file() == Some(2) && r.shown.flash.is_some()));
    show(&review, cx, "second");
    review.read_with(cx, |r, _| assert!(r.current_file() == Some(0) && r.shown.flash.is_none()));
}

#[gpui::test]
fn a_view_that_moves_stands_still_in_the_next(cx: &mut TestAppContext) {
    let repo = twice(400, &[2, 200, 390], &[3, 210, 380]);
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.smooth_scroll = true));
    let review = active(&ws, cx);
    show(&review, cx, "first");
    let held = hold("select");
    review.update(cx, |r, cx| r.select(listed(r, "second"), cx));
    // Before its first frame.
    review.update(cx, |r, _| r.glide_to(900.));
    assert!(review.read_with(cx, |r, _| r.shown.glide.is_some()));
    release(held, cx);
    std::thread::sleep(crate::smooth::GLIDE);
    review.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((commit_list(r).list.len(), r.scroll_y()), (3, 0.)));
}

/// A line gone to is hidden around the hunks, and its file is still being read; the next diff's file
/// with that number is read too, for the lines under it.
#[gpui::test]
fn a_line_gone_to_isnt_gone_to_in_the_next(cx: &mut TestAppContext) {
    let repo = twice(300, &[2, 290], &[3, 280]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show(&review, cx, "second");
    let was = review.read_with(cx, |r, _| (r.scroll_y(), r.shown.layout.len(), r.current_file()));
    show(&review, cx, "first");
    let held = hold("text");
    review.update(cx, |r, cx| r.go_to_line(1, 150, cx));
    cx.run_until_parked();
    show(&review, cx, "second");
    held.send(()).ok();
    cx.run_until_parked();
    review.update(cx, |r, cx| r.look_below(1, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        check(r, true);
        assert_eq!((r.scroll_y(), r.shown.layout.len(), r.current_file()), was);
    });
}

#[gpui::test]
fn a_drag_ends_with_its_diff(cx: &mut TestAppContext) {
    let repo = twice(300, &[2, 290], &[3, 280]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show(&review, cx, "first");
    let from = on_line(&review, cx, "a.ts", 3);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(from + point(px(60.), px(20.)), MouseButton::Left, Modifiers::default());
    assert!(review.read_with(cx, |r, _| r.selection_text().is_some() && r.in_hand()));
    show(&review, cx, "second");
    // Far under the view: it would scroll towards it.
    cx.simulate_mouse_move(point(from.x, px(2000.)), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.in_hand(), r.selection_text(), r.scroll_y()), (false, None, 0.)));
}

/// The pointer goes on over the lines, wherever they are by then.
#[gpui::test]
fn a_drag_goes_on_as_the_diff_is_read_again(cx: &mut TestAppContext) {
    let repo = twice(300, &[20, 290], &[30, 280]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let from = on_line(&review, cx, "a.ts", 28);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(from + point(px(0.), px(20.)), MouseButton::Left, Modifiers::default());
    write(&repo, "a.ts", &("added\n".to_owned() + &std::fs::read_to_string(repo.path.join("a.ts")).unwrap()));
    refresh(&review, cx);
    let to = on_line(&review, cx, "a.ts", 32);
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let text = review.read_with(cx, |r, _| r.selection_text()).unwrap();
    // From what was line 28 to what is 32 now, one of them in place of another.
    assert!(text.starts_with("a28 = 28;\n") && text.contains("const second30 = 0;\nconst"), "{text}");
    assert_eq!(text.lines().count(), 5, "{text}");
}

/// Files with the same numbers, both viewed: each is folded as its own marks say.
#[gpui::test]
fn viewed_files_are_folded_from_one_commit_to_the_next(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for commit in ["first", "second"] {
        show(&review, cx, commit);
        review.update(cx, |r, cx| r.toggle_viewed(0, cx));
        cx.run_until_parked();
    }
    for commit in ["first", "second", "first"] {
        show(&review, cx, commit);
        review.read_with(cx, |r, _| assert_eq!((r.view(0), reading(r).folded), (View::Yes, vec!["a.ts".to_owned()]), "{commit}"));
    }
}

/// The strip under a file that has no lines more is empty until it is out of view; in the next diff the
/// same file has some.
#[gpui::test]
fn lines_under_a_file_can_be_shown_in_the_next(cx: &mut TestAppContext) {
    let repo = twice(24, &[21], &[5]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show(&review, cx, "first");
    assert!(review.read_with(cx, |r, _| r.shown.trailing_idle.contains(&0)), "its last line is under the change");
    show(&review, cx, "second");
    review.read_with(cx, |r, _| {
        assert!(r.shown.trailing_idle.is_empty() && r.shown.trailing_done.is_empty() && r.shown.trailing.len() == 3);
    });
}

/// It is there already: it doesn't fade in again.
#[gpui::test]
fn a_diff_read_again_doesnt_come_in_anew(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    let spec = DiffSpec::working_tree("main", false);
    let (ws, cx) = open_spec(cx, &repo.path, spec.clone());
    change(&repo, "a.ts", 20, "const other = 1;");
    active(&ws, cx).update(cx, |r, cx| {
        r.doc_came = Arrival::default();
        let then = r.shown.doc.as_ref().unwrap().diff.clone();
        let mut read = crate::review::read_diff(&r.repo, &spec, crate::review::Reading { then: Some(&then), ..Default::default() }).unwrap();
        let carried = read.carried.take().unwrap();
        r.replace_doc(read.doc, HashMap::new(), &HashMap::new(), &carried, cx);
        assert!(contents(r).contains("const other = 1;") && !r.doc_came.fading());
    });
}

#[gpui::test]
fn the_list_of_commits_stays_where_it_is_as_the_diff_is_read_again(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    for i in 0..40 {
        git(&repo.path, &["commit", "-q", "--allow-empty", "-m", &format!("empty {i}")]);
    }
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_panel(Panel::Commits, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        r.side_scroll.set_offset(point(px(0.), px(-700.)));
        cx.notify();
    });
    cx.run_until_parked();
    change(&repo, "a.ts", 20, "const other = 1;");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(contents(r).contains("const other = 1;") && r.side_scroll.offset().y == px(-700.), "{:?}", r.side_scroll.offset()));
}

/// A comment left on another branch is one of this one's by its commit, once that is one of those
/// compared.
#[gpui::test]
fn comments_that_go_with_a_commit_come_with_it(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    let (base, commit) = (ask(&repo, &["rev-parse", "main"]), ask(&repo, &["rev-parse", "feature~1"]));
    git(&repo.path, &["branch", "-q", "-f", "main", "feature~1"]);
    let content = std::fs::read(repo.path.join("a.ts")).unwrap();
    store(&repo).add(&NewThread { branch: "before", commit: &commit, uncommitted: false, path: "a.ts", side: Side::New, start: 10, end: 10, text: "left there", content: &content }).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.comments.placed, r.comments.shown.len()));
    assert_eq!(shown(cx), (true, 0));
    git(&repo.path, &["branch", "-q", "-f", "main", &base]);
    let held = hold("commits");
    refresh(&review, cx);
    assert_eq!(shown(cx), (true, 0), "the commits aren't listed yet");
    release(held, cx);
    assert_eq!(shown(cx), (true, 1));
}

/// What was found, asked for and shown in a comparison goes with it, and it isn't read once more for it.
#[gpui::test]
fn another_comparison_begins_anew(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "const second");
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.all_hits.as_ref().is_some_and(|a| a.total == 3) && r.patches.is_some()));
    // To be read again once all of the changes are shown.
    show(&review, cx, "first");
    refresh(&review, cx);
    let reads = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.refresh_all, r.diff_reads));
    let before = reads(cx);
    assert!(before.0);
    let (diff, commits) = (hold("diff"), hold("commits"));
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature~1"), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.all_hits.is_none() && r.patches.is_none(), "while it is on its way"));
    release(commits, cx);
    release(diff, cx);
    // Loading it counts as one.
    assert_eq!(reads(cx), (false, before.1 + 1));
    show(&review, cx, "first");
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    assert_eq!(reads(cx), (false, before.1 + 1));
    // Asked to be read again while one is on its way that another takes the place of.
    let held = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("feature~1", "feature"), cx));
    cx.run_until_parked();
    held.send(()).ok();
    cx.run_until_parked();
    review.read_with(cx, |r, _| check(r, true));
    assert_eq!(reads(cx), (false, before.1 + 3));
}

/// A file picked in the palette is the one it listed, in the comparison that took the place of its.
#[gpui::test]
fn a_file_picked_once_another_comparison_is_shown_is_the_one_listed(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    write(&repo, "0.ts", "first of all\n");
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "third"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "feature~1"));
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("c.ts");
    cx.run_until_parked();
    review.update(cx, |r, cx| r.load_doc(DiffSpec::direct("main", "feature"), cx));
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.palette.is_some()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        assert_eq!((doc.diff.files.len(), r.current_file().map(|f| doc.diff.files[f].path())), (4, Some("c.ts")));
    });
}

/// The app started again shows the tab as it was, with nothing done in it.
#[gpui::test]
fn a_tab_opened_again_has_what_one_opened_has(cx: &mut TestAppContext) {
    let repo = twice(60, &[10], &[40]);
    let (ws, cx) = open(cx, &repo.path);
    let was = active(&ws, cx).read_with(cx, |r, _| reading(r));
    let spec = active(&ws, cx).read_with(cx, |r, cx| r.tab_spec(cx));
    cx.update(|window, _| window.remove_window());
    let (ws, cx) = start_again(State { tabs: vec![spec], ..State::default() }, cx);
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| reading(r)), was);
}

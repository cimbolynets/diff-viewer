//! How the window comes up: once, with its diff.

use super::comments::{leave, quit, start_again};
use super::*;
use crate::commits_view::{CommitsState, Selection};
use crate::entrance;
use crate::review::ReviewEvent;
use dv_core::comments::Side;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// A workspace whose diff is held up, as its window is brought up.
fn coming_up<'a>(cx: &'a mut TestAppContext, repo: &Fixture) -> (oneshot::Sender<()>, Entity<Workspace>, &'a mut VisualTestContext) {
    let diff = hold("diff");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    cx.deactivate_window();
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    (diff, ws, cx)
}

fn pass(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn opening(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| entrance::opening(cx))
}

#[gpui::test]
fn the_window_waits_for_the_diff(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (diff, ws, cx) = coming_up(cx, &repo);
    pass(cx, 100);
    assert!(opening(cx));
    // What the app was started with is asked for right away.
    let request = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| w.handle_request(dv_cli::OpenRequest::default(), window, cx));
        cx.run_until_parked();
        cx.update(|window, _| window.is_window_active())
    };
    assert!(!request(cx), "a request doesn't bring the window up early");
    release(diff, cx);
    pass(cx, 20);
    assert!(!opening(cx), "shown as soon as it is complete");
    active(&ws, cx).read_with(cx, |r, _| {
        assert!(r.shown.doc.is_some() && r.area_w > 0., "laid out");
    });
    assert!(request(cx), "later ones do");
}

/// What is around the diff comes in its own time.
#[gpui::test]
fn the_window_does_not_wait_for_the_sidebar(cx: &mut TestAppContext) {
    let repo = search_repo();
    let repos = hold("repos");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    cx.deactivate_window();
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    pass(cx, 20);
    assert!(!opening(cx) && ws.read_with(cx, |w, _| w.repos_reading));
    release(repos, cx);
    assert!(ws.read_with(cx, |w, _| !w.repos_reading));
}

/// A comment over code in view would push it down.
#[gpui::test]
fn the_window_waits_for_the_comments(cx: &mut TestAppContext) {
    let repo = search_repo();
    leave(&repo, "src/a.ts", Side::New, (12, 12), "Why?");
    let comments = hold("read-comments");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    cx.deactivate_window();
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    pass(cx, 100);
    assert!(opening(cx));
    release(comments, cx);
    pass(cx, 20);
    assert!(!opening(cx), "shown as soon as they are there");
    active(&ws, cx).read_with(cx, |r, _| assert!(r.comments.slots.len() == 1 && r.comments.slots[0].h > 0.));
}

/// They, and the commits they are found by, hold it up only so long.
#[gpui::test]
fn slow_comments_hold_the_window_up_only_so_long(cx: &mut TestAppContext) {
    let repo = search_repo();
    let commits = hold("commits");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    cx.deactivate_window();
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    pass(cx, 750);
    assert!(opening(cx));
    pass(cx, 100);
    assert!(!opening(cx));
    release(commits, cx);
    assert!(active(&ws, cx).read_with(cx, |r, _| matches!(r.commits, CommitsState::Ready(_))));
}

/// Not all of the changes first.
#[gpui::test]
fn the_window_waits_for_the_commit_that_was_read(cx: &mut TestAppContext) {
    let repo = search_repo();
    std::fs::write(repo.path.join("src/d.ts"), lines(200, |i| format!("d{i}"))).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).update(cx, |r, cx| {
        let CommitsState::Ready(c) = &r.commits else { panic!("commits") };
        let second = Selection::Commit(c.list.iter().find(|c| c.subject == "second").unwrap().sha.clone());
        r.select(second, cx)
    });
    cx.run_until_parked();
    let state = quit(&repo, &ws, cx);
    drop(ws);
    let commit = hold("select");
    let (ws, cx) = start_again(state, cx);
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    pass(cx, 100);
    assert!(opening(cx));
    release(commit, cx);
    pass(cx, 20);
    assert!(!opening(cx));
    assert!(active(&ws, cx).read_with(cx, |r, _| matches!(r.part_shown(), Selection::Commit(_))));
}

/// Only what a tab shows first waits for its comments.
#[gpui::test]
fn a_commit_picked_is_seen_at_once(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let comments = hold("read-comments");
    review.update(cx, |r, cx| {
        let CommitsState::Ready(c) = &r.commits else { panic!("commits") };
        r.select(Selection::Commit(c.list[0].sha.clone()), cx)
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(matches!(r.part_shown(), Selection::Commit(_)) && !r.comments.placed && !r.doc_came.waits()));
    release(comments, cx);
}

/// Its first frame is right, and is seen once nothing in it would move any more.
#[gpui::test]
fn a_diff_that_comes_after_the_window_comes_in_one_piece(cx: &mut TestAppContext) {
    let repo = search_repo();
    let state = repo.path.join(".git/dv-state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("settings.json"), r#"{"markdown_preview":false,"word_wrap":true}"#).unwrap();
    leave(&repo, "src/a.ts", Side::New, (12, 12), "Why?");
    let comments = hold("read-comments");
    let (diff, ws, cx) = coming_up(cx, &repo);
    pass(cx, 400);
    assert!(!opening(cx));
    let review = active(&ws, cx);
    let wrapped = Rc::new(Cell::new(None));
    let _told = cx.update(|_, cx| {
        let wrapped = wrapped.clone();
        cx.subscribe(&review, move |r, e: &ReviewEvent, cx| {
            if matches!(e, ReviewEvent::DiffLoaded) {
                wrapped.set(Some(r.read(cx).shown.wrapped_w));
            }
        })
    });
    release(diff, cx);
    review.read_with(cx, |r, _| {
        assert!(r.shown.doc.is_some() && r.doc_came.waits());
        assert_eq!(wrapped.get(), Some(f32::from(r.diff_scroll.bounds().size.width)), "laid out for the width it is drawn with");
    });
    release(comments, cx);
    assert!(review.read_with(cx, |r, _| !r.doc_came.waits() && r.comments.slots.len() == 1));
}

/// Nor for its background to be drawn: that is there from the last time, or comes when it is.
#[gpui::test]
fn the_window_does_not_wait_for_its_background(cx: &mut TestAppContext) {
    let repo = search_repo();
    let drawn = hold("backdrop");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    cx.deactivate_window();
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    pass(cx, 20);
    assert!(!opening(cx));
    // What there is first is as blurred as behind glass.
    let shown = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::backdrop::shown(cx).map(|b| b.sharp.size(0).width > b.blurred_size().width));
    assert_eq!(shown(cx), Some(false));
    release(drawn, cx);
    assert_eq!(shown(cx), Some(true));
}

#[gpui::test]
fn a_slow_diff_holds_the_window_up_only_so_long(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (diff, ws, cx) = coming_up(cx, &repo);
    pass(cx, 250);
    assert!(opening(cx));
    pass(cx, 100);
    assert!(!opening(cx));
    let review = active(&ws, cx);
    assert!(review.read_with(cx, |r, _| r.shown.doc.is_none()));
    release(diff, cx);
    assert!(review.read_with(cx, |r, _| r.shown.doc.is_some()));
}

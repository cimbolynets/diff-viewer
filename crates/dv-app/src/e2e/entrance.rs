//! How the window comes up: once, with its diff.

use super::*;
use crate::entrance;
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
fn the_window_does_not_wait_for_commits_or_the_sidebar(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (commits, repos) = (hold("commits"), hold("repos"));
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    cx.deactivate_window();
    cx.update(|window, cx| entrance::begin(ws.clone(), true, window, cx));
    pass(cx, 20);
    assert!(!opening(cx));
    let listed = |cx: &mut VisualTestContext| (active(&ws, cx).read_with(cx, |r, _| matches!(r.commits, crate::commits_view::CommitsState::Ready(_))), ws.read_with(cx, |w, _| !w.repos_reading));
    assert_eq!(listed(cx), (false, false));
    release(commits, cx);
    release(repos, cx);
    assert_eq!(listed(cx), (true, true));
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
    let shown = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::backdrop::shown(cx).map(|b| b.sharp.size(0).width > b.frost.size(0).width));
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

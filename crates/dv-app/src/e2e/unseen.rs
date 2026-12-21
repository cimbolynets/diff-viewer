//! Answers not seen yet: marked until their card has been on screen, still, for a moment.

use super::comments::{leave, repo, store, tell};
use super::*;
use crate::commits_view::Panel;
use crate::unseen::SEEN_AFTER;
use dv_core::comments::Side;
use dv_core::marks::{SEEN_FILE, Seen};
use std::time::Duration;

/// The app with the window active, as the user's is.
fn open_active<'a>(cx: &'a mut TestAppContext, repo: &Path) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (ws, cx) = open(cx, repo);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()));
    (ws, cx)
}

fn unseen(review: &Entity<Review>, cx: &mut VisualTestContext) -> Vec<u32> {
    let mut ids: Vec<u32> = review.read_with(cx, |r, _| r.unseen.keys().copied().collect());
    ids.sort_unstable();
    ids
}

fn wait(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// What is kept on disk, once written.
fn kept(repo: &Fixture) -> Seen {
    assert!(crate::drafts::flush());
    store(repo).read_own(SEEN_FILE).unwrap()
}

#[gpui::test]
fn an_answer_is_unseen_until_its_card_has_been_on_screen_a_moment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(unseen(&review, cx), [id]);
    for dot in [format!("unseen-{id}-2"), "panel-comments-unseen".into()] {
        assert!(cx.debug_bounds(Box::leak(dot.clone().into_boxed_str())).is_some(), "{dot}");
    }
    assert!(cx.debug_bounds(Box::leak(format!("unseen-{id}-1").into_boxed_str())).is_none(), "the user's own message");
    wait(cx, SEEN_AFTER.as_millis() as u64 - 100);
    assert_eq!(unseen(&review, cx), [id], "not yet");
    wait(cx, 100);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
    assert!(cx.debug_bounds("panel-comments-unseen").is_none());
    assert_eq!(kept(&repo).comments.get(&id), Some(&2));

    // A later answer is unseen again; read again as at the next start, the seen one isn't.
    store(&repo).reply(id, Some("Claude"), "and also").unwrap();
    cx.update(|_, cx| cx.set_global(crate::marks::Marks::default()));
    tell(&ws, cx, &repo);
    assert_eq!(unseen(&review, cx), [id]);
    review.read_with(cx, |r, _| assert!(!r.is_unseen(id, 2, true) && r.is_unseen(id, 3, true)));
}

/// An answer that comes while its card is on screen has a moment of its own.
#[gpui::test]
fn an_answer_that_comes_while_on_screen_waits_its_own_moment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    wait(cx, 400);
    store(&repo).reply(id, Some("Claude"), "and also").unwrap();
    tell(&ws, cx, &repo);
    wait(cx, SEEN_AFTER.as_millis() as u64 - 400 + 50);
    review.read_with(cx, |r, _| assert!(!r.is_unseen(id, 2, true) && r.is_unseen(id, 3, true), "the first seen, the second not yet"));
    wait(cx, 400);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

#[gpui::test]
fn an_answer_gone_from_the_screen_before_the_moment_is_not_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    wait(cx, 400);
    scroll_to(&review, cx, |r| r.content_height());
    wait(cx, 1000);
    assert_eq!(unseen(&review, cx), [id]);
    // Back on screen, it has its moment again.
    scroll_to(&review, cx, |_| 0.);
    wait(cx, 400);
    assert_eq!(unseen(&review, cx), [id]);
    wait(cx, SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

#[gpui::test]
fn answers_in_a_window_not_active_are_not_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Another window took the keys.
    let other = cx.add_window(|_, _| crate::ui::Nothing);
    other.update(cx, |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    assert!(!cx.update(|window, _| window.is_window_active()));
    wait(cx, 2000);
    assert_eq!(unseen(&review, cx), [id]);
    cx.update(|window, _| window.activate_window());
    wait(cx, SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

#[gpui::test]
fn the_users_reply_sees_the_answers_before_it(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(unseen(&review, cx), [id]);
    store(&repo).reply(id, None, "I see").unwrap();
    tell(&ws, cx, &repo);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

#[gpui::test]
fn u_goes_to_the_next_unseen_answer_in_the_order_of_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let first = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let second = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let asked = leave(&repo, "src/b.ts", Side::New, (21, 21), "no answer yet");
    for id in [first, second] {
        store(&repo).reply(id, Some("Claude"), "because").unwrap();
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    assert_eq!(unseen(&review, cx), [first, second]);
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(Box::leak(format!("comment-row-unseen-{second}").into_boxed_str())).is_some());
    assert!(cx.debug_bounds(Box::leak(format!("comment-row-unseen-{asked}").into_boxed_str())).is_none());
    // The newest first, as the list has them.
    let current = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.comments.current, r.comments.current_message));
    cx.simulate_keystrokes("u");
    assert_eq!(current(cx), (Some(second), Some(2)));
    cx.simulate_keystrokes("u");
    assert_eq!(current(cx), (Some(first), Some(2)));
    cx.simulate_keystrokes("shift-u");
    assert_eq!(current(cx), (Some(second), Some(2)));

    review.update(cx, |r, cx| r.see_all(cx));
    cx.run_until_parked();
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
    cx.simulate_keystrokes("u");
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("No unseen answers")));
}

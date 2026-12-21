//! Answers not seen yet: marked until their card has been on screen, still, for a moment.

use super::comments::{leave, repo, store, tell};
use super::*;
use crate::comments::CardId;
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

/// A repository of its own, for another tab.
fn repo_without_comments() -> Fixture {
    Fixture::new(&[("x.ts", lines(5, |i| format!("x{i}")), lines(5, |i| format!("y{i}")))])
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

/// In one-file mode an answer in another file isn't on screen, wherever its card would be.
#[gpui::test]
fn an_answer_in_a_file_not_shown_is_not_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (21, 21), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.view_file, file_index(r, "src/a.ts")));
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id]);
}

/// Of a card whose answer is above the screen, the buttons under it on screen don't see it; the
/// answer itself on screen does.
#[gpui::test]
fn an_answer_is_seen_for_its_text_not_its_cards_foot(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (40, 40), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    let card = |r: &Review| r.card_top(CardId::Thread(id)).unwrap();
    let foot = |r: &Review| {
        let (top, h) = card(r);
        top + h - 12. - r.head_h()
    };
    scroll_to(&review, cx, foot);
    review.read_with(cx, |r, _| assert_eq!(r.scroll_y(), foot(r), "only the card's last pixels show"));
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id]);
    scroll_to(&review, cx, |r| card(r).0 - r.head_h() - 10.);
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Its tab left and come back to, an answer has its moment again: whether the one it had went
/// by meanwhile or not.
#[gpui::test]
fn an_answer_in_a_tab_left_and_come_back_to_waits_its_moment_again(cx: &mut TestAppContext) {
    let repo = repo();
    let other = repo_without_comments();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    let spec = TabSpec { path: other.path.clone(), ..TabSpec::default() };
    let go = |tab: usize, cx: &mut VisualTestContext| {
        cx.update(|window, cx| ws.update(cx, |w, cx| w.activate(tab, window, cx)));
        cx.run_until_parked();
    };
    wait(cx, 400);
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, true, window, cx)));
    cx.run_until_parked();
    assert!(active(&ws, cx) != review);
    wait(cx, 200);
    go(0, cx);
    wait(cx, 100);
    assert_eq!(unseen(&review, cx), [id], "on screen for half a second in all");
    go(1, cx);
    wait(cx, 2000);
    go(0, cx);
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Under the settings, answers aren't seen; once those close, they are.
#[gpui::test]
fn answers_under_the_settings_are_not_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open_settings(window, cx)));
    cx.run_until_parked();
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id]);
    cx.update(|window, cx| ws.update(cx, |w, cx| w.close_settings(window, cx)));
    cx.run_until_parked();
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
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

/// An answer that resolves its comment (as `dv resolve` gives one) is told of on its file in the
/// tree and on its folded card too.
#[gpui::test]
fn an_answer_that_resolves_its_comment_is_told_of_on_its_file_and_card(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (21, 21), "why?");
    store(&repo).resolve(id, Some("Claude"), Some("Fixed.")).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(unseen(&review, cx), [id]);
    let b = review.read_with(cx, |r, _| file_index(r, "src/b.ts"));
    for name in [format!("tree-comments-{b}"), format!("folded-unseen-{id}")] {
        assert!(cx.debug_bounds(Box::leak(name.clone().into_boxed_str())).is_some(), "{name}");
    }
}

/// An unseen answer's dot in the comments' list moves nothing in its row.
#[gpui::test]
fn an_answers_dot_in_the_list_moves_nothing(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (21, 21), "why?");
    store(&repo).resolve(id, Some("Claude"), Some("Fixed.")).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    cx.run_until_parked();
    let bounds = |cx: &mut VisualTestContext, name: String| cx.debug_bounds(Box::leak(name.into_boxed_str()));
    assert!(bounds(cx, format!("comment-row-unseen-{id}")).is_some());
    let avatar = bounds(cx, format!("comment-row-avatar-{id}")).unwrap();
    review.update(cx, |r, cx| r.see_all(cx));
    cx.run_until_parked();
    assert!(bounds(cx, format!("comment-row-unseen-{id}")).is_none());
    assert_eq!(bounds(cx, format!("comment-row-avatar-{id}")).unwrap(), avatar);
}

/// An answer in a folded card opened where it is, at the top of the view, is seen in its moment,
/// with nothing else drawn meanwhile.
#[gpui::test]
fn an_answer_in_a_card_opened_where_it_is_is_seen_in_its_moment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (21, 21), "why?");
    store(&repo).resolve(id, Some("Claude"), Some("Fixed.")).unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.card_top(CardId::Thread(id)).unwrap().0 - r.head_h() - 4.);
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id], "folded");
    click(cx, &format!("comment-{id}"));
    assert!(review.read_with(cx, |r, _| r.comments.thread(id).is_some_and(|s| r.comments.expanded(s))));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// An answer gone to is seen in its moment once it is there, with nothing else drawn meanwhile.
#[gpui::test]
fn an_answer_gone_to_is_seen_in_its_moment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id], "not on screen");
    cx.simulate_keystrokes("u");
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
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

/// An answer as long as an agent's often are: `lines` lines that wrap.
fn long_answer(lines: usize) -> String {
    let lines: Vec<String> = (0..lines).map(|i| format!("- Line {i} of a long answer, that goes on over the width of its card as the answers of an agent do.")).collect();
    lines.join("\n")
}

/// A comment on a file gone since, so its card is after the diff, answered with a long answer of
/// `lines` lines and a short one: the short one resolves it, or not.
fn answered_on_a_file_gone(repo: &Fixture, resolved: bool, lines: usize) -> u32 {
    let id = leave(repo, "src/b.ts", Side::New, (20, 20), "What is this file even?");
    store(repo).reply(id, Some("Claude"), &long_answer(lines)).unwrap();
    match resolved {
        true => store(repo).resolve(id, Some("Claude"), Some("All of it is out now.")).unwrap(),
        false => store(repo).reply(id, Some("Claude"), "All of it is out now.").unwrap(),
    };
    git(&repo.path, &["rm", "-q", "src/b.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "drop b"]);
    id
}

/// Answers on a card after the diff, its file gone, are seen in their moment once gone to from the
/// list, with nothing else drawn meanwhile: the long one before the last is in view too.
#[gpui::test]
fn answers_after_the_diff_gone_to_from_the_list_are_seen_in_their_moment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = answered_on_a_file_gone(&repo, true, 12);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert_eq!(r.comments.end, [CardId::Thread(id)]));
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id], "not on screen");
    click(cx, &format!("comment-row-number-{id}"));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// The same in the diff: gone to from the list, the long answer before the last one is in view
/// with it, and both are seen.
#[gpui::test]
fn answers_in_the_diff_gone_to_from_the_list_are_seen_with_a_long_one_before_the_last(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (40, 40), "Why is this here?");
    store(&repo).reply(id, Some("Claude"), &long_answer(12)).unwrap();
    store(&repo).reply(id, Some("Claude"), "And it is gone now.").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id], "not on screen");
    click(cx, &format!("comment-row-number-{id}"));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Over the cards after the diff no file's header is pinned: an answer at the very top of the view
/// is on screen there.
#[gpui::test]
fn an_answer_at_the_top_of_the_view_after_the_diff_is_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = answered_on_a_file_gone(&repo, false, 12);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    let spans = cx.update(|window, cx| review.update(cx, |r, cx| r.message_spans(id, window, cx).unwrap()));
    let (_, top, _) = spans[1];
    scroll_to(&review, cx, move |_| top - 10.);
    review.read_with(cx, |r, _| assert!(r.scroll_y() == top - 10. && r.scroll_y() > r.layout.total(), "past the diff"));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Answers of comment `id` gone to from the list: whether all are seen in their moment.
fn gone_to_from_the_list(review: &Entity<Review>, cx: &mut VisualTestContext, id: u32) {
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(review, cx), [id], "not on screen");
    click(cx, &format!("comment-row-number-{id}"));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
}

/// After the diff, answers too tall to be in view with the buttons under them, gone to from the
/// list: they are in view from the first, and seen.
#[gpui::test]
fn answers_after_the_diff_too_tall_with_their_buttons_are_seen_once_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = answered_on_a_file_gone(&repo, true, 15);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    gone_to_from_the_list(&review, cx, id);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// The same in the diff.
#[gpui::test]
fn answers_in_the_diff_too_tall_with_their_buttons_are_seen_once_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (40, 40), "Why is this here?");
    store(&repo).reply(id, Some("Claude"), &long_answer(15)).unwrap();
    store(&repo).reply(id, Some("Claude"), "And it is gone now.").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    gone_to_from_the_list(&review, cx, id);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Answers too tall for the view together, gone to from the list: the first is in view whole, from
/// its start, and seen; the rest are seen as they come in view.
#[gpui::test]
fn of_answers_too_tall_for_the_view_the_first_is_seen_once_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (40, 40), "Why is this here?");
    store(&repo).reply(id, Some("Claude"), &long_answer(12)).unwrap();
    store(&repo).reply(id, Some("Claude"), &long_answer(12)).unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    gone_to_from_the_list(&review, cx, id);
    review.read_with(cx, |r, _| assert_eq!(r.unseen.get(&id), Some(&2), "the first seen, the last not"));
    let spans = cx.update(|window, cx| review.update(cx, |r, cx| r.message_spans(id, window, cx).unwrap()));
    let (_, top, _) = spans[1];
    review.read_with(cx, |r, _| assert_eq!(r.scroll_y() + r.header_cover(), top, "from its start"));
}

/// U goes to a comment's first new answer, and those after it come in view with it if all fit: all
/// are seen.
#[gpui::test]
fn u_brings_in_the_answers_after_the_one_it_goes_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (40, 40), "Why is this here?");
    store(&repo).reply(id, Some("Claude"), "Let me look.").unwrap();
    store(&repo).reply(id, Some("Claude"), &long_answer(12)).unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    wait(cx, 2 * SEEN_AFTER.as_millis() as u64);
    assert_eq!(unseen(&review, cx), [id], "not on screen");
    review.update(cx, |r, cx| r.next_unseen(true, cx));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// After the diff, an answer scrolled up out of the view isn't seen, nor those after it.
#[gpui::test]
fn an_answer_above_the_view_after_the_diff_is_not_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "What is this file even?");
    store(&repo).reply(id, Some("Claude"), &long_answer(12)).unwrap();
    store(&repo).reply(id, Some("Claude"), &long_answer(15)).unwrap();
    git(&repo.path, &["rm", "-q", "src/b.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "drop b"]);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    let spans = cx.update(|window, cx| review.update(cx, |r, cx| r.message_spans(id, window, cx).unwrap()));
    let (_, last, _) = spans[2];
    scroll_to(&review, cx, move |_| last + 10.);
    review.read_with(cx, |r, _| assert!(r.scroll_y() > spans[1].2 && r.scroll_y() > r.layout.total(), "the long one above the view"));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), [id]);
    review.read_with(cx, |r, _| assert_eq!(r.unseen.get(&id), Some(&1)));
}

/// With every file hidden, no file's header is pinned over the cards after them: an answer at the
/// very top of the view is on screen.
#[gpui::test]
fn with_every_file_hidden_an_answer_at_the_top_of_the_view_is_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let id = answered_on_a_file_gone(&repo, false, 12);
    let (ws, cx) = open_active(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![crate::file_mark::Kind::Code]));
    cx.run_until_parked();
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(r.doc.as_ref().unwrap().order.is_empty(), "all hidden"));
    let spans = cx.update(|window, cx| review.update(cx, |r, cx| r.message_spans(id, window, cx).unwrap()));
    let (_, top, _) = spans[1];
    scroll_to(&review, cx, move |_| top - 10.);
    review.read_with(cx, |r, _| assert_eq!(r.scroll_y(), top - 10.));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}


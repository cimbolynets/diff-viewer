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
    let tag = Box::leak(format!("unseen-{id}-2").into_boxed_str());
    for mark in [&*tag, "panel-comments-new"] {
        assert!(cx.debug_bounds(mark).is_some(), "{mark}");
    }
    assert!(cx.debug_bounds(Box::leak(format!("unseen-{id}-1").into_boxed_str())).is_none(), "the user's own message");
    wait(cx, SEEN_AFTER.as_millis() as u64 - 100);
    assert_eq!(unseen(&review, cx), [id], "not yet");
    wait(cx, 100);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
    assert!(cx.debug_bounds("panel-comments-new").is_none());
    assert_eq!(kept(&repo).comments.get(&id), Some(&2));
    // Its tag fades out.
    assert!(cx.debug_bounds(tag).is_some(), "fading");
    wait(cx, crate::ui::NEW_FADES.as_millis() as u64);
    assert!(cx.debug_bounds(tag).is_none());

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
    for name in [format!("tree-comments-{b}-new"), format!("folded-unseen-{id}")] {
        assert!(cx.debug_bounds(Box::leak(name.clone().into_boxed_str())).is_some(), "{name}");
    }
}

/// A new answer's tag moves nothing as it goes, in the comments' list nor on the folded card: not
/// the tag of what became of the comment's lines either.
#[gpui::test]
fn an_answers_tag_moves_nothing_as_it_goes(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let a = repo.path.join("src/a.ts");
    std::fs::write(&a, std::fs::read_to_string(&a).unwrap().replace("new3\n", "new3 = fixed\n")).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "fix"]);
    store(&repo).resolve(id, Some("Claude"), Some("Fixed.")).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    cx.run_until_parked();
    let bounds = |cx: &mut VisualTestContext, name: &String| cx.debug_bounds(Box::leak(name.clone().into_boxed_str()));
    let marks = [format!("comment-row-unseen-{id}"), format!("folded-unseen-{id}")];
    let still = [format!("comment-row-tag-{id}"), format!("comment-row-avatar-{id}"), format!("folded-tag-{id}"), format!("folded-chevron-{id}")];
    for m in &marks {
        assert!(bounds(cx, m).is_some(), "{m}");
    }
    let before: Vec<_> = still.iter().map(|n| bounds(cx, n).unwrap_or_else(|| panic!("{n}"))).collect();
    review.update(cx, |r, cx| r.see_all(cx));
    wait(cx, crate::ui::NEW_FADES.as_millis() as u64);
    for m in &marks {
        assert!(bounds(cx, m).is_none(), "{m}");
    }
    let after: Vec<_> = still.iter().map(|n| bounds(cx, n).unwrap()).collect();
    assert_eq!(after, before);
}

/// Answers seen one after another, each in its own moment, all fade out.
#[gpui::test]
fn answers_seen_one_after_another_all_fade_out(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    store(&repo).reply(id, Some("Claude"), "and also").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    wait(cx, SEEN_AFTER.as_millis() as u64 + 10);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
    let tags = [2, 3].map(|m| &*Box::leak(format!("unseen-{id}-{m}").into_boxed_str()));
    for tag in tags {
        assert!(cx.debug_bounds(tag).is_some(), "{tag} fading");
    }
    wait(cx, crate::ui::NEW_FADES.as_millis() as u64);
    for tag in tags {
        assert!(cx.debug_bounds(tag).is_none(), "{tag}");
    }
}

/// In one commit's diff, a comment whose line isn't in it isn't shown, nor pinned on the ruler.
#[gpui::test]
fn a_comment_not_in_a_commits_diff_has_no_pin(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let a = repo.path.join("src/a.ts");
    std::fs::write(&a, std::fs::read_to_string(&a).unwrap().replace("a50\n", "a50 second\n")).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(crate::commits_view::Selection::Commit(1), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert!(r.doc.as_ref().unwrap().diff.files.iter().any(|f| f.path() == "src/a.ts"), "its file is in the commit");
        assert!(r.comments.slots.is_empty(), "its line isn't");
        assert_eq!(r.pins(), Vec::<f32>::new());
    });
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
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("No new answers")));
}

/// Where comments are counted, those with new answers are; where an answer is shown, its tag says
/// how many there are.
#[gpui::test]
fn comments_with_new_answers_are_counted_and_their_answers_tagged(cx: &mut TestAppContext) {
    let repo = repo();
    let one = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let two = leave(&repo, "src/b.ts", Side::New, (21, 21), "and this?");
    store(&repo).reply(one, Some("Claude"), "because").unwrap();
    store(&repo).reply(two, Some("Claude"), "first").unwrap();
    store(&repo).resolve(two, Some("Claude"), Some("Fixed.")).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let (a, b) = review.read_with(cx, |r, _| (file_index(r, "src/a.ts"), file_index(r, "src/b.ts")));
    review.read_with(cx, |r, cx| {
        let now = cx.background_executor().now();
        assert_eq!((r.new_answers(one, now), r.new_answers(two, now)), (Some((1, 1.)), Some((2, 1.))));
        assert_eq!((r.new_in_file(a), r.new_in_file(b)), ((1, 1), (1, 2)));
        assert_eq!((r.new_in_section(true, now), r.new_in_section(false, now), r.new_answers_here()), (Some((1, 1.)), Some((2, 1.)), 3));
    });
    // The counters say how many comments have new answers.
    let marks = ["panel-comments-new".to_owned(), "panel-comments-says-2".into(), format!("tree-comments-{a}-new"), format!("tree-comments-{a}-says-1"), format!("tree-comments-{b}-new"), format!("tree-comments-{b}-says-1"), format!("folded-unseen-{two}")];
    for mark in marks {
        assert!(cx.debug_bounds(Box::leak(mark.clone().into_boxed_str())).is_some(), "{mark}");
    }
}

/// A folded file's header counts its comments with new answers, as its row in the tree does, and
/// the ruler pins them on it.
#[gpui::test]
fn a_folded_files_header_counts_its_comments_with_new_answers(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = review.read_with(cx, |r, _| file_index(r, "src/a.ts"));
    let header = Box::leak(format!("header-comments-{a}-new").into_boxed_str());
    assert!(cx.debug_bounds(header).is_none(), "its card shows them");
    review.read_with(cx, |r, _| {
        let line = r.comments.slots.iter().find(|s| s.cards.contains(&CardId::Thread(id))).unwrap().row as usize;
        assert_eq!(r.pins(), [r.layout.top(line)], "at its line");
    });
    review.update(cx, |r, cx| r.toggle_fold(a, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(header).is_some());
    review.read_with(cx, |r, _| assert_eq!(r.pins(), [r.layout.top(r.doc.as_ref().unwrap().file_rows[a] as usize)], "at its file's header"));
    review.update(cx, |r, cx| r.see_all(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(header).is_none());
    review.read_with(cx, |r, _| assert!(r.pins().is_empty()));
}

/// So does a folder closed in the tree, which it is by itself once its files are viewed.
#[gpui::test]
fn a_closed_folder_counts_its_comments_with_new_answers(cx: &mut TestAppContext) {
    let repo = repo();
    let ids = [leave(&repo, "src/a.ts", Side::New, (22, 22), "why?"), leave(&repo, "src/b.ts", Side::New, (21, 21), "and this?")];
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.mark_viewed(&r.files_in("src"), true, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tree-comments-in-0-new").is_none(), "none new");
    for id in ids {
        store(&repo).reply(id, Some("Claude"), "because").unwrap();
    }
    tell(&ws, cx, &repo);
    assert!(cx.debug_bounds("tree-comments-in-0-says-2").is_some());
    review.update(cx, |r, cx| r.toggle_dir("src", cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tree-comments-in-0-new").is_none(), "its files tell");
}

/// A folded section of the list tells of the new answers its rows would.
#[gpui::test]
fn a_folded_section_tells_of_its_new_answers(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (21, 21), "why?");
    store(&repo).resolve(id, Some("Claude"), Some("Fixed.")).unwrap();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("comments-resolved-new").is_none(), "its row tells");
    click(cx, "comments-resolved");
    click(cx, "comments-open");
    assert!(cx.debug_bounds("comments-resolved-new").is_some());
    assert!(cx.debug_bounds("comments-open-new").is_none(), "none new in it");
    // Seen, it fades out as the tags of the rows do.
    review.update(cx, |r, cx| r.see_all(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("comments-resolved-new").is_some(), "fading");
    wait(cx, crate::ui::NEW_FADES.as_millis() as u64);
    assert!(cx.debug_bounds("comments-resolved-new").is_none());
}

/// With motion reduced, the tag of an answer seen goes at once.
#[gpui::test]
fn with_motion_reduced_a_seen_answers_tag_goes_at_once(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let review = active(&ws, cx);
    let tag = Box::leak(format!("unseen-{id}-2").into_boxed_str());
    assert!(cx.debug_bounds(tag).is_some());
    review.update(cx, |r, cx| r.see_all(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(tag).is_none());
}

/// A comment in a file the settings hide has no place in the diff, so no pin on the ruler.
#[gpui::test]
fn a_comment_in_a_hidden_file_has_no_pin(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(id, Some("Claude"), "because").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![crate::file_mark::Kind::Code]));
    cx.run_until_parked();
    assert_eq!(unseen(&review, cx), [id]);
    review.read_with(cx, |r, _| assert!(r.pins().is_empty()));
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

/// Whether the answers of comment `id` are in view together at one place, but not with the buttons
/// under them.
fn only_the_buttons_too_much(review: &Entity<Review>, cx: &mut VisualTestContext, id: u32) {
    let spans = cx.update(|window, cx| review.update(cx, |r, cx| r.message_spans(id, window, cx).unwrap()));
    let h = spans.last().unwrap().2 - spans[1].1;
    let room = review.read_with(cx, |r, _| r.viewport_height() - r.head_h());
    assert!(h <= room && h + 90. > room, "the answers are {h} high, the view {room}");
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
    let id = answered_on_a_file_gone(&repo, true, 14);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    gone_to_from_the_list(&review, cx, id);
    only_the_buttons_too_much(&review, cx, id);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// The same in the diff.
#[gpui::test]
fn answers_in_the_diff_too_tall_with_their_buttons_are_seen_once_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (40, 40), "Why is this here?");
    store(&repo).reply(id, Some("Claude"), &long_answer(14)).unwrap();
    store(&repo).reply(id, Some("Claude"), "And it is gone now.").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    gone_to_from_the_list(&review, cx, id);
    only_the_buttons_too_much(&review, cx, id);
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

/// What the count of new answers on tab `i` says, if it has one.
fn on_tab(cx: &mut VisualTestContext, i: usize) -> Option<usize> {
    cx.debug_bounds(Box::leak(format!("tab-answers-{i}-new").into_boxed_str()))?;
    (0..100).find(|n| cx.debug_bounds(Box::leak(format!("tab-answers-{i}-says-{n}").into_boxed_str())).is_some())
}

/// A tab that isn't shown says how many of its comments have new answers, also one not read yet.
#[gpui::test]
fn tabs_behind_say_where_answers_wait(cx: &mut TestAppContext) {
    let (first, second) = (repo(), repo());
    // The app keeps both in one place.
    let state = |repo: &Fixture| repo.path.join(".git/dv-state");
    std::fs::create_dir_all(state(&first)).unwrap();
    std::os::unix::fs::symlink(state(&first), state(&second)).unwrap();
    for repo in [&first, &second] {
        leave(repo, "src/a.ts", Side::New, (22, 22), "why?");
        leave(repo, "src/b.ts", Side::New, (20, 20), "and this?");
    }
    store(&second).reply(1, Some("Claude"), "because").unwrap();
    let (ws, cx) = open_active(cx, &first.path);
    let spec = TabSpec { path: second.path.clone(), branch: Some("feature".into()), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    assert_eq!((on_tab(cx, 0), on_tab(cx, 1)), (None, Some(1)));
    // It takes the place of the button that closes the tab, which is back with the pointer on it.
    let count = cx.debug_bounds("tab-answers-1-new").unwrap().center();
    assert!(cx.debug_bounds("tab-1").unwrap().contains(&count));

    // The one shown counts them itself.
    store(&first).reply(1, Some("Claude"), "it is needed").unwrap();
    store(&first).reply(1, Some("Claude"), "for the config").unwrap();
    store(&first).resolve(2, Some("Claude"), Some("Gone")).unwrap();
    tell(&ws, cx, &first);
    assert_eq!((on_tab(cx, 0), on_tab(cx, 1)), (None, Some(1)));
    // Left before they were seen, it says so; the other one was seen meanwhile.
    ws.update_in(cx, |w, window, cx| w.activate(1, window, cx));
    cx.run_until_parked();
    assert_eq!((on_tab(cx, 0), on_tab(cx, 1)), (Some(2), None));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.see_all(cx));
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    assert_eq!((on_tab(cx, 0), on_tab(cx, 1)), (None, None));

    // One that comes while another tab is shown, at once; on another branch it isn't this tab's.
    store(&second).reply(2, Some("Claude"), "done").unwrap();
    tell(&ws, cx, &second);
    assert_eq!(on_tab(cx, 1), Some(1));
    leave_on(&second, "main");
    tell(&ws, cx, &second);
    assert_eq!(on_tab(cx, 1), Some(1), "of feature, not of main");
}

/// A comment on `branch`, answered.
fn leave_on(repo: &Fixture, branch: &str) {
    let git = dv_core::Repo::new(&repo.path);
    let commit = dv_core::repo::resolve(&git, "main").unwrap().unwrap();
    let new = dv_core::comments::NewThread {
        branch,
        commit: &commit,
        uncommitted: false,
        path: "src/a.ts",
        side: Side::New,
        start: 1,
        end: 1,
        text: "on main",
        content: &git.read_file(Some("main"), "src/a.ts").unwrap().unwrap(),
    };
    let id = store(repo).add(&new).unwrap().id;
    store(repo).reply(id, Some("Claude"), "there").unwrap();
}

/// So does the only comparison there is, behind a file's tab.
#[gpui::test]
fn the_only_comparison_says_where_answers_wait_behind_a_file(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.open_file(file_index(r, "src/b.ts"), None, cx));
    cx.run_until_parked();
    store(&repo).reply(1, Some("Claude"), "because").unwrap();
    tell(&ws, cx, &repo);
    assert_eq!((on_tab(cx, 0), on_tab(cx, 1)), (Some(1), None));
}

/// A tab not read yet counts the answers of the branch it will show, whatever its title says.
#[gpui::test]
fn a_tab_not_read_yet_counts_the_answers_of_what_it_compares(cx: &mut TestAppContext) {
    let (first, second) = (repo(), repo());
    let state = |repo: &Fixture| repo.path.join(".git/dv-state");
    std::fs::create_dir_all(state(&first)).unwrap();
    std::os::unix::fs::symlink(state(&first), state(&second)).unwrap();
    leave(&second, "src/a.ts", Side::New, (22, 22), "why?");
    store(&second).reply(1, Some("Claude"), "because").unwrap();
    // With main checked out, feature is what is compared.
    git(&second.path, &["checkout", "-q", "main"]);
    let (ws, cx) = open_active(cx, &first.path);
    let spec = TabSpec { path: second.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    assert_eq!(on_tab(cx, 1), Some(1));
    // Renamed since: the comments go with the branch.
    let spec = TabSpec { path: second.path.clone(), branch: Some("feature".into()), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    git(&second.path, &["checkout", "-q", "--detach", "feature"]);
    leave_on(&second, "HEAD");
    let spec = TabSpec { path: second.path.clone(), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    assert_eq!((on_tab(cx, 2), on_tab(cx, 3)), (Some(1), Some(1)));
}

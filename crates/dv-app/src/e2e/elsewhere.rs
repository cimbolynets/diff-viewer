//! Comments whose file isn't in the diff shown: they are in the list only, open there, and lead to a
//! diff that has them.

use super::comments::{comment_on, leave, long_talk, read, repo, store, tell, texts, threads, write};
use super::unseen::{long_answer, open_active, unseen, wait};
use super::*;
use crate::comments::CardId;
use crate::commits_view::{Panel, Selection};
use crate::elsewhere::Way;
use crate::unseen::SEEN_AFTER;
use dv_core::comments::Side;
use dv_core::compare::{Comparison, Preset};
use std::collections::HashSet;

fn bounds(cx: &mut VisualTestContext, name: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

fn away(review: &Entity<Review>, cx: &mut VisualTestContext) -> HashSet<u32> {
    review.read_with(cx, |r, _| r.comments.away.clone())
}

fn pick(review: &Entity<Review>, cx: &mut VisualTestContext, preset: Preset) {
    review.update(cx, |r, cx| r.pick_preset(preset, cx));
    cx.run_until_parked();
}

fn panel(cx: &mut VisualTestContext, width: f32) {
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.side_w = width));
    cx.run_until_parked();
}

/// The branch drops `src/b.ts`, which has comments.
fn drop_b(repo: &Fixture) {
    git(&repo.path, &["rm", "-q", "src/b.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "drop b"]);
}

fn short(repo: &Fixture, rev: &str) -> String {
    let out = Command::new("git").arg("-C").arg(&repo.path).args(["rev-parse", "--short", rev]).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// With nothing uncommitted every comment is on something else: there are no cards under the empty
/// diff, a click opens one in the list where it is, the diff staying as it is, and another closes it.
#[gpui::test]
fn a_comment_the_diff_doesnt_have_opens_in_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let first = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    let second = leave(&repo, "src/a.ts", Side::New, (22, 24), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert!(away(&review, cx).is_empty());
    pick(&review, cx, Preset::Uncommitted);
    assert_eq!(away(&review, cx), HashSet::from([first, second]));
    review.read_with(cx, |r, _| {
        assert!(r.shown.doc.as_ref().unwrap().diff.files.is_empty() && r.comments.end.is_empty() && r.end_height() == 0.);
        assert!(r.comments.shown.iter().all(|s| !s.deleted), "the files are there");
    });
    assert!(bounds(cx, "comment-1").is_none());
    click(cx, "panel-comments");
    for id in [first, second] {
        assert!(bounds(cx, &format!("comment-row-tag-{id}")).is_some());
    }
    let row = bounds(cx, "comment-row-1").unwrap();
    let above = bounds(cx, "comment-row-2").unwrap();
    click(cx, "comment-row-1");
    let opened = bounds(cx, "comment-opened-1").expect("opened");
    assert_eq!((opened.origin, opened.size.width), (row.origin, row.size.width), "in its place");
    assert!(opened.size.height > row.size.height && bounds(cx, "comment-row-1").is_none());
    assert_eq!(bounds(cx, "comment-row-2"), Some(above));
    assert!(bounds(cx, "message-1-1").is_some() && bounds(cx, "comment-became-1").is_none());
    review.read_with(cx, |r, _| assert_eq!((r.cmp.preset, r.comments.current), (Preset::Uncommitted, Some(first))));
    ws.read_with(cx, |w, _| assert!(!w.history.can(false), "nothing to go back from"));
    // Two at a time.
    click(cx, "comment-row-2");
    assert!(bounds(cx, "comment-opened-1").is_some() && bounds(cx, "comment-opened-2").is_some());
    click(cx, "comment-close-2");
    click(cx, "comment-close-1");
    assert_eq!((bounds(cx, "comment-row-1"), bounds(cx, "comment-row-2")), (Some(row), Some(above)));
    review.read_with(cx, |r, _| assert_eq!((r.comments.current, r.held_comment()), (None, None)));
}

/// Which diffs have it is looked for anew in another comparison: until then no way is offered.
#[gpui::test]
fn the_way_to_a_comment_goes_with_the_comparison(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    pick(&review, cx, Preset::Uncommitted);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    assert!(bounds(cx, "comment-way-1").is_some());
    let held = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "main"), cx));
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.comments.ways.is_empty()) && bounds(cx, "comment-way-1").is_none());
    release(held, cx);
}

/// The arrow goes to the first comparison of the bar that has the comment, with the list as it was;
/// back is the comparison that was shown, with the comment opened.
#[gpui::test]
fn an_opened_comment_leads_to_the_diff_that_has_it(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    pick(&review, cx, Preset::Uncommitted);
    click(cx, "panel-comments");
    assert!(review.read_with(cx, |r, _| r.comments.ways.is_empty()), "looked for once it is opened");
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.comments.ways.get(&id), Some(&Some(Way::Preset(Preset::LocalBase)))));
    click(cx, "comment-way-1");
    let in_view = |r: &Review| {
        let (top, h) = r.card_top(CardId::Thread(id)).expect("its card");
        top >= r.scroll_y() + r.header_cover() && top + h <= r.scroll_y() + r.viewport_height()
    };
    review.read_with(cx, |r, _| {
        assert_eq!((r.cmp, r.explicit.as_ref(), r.panel), (Comparison::new(Preset::LocalBase), None, Panel::Comments));
        assert!(r.comments.away.is_empty() && r.comments.going.is_none() && in_view(r));
        assert_eq!((r.comments.current, r.held_comment()), (Some(id), Some(id)));
    });
    assert!(bounds(cx, "comment-row-1").is_some() && bounds(cx, "comment-opened-1").is_none());
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.cmp.preset, r.panel), (Preset::Uncommitted, Panel::Comments)));
    assert!(bounds(cx, "comment-opened-1").is_some());
    cx.simulate_keystrokes("cmd-]");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.cmp.preset == Preset::LocalBase && in_view(r)));
}

/// Another comparison picked meanwhile is what is shown.
#[gpui::test]
fn a_comparison_picked_on_the_way_is_what_is_shown(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    pick(&review, cx, Preset::Uncommitted);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    let held = hold("diff");
    click(cx, "comment-way-1");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", "feature"), cx));
    release(held, cx);
    review.read_with(cx, |r, _| assert_eq!((r.explicit.clone(), r.scroll_y()), (Some(DiffSpec::merge_base("main", "feature")), 0.)));
}

/// A comment on a file deleted since says so, shows the lines as they were, and goes to the commit it
/// was written on, where its file is still there.
#[gpui::test]
fn a_comment_on_a_deleted_file_leads_to_its_commit(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    let written = short(&repo, "feature");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    review.read_with(cx, |r, _| assert!(r.comments.away.contains(&id) && r.comments.thread(id).unwrap().deleted));
    scroll_to(&review, cx, |_| 200.);
    let y = review.read_with(cx, |r, _| r.scroll_y());
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    assert!(bounds(cx, "comment-became-1").is_some());
    let over = DiffSpec::merge_base("main", &written);
    review.read_with(cx, |r, _| assert_eq!(r.comments.ways.get(&id), Some(&Some(Way::Commit(over.clone())))));
    click(cx, "comment-way-1");
    review.read_with(cx, |r, cx| {
        assert_eq!(r.explicit.as_ref(), Some(&over));
        assert!(r.comments.away.is_empty() && r.comments.thread(id).unwrap().at.unchanged());
        assert!(r.comment_in_view(id, cx));
    });
    assert!(bounds(cx, "comment-1").is_some());
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.explicit.clone(), r.scroll_y()), (Some(DiffSpec::merge_base("main", "feature")), y)));
    assert!(bounds(cx, "comment-opened-1").is_some());
}

/// A file that what is shown doesn't have yet wasn't deleted. Lines that were never committed are in
/// the uncommitted changes only, and nowhere once they are thrown away.
#[gpui::test]
fn only_a_deleted_file_is_called_that(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/new.ts", "one\ntwo\n");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    pick(&review, cx, Preset::Uncommitted);
    comment_on(&review, cx, "src/new.ts", Side::New, (2, 2));
    cx.simulate_input("new here");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let id = threads(&repo)[0].id;
    let deleted = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.comments.away.contains(&id), r.comments.thread(id).unwrap().deleted));
    pick(&review, cx, Preset::LocalBase);
    assert_eq!(deleted(cx), (true, false));
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    let way = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.comments.ways.get(&id).cloned());
    assert_eq!(way(cx), Some(Some(Way::Preset(Preset::Uncommitted))));
    std::fs::remove_file(repo.path.join("src/new.ts")).unwrap();
    refresh(&review, cx);
    assert_eq!(deleted(cx), (true, true));
    assert_eq!(way(cx), Some(None));
    assert!(bounds(cx, "comment-way-1").is_none() && bounds(cx, "comment-reply-1").is_some());
}

/// One commit lacks nearly all comments: a click on one that the comparison has goes there, as
/// before; one that isn't in that either opens in the list.
#[gpui::test]
fn in_a_commit_a_comment_of_the_comparison_is_gone_to_there(cx: &mut TestAppContext) {
    let repo = repo();
    let here = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let gone = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    drop_b(&repo);
    write(&repo, "src/long.ts", "short\n");
    git(&repo.path, &["commit", "-qam", "shorter"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    review.update(cx, |r, cx| r.select(nth(r, 2), cx));
    cx.run_until_parked();
    assert_eq!(away(&review, cx), HashSet::from([gone]));
    click(cx, &format!("comment-row-{gone}"));
    review.read_with(cx, |r, _| assert!(r.shown.sel == nth(r, 2) && r.is_opened_here(gone)));
    click(cx, &format!("comment-row-{here}"));
    review.read_with(cx, |r, cx| assert!(r.shown.sel == Selection::All && r.comment_in_view(here, cx)));
    // In the commit that has it, it isn't away.
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    assert!(away(&review, cx).is_empty());
}

/// C answers the comment opened in the list, there, and ⇧C resolves it, which closes it; reopened it
/// stays opened. Esc keeps what was written, as closing it does.
#[gpui::test]
fn the_keys_are_about_the_comment_opened_in_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    cx.simulate_keystrokes("c");
    cx.simulate_input("half an answer");
    let field = bounds(cx, "draft-field").expect("its field");
    let card = bounds(cx, "comment-opened-1").unwrap();
    assert!(card.contains(&field.origin) && field.right() < card.right() && bounds(cx, "comment-way-1").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(texts(&review, cx).is_empty() && bounds(cx, "comment-way-1").is_some());
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(texts(&review, cx), ["half an answer"]);
    click(cx, "comment-close-1");
    assert!(texts(&review, cx).is_empty() && bounds(cx, "comment-row-1").is_some());
    click(cx, "comment-row-1");
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(texts(&review, cx), ["half an answer"]);
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].messages[1].text, "half an answer");
    assert!(bounds(cx, "message-1-2").is_some(), "opened still");
    cx.simulate_keystrokes("shift-c");
    cx.run_until_parked();
    assert!(!threads(&repo)[0].is_open());
    assert!(bounds(cx, "comment-opened-1").is_none() && bounds(cx, "comment-row-1").is_some());
    click(cx, "comment-row-1");
    click(cx, "comment-toggle-1");
    assert!(threads(&repo)[0].is_open() && bounds(cx, "comment-opened-1").is_some());
    // Out of sight, it is gone back to first.
    review.update(cx, |r, cx| r.set_panel(Panel::Files, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-c");
    cx.run_until_parked();
    assert!(threads(&repo)[0].is_open() && bounds(cx, "comment-opened-1").is_some());
    review.read_with(cx, |r, _| assert!(r.comments.away.contains(&id) && r.explicit == Some(DiffSpec::merge_base("main", "feature"))));
}

/// One opened stays where it is while it is answered, though it is the latest then.
#[gpui::test]
fn an_opened_comment_stays_where_it_is_as_answers_come(cx: &mut TestAppContext) {
    let repo = repo();
    let old = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    // By the second.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    leave(&repo, "src/b.ts", Side::New, (30, 30), "and this?");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    let at = bounds(cx, "comment-opened-1").unwrap();
    store(&repo).reply(old, Some("Claude"), "No").unwrap();
    tell(&ws, cx, &repo);
    let now = bounds(cx, "comment-opened-1").unwrap();
    assert!(now.origin == at.origin && now.size.height > at.size.height);
    click(cx, "comment-close-1");
    let (first, second) = (bounds(cx, "comment-row-1").unwrap(), bounds(cx, "comment-row-2").unwrap());
    assert!(first.top() < second.top(), "the latest, once closed");
}

/// U opens the next new answer in the list where the diff doesn't have it, whatever the panel shows
/// and the list is searched for; there it is seen in its moment. M passes such comments over.
#[gpui::test]
fn new_answers_outside_the_diff_are_read_in_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    store(&repo).reply(id, Some("Claude"), "It isn't.").unwrap();
    drop_b(&repo);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("m");
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("No open comments in this diff")));
    let seen_after = SEEN_AFTER.as_millis() as u64 + 50;
    review.update(cx, |r, cx| {
        r.set_panel(Panel::Comments, cx);
        r.comments.fold_section(true, true);
    });
    wait(cx, seen_after);
    assert_eq!(unseen(&review, cx), [id], "not from the list");
    review.update_in(cx, |r, window, cx| r.comments_input.update(cx, |s, cx| s.set_value("nothing like it", window, cx)));
    review.update(cx, |r, cx| {
        r.comments.query = "nothing like it".into();
        r.set_panel(Panel::Files, cx);
    });
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.side_open = false));
    cx.run_until_parked();
    cx.simulate_keystrokes("u");
    cx.run_until_parked();
    assert!(bounds(cx, "message-1-2").is_some(), "the answer");
    review.read_with(cx, |r, _| assert_eq!((r.panel, r.comments.query.as_str(), r.comments.current_message), (Panel::Comments, "", Some(2))));
    wait(cx, seen_after);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Of answers taller than the list, the first is in view from its start, under the comment's head,
/// and is seen; the last once it is scrolled to.
#[gpui::test]
fn a_tall_comment_opens_at_its_first_new_answer(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    for _ in 0..2 {
        store(&repo).reply(id, Some("Claude"), &long_answer(7)).unwrap();
    }
    drop_b(&repo);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    let head = bounds(cx, "comment-close-1").unwrap();
    let list = review.read_with(cx, |r, _| r.side_scroll.bounds());
    let answer = bounds(cx, "message-1-2").unwrap();
    assert!((f32::from(answer.top() - head.bottom())).abs() < 1., "under its head: {answer:?} {head:?} {list:?}");
    assert!((f32::from(head.top() - list.top())).abs() < 2., "which stays at the top");
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    review.read_with(cx, |r, _| assert_eq!(r.unseen.get(&id), Some(&2), "the first seen, the last not"));
    review.update(cx, |r, cx| {
        r.side_scroll.set_offset(gpui::point(px(0.), px(-10_000.)));
        cx.notify();
    });
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
    // From there a click on its head closes it, with it in view.
    click(cx, "comment-close-1");
    let row = bounds(cx, "comment-row-1").expect("its row");
    assert!(list.contains(&row.origin));
}

/// What is written in a comment taller than the list stays in view as it is typed.
#[gpui::test]
fn an_answer_written_in_the_list_stays_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    long_talk(&repo);
    git(&repo.path, &["rm", "-q", "-f", "src/a.ts"]);
    git(&repo.path, &["commit", "-qm", "gone"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    let list = review.read_with(cx, |r, _| r.side_scroll.bounds());
    let seen = |cx: &mut VisualTestContext| {
        let (field, save) = (bounds(cx, "draft-field").expect("a field"), bounds(cx, "draft-save").expect("its buttons"));
        field.top() >= list.top() && save.bottom() <= list.bottom()
    };
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(1, window, cx)));
    cx.run_until_parked();
    assert!(seen(cx));
    for _ in 0..8 {
        cx.simulate_input("a line of it");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(seen(cx));
    }
}

/// An opened comment is as high as measured, at any width and size, whatever is in it: under its
/// last button there is the space there should be.
#[gpui::test]
fn an_opened_comment_is_as_high_as_measured(cx: &mut TestAppContext) {
    let repo = repo();
    let text = lines(30, |i| match i {
        5 => "\t\tif (order.items.every((item) => prices.has(item.sku)) && order.total > 0 && !order.cancelled) {".into(),
        6 => "\t\t\treturn;".into(),
        7 => "x".repeat(2000),
        i => format!("line {i}"),
    });
    write(&repo, "src/b.ts", &text);
    git(&repo.path, &["commit", "-qam", "code"]);
    let id = leave(&repo, "src/b.ts", Side::New, (5, 8), "What does `every` do here?\n\n- one\n- two that goes on for longer than the row it is in\n\n```\nlet code = 1;\n```");
    store(&repo).reply(id, Some("Claude"), &long_answer(2)).unwrap();
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    for (font, width) in [(13., 230.), (13., 322.), (13., 341.), (13., 645.), (14., 260.), (14., 340.), (16., 340.)] {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = font));
        panel(cx, width);
        review.update(cx, |r, cx| {
            r.side_scroll.set_offset(gpui::point(px(0.), px(-10_000.)));
            cx.notify();
        });
        cx.run_until_parked();
        let (card, reply, toggle) = (bounds(cx, "comment-opened-1").unwrap(), bounds(cx, "comment-reply-1").unwrap(), bounds(cx, "comment-toggle-1").unwrap());
        let way = bounds(cx, "comment-way-1").unwrap();
        assert!((f32::from(card.bottom() - reply.bottom()) - 13.).abs() < 0.6, "{font} {width}: {card:?} {reply:?}");
        let last = bounds(cx, "message-1-2").unwrap();
        assert!((f32::from(reply.top() - last.bottom())).abs() < 0.6, "{font} {width}: {last:?} {reply:?}");
        assert!(way.left() >= toggle.right() && way.right() <= card.right(), "{font} {width}: {toggle:?} {way:?}");
    }
}

/// A comment being written whose file left the diff has its card after it: with files, with all of
/// them hidden, one at a time, and with none left.
#[gpui::test]
fn text_of_a_new_comment_stays_after_the_diff(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (20, 20));
    cx.simulate_input("half a comment");
    drop_b(&repo);
    refresh(&review, cx);
    let card = review.read_with(cx, |r, _| {
        assert_eq!(r.comments.end.len(), 1);
        r.comments.end[0]
    });
    let shown = |cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| {
            r.comments.reveal = Some((card, crate::comments::Reveal::Nearest));
            cx.notify();
        });
        cx.run_until_parked();
        cx.run_until_parked();
        let area = review.read_with(cx, |r, _| r.diff_scroll.bounds());
        bounds(cx, "composer").is_some_and(|b| b.top() >= area.top() && b.bottom() <= area.bottom())
    };
    assert!(shown(cx));
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    review.update(cx, |r, cx| r.go_to_file(0, cx));
    cx.run_until_parked();
    assert!(bounds(cx, "composer").is_none(), "under the last file only");
    assert!(shown(cx));
    let hide = |cx: &mut VisualTestContext, kinds: &[crate::file_mark::Kind]| {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = kinds.to_vec()));
        cx.run_until_parked();
    };
    hide(cx, &[crate::file_mark::Kind::Code]);
    assert!(shown(cx));
    hide(cx, &[]);
    git(&repo.path, &["checkout", "-q", "main", "--", "src"]);
    git(&repo.path, &["commit", "-qam", "undo"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().diff.files.is_empty() || r.comments.end.is_empty()));
    assert_eq!(texts(&review, cx), ["half a comment"]);
    assert!(bounds(cx, "composer").is_some());
}

/// An answer being written in the diff goes on in the list once its file isn't in the diff shown; sent
/// there, the comment stays opened.
#[gpui::test]
fn an_answer_begun_in_the_diff_goes_on_in_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.simulate_input("because");
    pick(&review, cx, Preset::Uncommitted);
    assert!(bounds(cx, "comment-opened-1").is_some() && bounds(cx, "draft-field").is_some());
    click(cx, "draft-save");
    assert_eq!(threads(&repo)[0].messages[1].text, "because");
    assert!(bounds(cx, "message-1-2").is_some() && bounds(cx, "comment-way-1").is_some());
}

/// The search goes to a comment the diff doesn't have in the list, the field keeping the keys.
#[gpui::test]
fn the_search_opens_what_it_finds_in_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let gone = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    leave(&repo, "src/a.ts", Side::New, (22, 22), "is that used?");
    leave(&repo, "src/a.ts", Side::New, (24, 24), "something else");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-search");
    cx.simulate_input("used");
    let current = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.comments.current, r.is_opened_here(gone)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(current(cx), (Some(2), false));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(current(cx), (Some(gone), true));
    cx.simulate_input("!");
    assert_eq!(review.read_with(cx, |r, _| r.comments.query.clone()), "used!");
}

// ---- writing in one ----------------------------------------------------------------------

/// Begins an answer to comment `id`, with `text`.
fn answer(review: &Entity<Review>, cx: &mut VisualTestContext, id: u32, text: &str) {
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.run_until_parked();
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn side_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| crate::ui::panels(cx).side_open)
}

fn in_list(review: &Entity<Review>, cx: &mut VisualTestContext, name: &str) -> bool {
    let list = review.read_with(cx, |r, _| r.side_scroll.bounds());
    bounds(cx, name).is_some_and(|b| b.top() >= list.top() - px(1.) && b.bottom() <= list.bottom() + px(1.))
}

/// An answer being written in the diff whose file leaves it goes on in the list, whatever the panel
/// shows and if it is hidden.
#[gpui::test]
fn an_answer_follows_its_file_out_of_the_diff(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.side_open = false));
    review.update(cx, |r, _| r.comments.fold_section(true, true));
    answer(&review, cx, id, "half ");
    drop_b(&repo);
    refresh(&review, cx);
    cx.simulate_input("an answer");
    assert_eq!(texts(&review, cx), ["half an answer"]);
    assert!(side_open(cx) && bounds(cx, "comment-opened-1").is_some() && in_list(&review, cx, "draft-field"));
}

/// One written in the list stays there though its file comes into the diff, until it is put away or
/// sent; then the diff has the comment. Also one resolved before the changes compared.
#[gpui::test]
fn an_answer_in_the_list_stays_there_until_it_is_done(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).resolve(id, None, None).unwrap();
    git(&repo.path, &["commit", "-q", "--allow-empty", "-m", "later"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    pick(&review, cx, Preset::Uncommitted);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    answer(&review, cx, id, "this ");
    let field = bounds(cx, "draft-field").unwrap();
    let text = read(&repo, "src/a.ts");
    write(&repo, "src/a.ts", &(text + "more\n"));
    write(&repo, "src/b.ts", "other\n");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.shown.doc.as_ref().unwrap().diff.files.len(), 2));
    cx.simulate_input("came back");
    assert_eq!(texts(&review, cx), ["this came back"]);
    assert_eq!(bounds(cx, "draft-field"), Some(field), "where it was");
    // Also while something else is looked at.
    focus_diff(&review, cx);
    write(&repo, "src/b.ts", "another\n");
    refresh(&review, cx);
    assert_eq!(bounds(cx, "draft-field"), Some(field), "where it was");
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(away(&review, cx).is_empty() && bounds(cx, "comment-row-1").is_some());
    click(cx, "comment-row-1");
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(texts(&review, cx), ["this came back"]);
    assert!(bounds(cx, "comment-1").is_some() && bounds(cx, "draft-field").is_some());
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].messages[1].text, "this came back");
}

/// So it does when the uncommitted changes that were shown are committed, and all changes come in their
/// place.
#[gpui::test]
fn an_answer_in_the_list_stays_as_what_is_shown_is_committed(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    write(&repo, "src/b.ts", "other\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    answer(&review, cx, id, "half ");
    git(&repo.path, &["commit", "-qam", "all"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, Selection::All));
    cx.simulate_input("an answer");
    assert_eq!(texts(&review, cx), ["half an answer"]);
    assert!(review.read_with(cx, |r, _| r.is_opened_here(id)) && in_list(&review, cx, "draft-field"));
}

/// An answer that isn't being typed in the diff just now is in the list too once its file is gone from
/// that: which is said, unless the list is there.
#[gpui::test]
fn an_answer_that_leaves_the_diff_is_told_of(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, _| r.comments.fold_section(true, true));
    answer(&review, cx, id, "half an answer");
    focus_diff(&review, cx);
    drop_b(&repo);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((r.notice.as_deref(), r.panel), (Some("Your reply to #1 is in Comments"), Panel::Files)));
    click(cx, "panel-comments");
    assert!(bounds(cx, "draft-field").is_some());
}

/// It goes along to a comparison that has the comment.
#[gpui::test]
fn an_answer_goes_along_to_a_diff_that_has_its_comment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    pick(&review, cx, Preset::Uncommitted);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    answer(&review, cx, id, "half ");
    pick(&review, cx, Preset::LocalBase);
    cx.simulate_input("an answer");
    assert_eq!(texts(&review, cx), ["half an answer"]);
    let diff = review.read_with(cx, |r, _| r.diff_scroll.bounds());
    assert!(diff.contains(&bounds(cx, "draft-field").unwrap().origin));
}

/// A comment resolved while it is answered in the list, or read there, stays where it is.
#[gpui::test]
fn an_opened_comment_stays_where_it_is_as_it_is_resolved(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    leave(&repo, "src/b.ts", Side::New, (30, 30), "and this?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, _| r.comments.fold_section(false, true));
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    answer(&review, cx, id, "half ");
    let at = bounds(cx, "comment-opened-1").unwrap();
    store(&repo).resolve(id, Some("Claude"), None).unwrap();
    tell(&ws, cx, &repo);
    cx.simulate_input("an answer");
    assert_eq!(texts(&review, cx), ["half an answer"]);
    assert_eq!(bounds(cx, "comment-opened-1"), Some(at));
    click(cx, "comment-close-1");
    assert!(bounds(cx, "comment-row-1").is_none(), "with the resolved ones, which are folded");
}

/// An answer to a resolved comment opens it again: it is followed to where the list has it then,
/// also if those are folded.
#[gpui::test]
fn an_answered_comment_is_followed_to_the_open_ones(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    store(&repo).resolve(id, None, None).unwrap();
    for i in 0..30 {
        leave(&repo, "src/b.ts", Side::New, (1 + i, 1 + i), "and this?");
    }
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    for fold in [false, true] {
        review.update(cx, |r, cx| r.open_here(id, crate::comments::Reveal::Nearest, cx));
        cx.run_until_parked();
        review.update(cx, |r, _| r.comments.fold_section(true, fold));
        answer(&review, cx, id, "it is back");
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
        assert!(threads(&repo)[0].is_open() && in_list(&review, cx, "comment-opened-1"), "{fold}");
        click(cx, "comment-toggle-1");
        assert!(!threads(&repo)[0].is_open());
    }
}

/// Hiding the list, or showing another in its place, doesn't leave the keys in a field that is gone.
#[gpui::test]
fn the_keys_leave_a_field_that_goes_out_of_sight(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for keys in ["cmd-b", "ctrl-1", "ctrl-2"] {
        review.update(cx, |r, cx| r.open_here(id, crate::comments::Reveal::Nearest, cx));
        cx.run_until_parked();
        answer(&review, cx, id, "a");
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert!(bounds(cx, "draft-field").is_none(), "{keys}");
        cx.simulate_keystrokes("ctrl-3");
        cx.run_until_parked();
        assert!(bounds(cx, "draft-field").is_some(), "{keys}");
    }
    // Scrolled out of view it is typed in still, and comes back.
    for i in 0..30 {
        leave(&repo, "src/a.ts", Side::New, (1 + i, 1 + i), "and this?");
    }
    tell(&ws, cx, &repo);
    answer(&review, cx, id, "b");
    review.update(cx, |r, cx| {
        r.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!in_list(&review, cx, "draft-field"));
    let before = texts(&review, cx)[0].clone();
    cx.simulate_input("c");
    cx.run_until_parked();
    assert_eq!(texts(&review, cx), [before + "c"]);
    assert!(in_list(&review, cx, "draft-field"));
}

/// The palette's Reply writes in the comment gone to also when the list is searched for others.
#[gpui::test]
fn an_answer_ends_the_search_that_hides_it(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    click(cx, "comment-search");
    cx.simulate_input("other");
    cx.run_until_parked();
    assert!(bounds(cx, "comment-opened-1").is_none());
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_held(window, cx)));
    cx.run_until_parked();
    cx.simulate_input("no");
    assert_eq!(texts(&review, cx), ["no"]);
    assert!(in_list(&review, cx, "draft-field"));
}

/// A button of an opened comment makes that the one the keys are about.
#[gpui::test]
fn the_comment_answered_is_the_one_the_keys_are_about(cx: &mut TestAppContext) {
    let repo = repo();
    let first = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    leave(&repo, "src/b.ts", Side::New, (30, 30), "and this?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    click(cx, "comment-row-2");
    click(cx, "comment-reply-1");
    cx.simulate_input("no");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.comments.current, Some(first)));
    cx.simulate_keystrokes("shift-c");
    cx.run_until_parked();
    assert_eq!(threads(&repo).iter().map(|t| t.is_open()).collect::<Vec<_>>(), [false, true]);
}

/// With no diff to show, a comment is answered and resolved in the list all the same.
#[gpui::test]
fn a_comment_is_answered_where_nothing_can_be_compared(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", "gone"), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(matches!(r.state, crate::review::LoadState::Failed(_))));
    answer(&review, cx, id, "no");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert!(bounds(cx, "message-1-2").is_some());
    click(cx, "comment-toggle-1");
    review.read_with(cx, |r, _| assert!(!r.comments.thread(id).unwrap().thread.is_open()));
}

// ---- going to one ------------------------------------------------------------------------

/// U and the search show the message they go to, also in a comment taller than the list that is
/// listed already.
#[gpui::test]
fn a_message_far_down_an_opened_comment_is_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), &long_answer(20));
    store(&repo).reply(id, Some("Claude"), "The needle.").unwrap();
    drop_b(&repo);
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("u");
    cx.run_until_parked();
    assert!(in_list(&review, cx, "message-1-2"));
    click(cx, "comment-search");
    cx.simulate_input("needle");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(in_list(&review, cx, "message-1-2"));
}

/// A comment clicked before the comments are placed in the diff that just came is gone to where it
/// turns out to be.
#[gpui::test]
fn a_comment_clicked_before_it_is_placed_is_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    for (preset, listed) in [(Preset::Uncommitted, true), (Preset::LocalBase, false)] {
        // They are read again once the commits are.
        let (commits, held) = (hold("commits"), hold("read-comments"));
        pick(&review, cx, preset);
        review.read_with(cx, |r, _| assert!(r.cmp.preset == preset && !r.comments.placed));
        click(cx, "comment-row-1");
        release(held, cx);
        release(commits, cx);
        review.read_with(cx, |r, cx| assert_eq!((r.is_opened_here(id), r.comment_in_view(id, cx)), (listed, true)));
        if listed {
            click(cx, "comment-close-1");
        }
    }
}

/// Closed by its head, or resolved, a comment that was scrolled through is still in view.
#[gpui::test]
fn a_tall_comment_closed_is_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    for i in 0..30 {
        leave(&repo, "src/b.ts", Side::New, (1 + i, 1 + i), "and this?");
    }
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let id = leave(&repo, "src/b.ts", Side::New, (35, 35), &long_answer(40));
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let (row, open) = (format!("comment-row-{id}"), |cx: &mut VisualTestContext| {
        click(cx, &format!("comment-row-{id}"));
        let end = review.read_with(cx, |r, _| {
            let ((top, h), (_, view)) = (r.listed_at(id).unwrap(), r.list_view());
            top + h - view
        });
        assert!(end > 1000.);
        review.update(cx, |r, cx| {
            r.side_scroll.set_offset(gpui::point(px(0.), px(-end)));
            cx.notify();
        });
        cx.run_until_parked();
    });
    open(cx);
    click(cx, &format!("comment-close-{id}"));
    assert!(in_list(&review, cx, &row));
    open(cx);
    let held = hold("write");
    click(cx, &format!("comment-toggle-{id}"));
    assert!(in_list(&review, cx, &row));
    drop(held);
    cx.run_until_parked();
}

/// One of two opened comments resolved is as high as a closed one right away.
#[gpui::test]
fn a_resolved_comment_closes_at_once(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    leave(&repo, "src/b.ts", Side::New, (30, 30), "and this?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let _ = active(&ws, cx);
    click(cx, "panel-comments");
    let h = bounds(cx, "comment-row-1").unwrap().size.height;
    click(cx, "comment-row-1");
    click(cx, "comment-row-2");
    let held = hold("write");
    click(cx, "comment-toggle-1");
    assert_eq!(bounds(cx, "comment-row-1").unwrap().size.height, h);
    release(held, cx);
    assert!(!threads(&repo)[0].is_open());
}

/// With nothing to compare from the start, paths in answers lead to their files, a message gone to is
/// outlined, and resolving in the list doesn't scroll a diff that comes later.
#[gpui::test]
fn an_empty_diff_doesnt_keep_the_list_from_working(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    store(&repo).reply(id, Some("Claude"), "See `src/a.ts:12`.").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().diff.files.is_empty()));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("u");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.mentioned("src/a.ts").as_deref(), Some("src/a.ts"));
        assert!(r.shown.flash.as_ref().is_none_or(|f| f.has_begun()));
    });
    click(cx, "comment-toggle-1");
    pick(&review, cx, Preset::LocalBase);
    review.read_with(cx, |r, _| assert_eq!(r.scroll_y(), 0.));
}

/// The numbers of the commented lines are whole, however long, at any size.
#[gpui::test]
fn long_line_numbers_fit(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/b.ts", &lines(12_400, |i| format!("line {i}")));
    git(&repo.path, &["commit", "-qam", "long"]);
    leave(&repo, "src/b.ts", Side::New, (12_345, 12_346), "why?");
    drop_b(&repo);
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    for font in [11., 13., 14., 16.] {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = font));
        cx.run_until_parked();
        let (code, no) = (bounds(cx, "listed-code").unwrap(), bounds(cx, "listed-code-no-12345").unwrap());
        assert!(no.left() >= code.left() + px(2.), "{font}: {code:?} {no:?}");
    }
}

// ---- its way -----------------------------------------------------------------------------

/// A comment written with uncommitted changes shown leads to its commit if its lines were in that.
#[gpui::test]
fn a_comment_over_uncommitted_changes_leads_to_the_commit_with_its_lines(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (20, 20));
    cx.simulate_input("is this used?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert!(threads(&repo)[0].uncommitted);
    let written = short(&repo, "feature");
    drop_b(&repo);
    refresh(&review, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.comments.ways.get(&1), Some(&Some(Way::Commit(DiffSpec::merge_base("main", &written))))));
    click(cx, "comment-way-1");
    review.read_with(cx, |r, cx| assert!(r.comments.away.is_empty() && r.comment_in_view(1, cx)));
}

/// A comment of another branch isn't led to a comparison of this one, which wouldn't list it.
#[gpui::test]
fn a_comment_of_another_branch_leads_where_it_is_listed(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["checkout", "-q", "-b", "other"]);
    let text = read(&repo, "src/b.ts").replace("b30", "other");
    write(&repo, "src/b.ts", &text);
    git(&repo.path, &["commit", "-qam", "other"]);
    let commit = dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "other").unwrap().unwrap();
    let new = dv_core::comments::NewThread { branch: "other", commit: &commit, uncommitted: false, path: "src/b.ts", side: Side::New, start: 20, end: 20, text: "why?", content: text.as_bytes() };
    let id = store(&repo).add(&new).unwrap().id;
    let written = short(&repo, "other");
    drop_b(&repo);
    git(&repo.path, &["checkout", "-q", "feature"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "other"));
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.comments.ways.get(&id), Some(&Some(Way::Commit(DiffSpec::merge_base("main", &written))))));
    click(cx, "comment-way-1");
    review.read_with(cx, |r, cx| assert!(r.comments.away.is_empty() && r.comment_in_view(id, cx)));
}

/// While a branch is rebased, files of its later commits aren't on disk: they aren't deleted.
#[gpui::test]
fn a_rebase_deletes_no_files(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/new.ts", "one\ntwo\n");
    git(&repo.path, &["add", "."]);
    git(&repo.path, &["commit", "-qm", "new"]);
    let id = leave(&repo, "src/new.ts", Side::New, (2, 2), "why?");
    git(&repo.path, &["checkout", "-q", "main"]);
    write(&repo, "src/b.ts", "another\n");
    git(&repo.path, &["commit", "-qam", "in the way"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    let out = Command::new("git").arg("-C").arg(&repo.path).args(["rebase", "-q", "main"]).output().unwrap();
    assert!(!out.status.success() && !repo.path.join("src/new.ts").exists());
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(r.comments.away.contains(&id) && !r.comments.thread(id).unwrap().deleted));
}

// ---- back --------------------------------------------------------------------------------

/// Back to a commit read with the uncommitted changes in the comparison, which can't be in it any
/// more, is that commit still.
#[gpui::test]
fn back_to_a_commit_once_the_comparison_lost_its_working_tree(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/a.ts", "short\n");
    git(&repo.path, &["commit", "-qam", "shorter"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_comparison(Comparison { include_wip: true, ..Comparison::new(Preset::LocalBase) }, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    let look = review.read_with(cx, |r, _| r.look()).unwrap();
    git(&repo.path, &["checkout", "-q", "--detach"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.shown.sel == Selection::All && !r.cmp.include_wip, "{:?}", r.cmp));
    review.update(cx, |r, cx| r.look_again(look, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, nth(r, 1)));
}

/// Back to refs of which one is gone leaves the diff that is shown.
#[gpui::test]
fn back_to_a_branch_that_is_gone_stays_here(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["branch", "fix"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", "fix"), cx));
    cx.run_until_parked();
    let look = review.read_with(cx, |r, _| r.look()).unwrap();
    pick(&review, cx, Preset::LocalBase);
    review.update(cx, |r, cx| r.look_again(look.clone(), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.explicit, Some(DiffSpec::merge_base("main", "fix"))));
    pick(&review, cx, Preset::LocalBase);
    git(&repo.path, &["branch", "-q", "-D", "fix"]);
    review.update(cx, |r, cx| r.look_again(look, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.explicit.is_none() && r.shown.doc.is_some() && matches!(r.state, crate::review::LoadState::Ready)));
}

/// Back pressed again before what it went to has come goes on from there, and forward returns through
/// the same places.
#[gpui::test]
fn back_twice_while_the_first_is_read(cx: &mut TestAppContext) {
    back_twice(cx, true);
}

/// The same from refs that were picked.
#[gpui::test]
fn back_twice_to_refs_that_were_picked(cx: &mut TestAppContext) {
    back_twice(cx, false);
}

fn back_twice(cx: &mut TestAppContext, preset: bool) {
    let repo = repo();
    write(&repo, "src/long.ts", "short\n");
    git(&repo.path, &["commit", "-qam", "shorter"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    if preset {
        pick(&review, cx, Preset::LocalBase);
    }
    let jump = |cx: &mut VisualTestContext, to: &mut dyn FnMut(&mut Review, &mut gpui::Context<Review>)| {
        review.update(cx, |r, cx| {
            cx.emit(crate::review::ReviewEvent::Jump(r.look()));
            to(r, cx);
        });
        cx.run_until_parked();
    };
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.cmp.preset == Preset::Uncommitted && r.explicit.is_none(), r.shown.sel.clone()));
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    jump(cx, &mut |r, cx| r.select(nth(r, 0), cx));
    jump(cx, &mut |r, cx| r.pick_preset(Preset::Uncommitted, cx));
    focus_diff(&review, cx);
    assert_eq!(shown(cx), (true, Selection::All));
    let held = hold("diff");
    cx.simulate_keystrokes("cmd-[");
    cx.simulate_keystrokes("cmd-[");
    release(held, cx);
    assert_eq!(shown(cx), (false, nth_of(&review, cx, 1)));
    cx.simulate_keystrokes("cmd-]");
    cx.run_until_parked();
    assert_eq!(shown(cx), (false, nth_of(&review, cx, 0)));
    cx.simulate_keystrokes("cmd-]");
    cx.run_until_parked();
    assert_eq!(shown(cx), (true, Selection::All));
}

// ---- beside a file -----------------------------------------------------------------------

/// A file's tab gone to from a search, with the diff's comments beside it: the diff and the file.
pub(super) fn comments_beside_a_file(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Entity<Review>, Entity<Review>) {
    let diff = active(ws, cx);
    // Not in the diff, it is shown in its file.
    pick(&diff, cx, Preset::Uncommitted);
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("a30".into()), window, cx));
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    diff.update(cx, |r, cx| r.select_found(0, cx));
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let file = active(ws, cx);
    assert!(file != diff && file.read_with(cx, |r, cx| r.list_beside(cx).as_ref() == Some(&diff)));
    click(cx, "panel-comments");
    (diff, file)
}

/// In the list beside a file, an answer sent or put away gives the keys back to the file.
#[gpui::test]
fn the_keys_come_back_to_the_file_beside_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    drop_b(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let (_, file) = comments_beside_a_file(&ws, cx);
    click(cx, "comment-row-1");
    for end in ["cmd-enter", "escape", "draft-cancel", "draft-save", "cmd-b"] {
        click(cx, "comment-reply-1");
        cx.simulate_input("no");
        cx.run_until_parked();
        assert!(bounds(cx, "draft-field").is_some());
        if end.starts_with("draft") { click(cx, end) } else { cx.simulate_keystrokes(end) }
        cx.run_until_parked();
        assert!(cx.update(|window, cx| file.read(cx).diff_focus.is_focused(window)), "{end}");
        if end == "cmd-b" {
            assert!(!side_open(cx));
            cx.simulate_keystrokes("cmd-b");
            cx.run_until_parked();
        }
    }
    // The file's own explorer in its place.
    click(cx, "draft-field");
    cx.simulate_keystrokes("ctrl-1");
    cx.run_until_parked();
    assert!(bounds(cx, "draft-field").is_none() && cx.update(|window, cx| file.read(cx).diff_focus.is_focused(window)));
}

/// Beside a file, places in answers lead to their files also once the diff was read again.
#[gpui::test]
fn places_in_answers_beside_a_file_stay_links(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    store(&repo).reply(id, Some("Claude"), "See `src/a.ts:12`.").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let (diff, _) = comments_beside_a_file(&ws, cx);
    write(&repo, "src/long.ts", "short\n");
    refresh(&diff, cx);
    diff.read_with(cx, |r, _| {
        assert_eq!(r.shown.doc.as_ref().unwrap().diff.files.len(), 1);
        assert_eq!(r.mentioned("src/a.ts").as_deref(), Some("src/a.ts"));
    });
}

/// Back to a file changes the diff's comparison only while its list is beside the file, and to the one
/// it had when the file was left.
#[gpui::test]
fn back_to_a_file_leaves_a_diff_that_isnt_beside_it(cx: &mut TestAppContext) {
    let repo = repo();
    let first = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let (diff, file) = comments_beside_a_file(&ws, cx);
    let to_file = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| {
            let ix = w.tabs.iter().position(|t| *t == file).unwrap();
            w.activate(ix, window, cx);
        });
        cx.run_until_parked();
    };
    let preset = |cx: &mut VisualTestContext| diff.read_with(cx, |r, _| r.cmp.preset);
    click(cx, "comment-row-1");
    click(cx, "comment-way-1");
    // Another comparison beside the same file, gone from by the same way.
    pick(&diff, cx, Preset::Uncommitted);
    pick(&diff, cx, Preset::LocalBase);
    write(&repo, "src/b.ts", "other\n");
    to_file(cx);
    diff.update(cx, |r, cx| cx.emit(crate::review::ReviewEvent::Jump(r.look())));
    pick(&diff, cx, Preset::Uncommitted);
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert_eq!((active(&ws, cx) == file, preset(cx)), (true, Preset::LocalBase), "as it was when it was last left");
    // The search given up, there is no list of it beside the file.
    let ix = ws.read_with(cx, |w, _| w.tabs.iter().position(|t| *t == diff).unwrap());
    diff.update(cx, |r, cx| cx.emit(crate::review::ReviewEvent::Jump(r.look())));
    cx.run_until_parked();
    assert!(active(&ws, cx) == diff && ix < 9);
    diff.update_in(cx, |r, window, cx| r.clear_search(window, cx));
    pick(&diff, cx, Preset::Uncommitted);
    focus_diff(&diff, cx);
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert_eq!((active(&ws, cx) == file, preset(cx)), (true, Preset::Uncommitted));
    let _ = first;
}

/// The arrow brings the diff's tab in the comparison that has the comment; Back is the file, with the
/// list beside it as it was.
#[gpui::test]
fn back_from_a_diff_gone_to_beside_a_file(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let (diff, file) = comments_beside_a_file(&ws, cx);
    click(cx, "comment-row-1");
    click(cx, "comment-way-1");
    assert!(active(&ws, cx) == diff);
    diff.read_with(cx, |r, cx| assert!(r.cmp.preset == Preset::LocalBase && r.comment_in_view(1, cx)));
    focus_diff(&diff, cx);
    for _ in 0..2 {
        cx.simulate_keystrokes("cmd-[");
        cx.run_until_parked();
        assert!(active(&ws, cx) == file);
        diff.read_with(cx, |r, _| assert_eq!(r.cmp.preset, Preset::Uncommitted));
        assert!(bounds(cx, "comment-opened-1").is_some());
        cx.simulate_keystrokes("cmd-]");
        cx.run_until_parked();
        assert!(active(&ws, cx) == diff);
        diff.read_with(cx, |r, _| assert_eq!(r.cmp.preset, Preset::LocalBase));
    }
}

/// An answer in the list beside a file isn't seen once the list has gone; there, it is.
#[gpui::test]
fn answers_beside_a_file_are_seen_while_they_are_there(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    store(&repo).reply(id, Some("Claude"), "It isn't.").unwrap();
    drop_b(&repo);
    let (ws, cx) = open_active(cx, &repo.path);
    let (diff, _) = comments_beside_a_file(&ws, cx);
    click(cx, "comment-row-1");
    assert!(bounds(cx, "message-1-2").is_some());
    diff.read_with(cx, |r, _| assert!(r.shown.flash.as_ref().is_none_or(|f| f.has_begun())));
    cx.simulate_keystrokes("ctrl-1");
    cx.run_until_parked();
    assert!(bounds(cx, "message-1-2").is_none());
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&diff, cx), [id]);
    cx.simulate_keystrokes("ctrl-3");
    cx.run_until_parked();
    assert!(bounds(cx, "message-1-2").is_some());
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&diff, cx), Vec::<u32>::new());
}

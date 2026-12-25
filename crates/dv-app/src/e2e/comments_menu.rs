//! The menu of a comment in the list: what it does without going to the comment, and what takes there.

use super::comments::{leave, long_text, read, repo, store, tell, texts, threads};
use super::unseen::{open_active, unseen, wait};
use super::*;
use crate::comments::{CardId, DraftOn};
use crate::commits_view::{Panel, Selection};
use crate::unseen::SEEN_AFTER;
use dv_core::comments::Side;
use dv_core::compare::Preset;
use gpui::{Modifiers, MouseButton};

fn bounds(cx: &mut VisualTestContext, name: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

/// Opens the menu of what is drawn as `name`.
fn menu(cx: &mut VisualTestContext, name: &str) {
    let at = bounds(cx, name).unwrap_or_else(|| panic!("no {name}")).center();
    menu_at(cx, at);
}

fn menu_at(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

/// Picks an item of the menu of what is drawn as `name`: `keys` go to it.
fn pick(cx: &mut VisualTestContext, name: &str, keys: &str) {
    menu(cx, name);
    cx.simulate_keystrokes(keys);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

const TOGGLE: &str = "down";
const REPLY: &str = "down down";
const THIRD: &str = "down down down";
const DELETE: &str = "up";

fn is_open(repo: &Fixture, id: u32) -> bool {
    threads(repo).iter().find(|t| t.id == id).unwrap().is_open()
}

fn in_diff(review: &Entity<Review>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| review.read(cx).diff_focus.is_focused(window))
}

/// The comment answered in the only draft there is, which has the keys.
fn answering(review: &Entity<Review>, cx: &mut VisualTestContext) -> Option<u32> {
    cx.update(|window, cx| {
        let r = review.read(cx);
        let d = r.comments.drafts.first().filter(|_| r.comments.drafts.len() == 1)?;
        assert!(gpui::Focusable::focus_handle(d.input.read(cx), cx).is_focused(window), "typed in");
        if let DraftOn::Reply { thread, .. } = *d.on() { Some(thread) } else { None }
    })
}

/// Resolved and opened again from the list, a comment changes its section, and the diff stays as it
/// is on screen: with its card above what is shown, or below, folded or not.
#[gpui::test]
fn a_comment_is_resolved_from_the_list_without_going_to_it(cx: &mut TestAppContext) {
    let repo = repo();
    let above = leave(&repo, "src/a.ts", Side::New, (22, 22), &long_text());
    let below = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    focus_diff(&review, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/long.ts", 5)));
    let seen = |r: &Review| (r.top_row(), r.shown.layout.top(r.top_row()) - r.scroll_y());
    let at = review.read_with(cx, |r, cx| {
        assert!(!r.comment_in_view(above, cx) && !r.comment_in_view(below, cx));
        seen(r)
    });
    for id in [above, below] {
        let row = format!("comment-row-{id}");
        for now in [false, true, false] {
            pick(cx, &row, TOGGLE);
            assert_eq!(is_open(&repo, id), now);
            let resolved = bounds(cx, "comments-resolved");
            assert_eq!(resolved.is_some_and(|r| bounds(cx, &row).unwrap().top() > r.top()), !now, "in its section");
            review.read_with(cx, |r, _| {
                let card = r.comments.heights[&CardId::Thread(id)];
                assert_eq!((seen(r), r.shown.glide.is_none(), r.comments.current), (at, true, None), "{id} {now} {card}");
            });
            assert!(in_diff(&review, cx), "the keys are where they were");
        }
    }
    ws.read_with(cx, |w, _| assert!(!w.history.can(false), "nothing to go back from"));
}

/// One in view stays in view as it folds, as with its own button.
#[gpui::test]
fn a_tall_comment_in_view_resolved_from_the_list_stays_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), &long_text());
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    scroll_to(&review, cx, |r| {
        let (top, h) = r.card_top(CardId::Thread(id)).unwrap();
        assert!(h > r.viewport_height());
        top + h - 300.
    });
    pick(cx, "comment-row-1", TOGGLE);
    wait(cx, 1000);
    assert!(!is_open(&repo, id) && review.read_with(cx, |r, cx| r.comment_in_view(id, cx)));
}

/// Resolving a comment sees its answers, and Mark Seen, which is there only with new ones, leaves it
/// open.
#[gpui::test]
fn the_menu_sees_new_answers(cx: &mut TestAppContext) {
    let repo = repo();
    for no in [70, 72, 74] {
        let id = leave(&repo, "src/long.ts", Side::New, (no, no), "and this?");
        store(&repo).reply(id, Some("Claude"), "It is used.").unwrap();
    }
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    assert_eq!(unseen(&review, cx), [1, 2, 3]);
    pick(cx, "comment-row-1", TOGGLE);
    assert_eq!((unseen(&review, cx), is_open(&repo, 1)), (vec![2, 3], false));
    pick(cx, "comment-row-2", THIRD);
    assert_eq!((unseen(&review, cx), is_open(&repo, 2)), (vec![3], true));
    wait(cx, SEEN_AFTER.as_millis() as u64 + 50);
    assert_eq!(unseen(&review, cx), [3], "nothing was gone to");
    // Without new answers the third is Copy Text.
    pick(cx, "comment-row-2", THIRD);
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("and this?"));
}

/// Copy Text is of the message pointed at; beside them, of the comment.
#[gpui::test]
fn the_message_pointed_at_is_copied(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "Is `this` used?");
    store(&repo).reply(id, Some("Claude"), "**No**,\nit isn't.").unwrap();
    store(&repo).reply(id, None, "Then remove it").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let copied = |cx: &mut VisualTestContext, name: &str| {
        pick(cx, name, THIRD);
        cx.read_from_clipboard().and_then(|c| c.text()).unwrap()
    };
    click(cx, "panel-comments");
    assert_eq!(copied(cx, "comment-row-message-1-3"), "Then remove it");
    assert_eq!(copied(cx, "comment-row-number-1"), "Is `this` used?");
    click(cx, "comment-row-more-1");
    assert_eq!(copied(cx, "comment-row-message-1-2"), "**No**,\nit isn't.", "as it was written");
    assert_eq!(copied(cx, "comment-row-message-1-1"), "Is `this` used?");
    // Opened in the list, too.
    review.update(cx, |r, cx| r.pick_preset(Preset::Uncommitted, cx));
    cx.run_until_parked();
    click(cx, "comment-row-1");
    assert_eq!(copied(cx, "message-1-2"), "**No**,\nit isn't.");
    assert_eq!(copied(cx, "comment-close-1"), "Is `this` used?");
    assert!(bounds(cx, "comment-opened-1").is_some());
}

/// Reply goes to the comment, wherever it is, and the field there has the keys.
#[gpui::test]
fn a_comment_is_answered_from_the_list_where_it_is(cx: &mut TestAppContext) {
    let repo = repo();
    let far = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let done = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).resolve(done, None, None).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let at = review.read_with(cx, |r, _| r.scroll_y());
    for id in [far, done] {
        pick(cx, &format!("comment-row-{id}"), REPLY);
        assert_eq!(answering(&review, cx), Some(id));
        wait(cx, 1000);
        let diff = review.read_with(cx, |r, _| r.diff_scroll.bounds());
        assert!(diff.contains(&bounds(cx, "draft-field").unwrap().center()), "in view, in the diff");
        cx.simulate_input("said");
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
        assert_eq!(threads(&repo).iter().find(|t| t.id == id).unwrap().messages.last().unwrap().text, "said");
    }
    assert!(is_open(&repo, done), "answered, it is open again");
    // Back is where it was.
    cx.simulate_keystrokes("cmd-[ cmd-[");
    wait(cx, 1000);
    assert_eq!(review.read_with(cx, |r, _| r.scroll_y()), at);
    // From the diff of a commit without its line, in the whole comparison.
    std::fs::write(repo.path.join("src/b.ts"), "other\n").unwrap();
    git(&repo.path, &["commit", "-qam", "b"]);
    refresh(&review, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.set_panel(Panel::Comments, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.shown.sel == nth(r, 1) && !r.comments.files.contains_key(&far)));
    pick(cx, "comment-row-1", REPLY);
    assert_eq!((answering(&review, cx), review.read_with(cx, |r, _| r.shown.sel.clone())), (Some(far), Selection::All));
    cx.simulate_keystrokes("escape");
    // Not in the diff, in the list.
    review.update(cx, |r, cx| r.pick_preset(Preset::Uncommitted, cx));
    cx.run_until_parked();
    pick(cx, "comment-row-1", REPLY);
    assert_eq!(answering(&review, cx), Some(far));
    assert!(bounds(cx, "comment-opened-1").unwrap().contains(&bounds(cx, "draft-field").unwrap().center()));
}

/// With the list beside a file, the diff's tab comes to the front, and the keys go to the field there.
#[gpui::test]
fn a_comment_is_answered_from_the_list_beside_a_file(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let (diff, file) = super::elsewhere::comments_beside_a_file(&ws, cx);
    diff.update(cx, |r, cx| r.pick_preset(Preset::LocalBase, cx));
    cx.run_until_parked();
    pick(cx, "comment-row-1", TOGGLE);
    assert!(!is_open(&repo, id) && active(&ws, cx) == file, "the file stays");
    assert!(in_diff(&file, cx));
    pick(cx, "comment-row-1", REPLY);
    assert!(active(&ws, cx) == diff);
    assert_eq!(answering(&diff, cx), Some(id));
}

/// An answer being written comes before the comment is resolved, as in its card; one with nothing in
/// it goes.
#[gpui::test]
fn a_comment_being_answered_isnt_resolved_from_the_list(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    pick(cx, "comment-row-1", REPLY);
    cx.simulate_input("half an answer");
    // Its first item that can be picked is Reply.
    pick(cx, "comment-row-1", TOGGLE);
    assert!(is_open(&repo, id));
    assert_eq!((texts(&review, cx), answering(&review, cx)), (vec!["half an answer".to_owned()], Some(id)));
    click(cx, "draft-cancel");
    pick(cx, "comment-row-1", REPLY);
    pick(cx, "comment-row-1", TOGGLE);
    assert!(!is_open(&repo, id) && texts(&review, cx).is_empty() && in_diff(&review, cx));
}

/// Resolved by an agent while the menu is there, it stays so, and nothing is said to have failed.
#[gpui::test]
fn a_menu_left_open_does_only_what_it_says(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    menu(cx, "comment-row-1");
    store(&repo).resolve(id, Some("Claude"), Some("Done.")).unwrap();
    tell(&ws, cx, &repo);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].resolved.as_ref().unwrap().agent.as_deref(), Some("Claude"));
    // Deleted meanwhile, there is nothing to do.
    for keys in [TOGGLE, REPLY, DELETE] {
        let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
        tell(&ws, cx, &repo);
        menu(cx, &format!("comment-row-{id}"));
        store(&repo).delete(id, 1).unwrap();
        tell(&ws, cx, &repo);
        cx.simulate_keystrokes(keys);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert!(r.notice.is_none() && r.comments.drafts.is_empty(), "{keys}: {:?}", r.notice));
    }
}

/// Delete asks on the comment's card, where its age is, and nothing moves; a press anywhere else is a
/// no. Its answers go with it.
#[gpui::test]
fn a_comment_deleted_from_the_list_is_asked_about_first(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    store(&repo).reply(id, Some("Claude"), "It isn't.").unwrap();
    let other = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let there = |cx: &mut VisualTestContext| ["comment-row-1", "comment-row-2", "comment-row-message-1-1", "comment-row-number-1"].map(|n| bounds(cx, n).unwrap());
    let before = there(cx);
    pick(cx, "comment-row-1", DELETE);
    let row = bounds(cx, "comment-row-1").unwrap();
    let asks = bounds(cx, "comment-delete-now-1").expect("asked");
    assert!(row.contains(&asks.origin) && row.contains(&asks.bottom_right()));
    assert!(["comment-row-time-1", "comment-row-unseen-1"].iter().all(|n| bounds(cx, n).is_none()), "which one it is has the room");
    assert_eq!(there(cx), before);
    assert_eq!(threads(&repo).len(), 2);
    click(cx, "comments-open");
    click(cx, "comments-open");
    assert!(bounds(cx, "comment-delete-now-1").is_none() && bounds(cx, "comment-row-time-1").is_some());
    pick(cx, "comment-row-1", DELETE);
    click(cx, "comment-delete-now-1");
    assert_eq!(threads(&repo).iter().map(|t| t.id).collect::<Vec<_>>(), [other]);
    assert!(bounds(cx, "comment-row-1").is_none());
    review.read_with(cx, |r, _| assert!(r.comments.current.is_none() && r.notice.is_none(), "it wasn't gone to"));
    // One opened in the list.
    review.update(cx, |r, cx| r.pick_preset(Preset::Uncommitted, cx));
    cx.run_until_parked();
    click(cx, "comment-row-2");
    pick(cx, "comment-close-2", DELETE);
    assert!(bounds(cx, "comment-opened-2").is_some());
    click(cx, "comment-delete-now-2");
    assert!(threads(&repo).is_empty() && bounds(cx, "comment-opened-2").is_none());
}

/// Between the comments there is no menu, and a field in one has its own.
#[gpui::test]
fn the_menu_is_only_on_comments(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    menu(cx, "comment-row-1");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    focus_diff(&review, cx);
    pick(cx, "comments-open", TOGGLE);
    assert!(is_open(&repo, id) && in_diff(&review, cx));
    let under = bounds(cx, "comment-row-1").unwrap().bottom_left() + gpui::point(px(40.), px(3.));
    menu_at(cx, under);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(is_open(&repo, id) && in_diff(&review, cx), "beside a card, over none");
    // Opened in the list, and in the diff.
    for preset in [Preset::Uncommitted, Preset::LocalBase] {
        review.update(cx, |r, cx| r.pick_preset(preset, cx));
        cx.run_until_parked();
        pick(cx, "comment-row-1", REPLY);
        wait(cx, 1000);
        menu(cx, "draft-field");
        assert_eq!(answering(&review, cx), Some(id), "the keys stay in it, no menu of ours has them");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

/// The editor opens at the comment's line: on the old side, at what is there now.
#[gpui::test]
fn a_commented_file_opens_in_the_editor_at_its_line(cx: &mut TestAppContext) {
    let repo = repo();
    let new = leave(&repo, "src/a.ts", Side::New, (22, 24), "why?");
    let old = leave(&repo, "src/old.ts", Side::Old, (15, 16), "why not?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let line = |cx: &mut VisualTestContext, id: u32| review.read_with(cx, |r, _| r.commented_line(id));
    let [a, o] = review.read_with(cx, |r, _| ["src/a.ts", "src/old.ts"].map(|p| file_index(r, p)));
    assert_eq!((line(cx, new), line(cx, old)), (Some((a, 22)), Some((o, 14))));
    let out = repo.path.join(".git/edited");
    let script = repo.path.join(".git/editor.sh");
    std::fs::write(&script, format!("echo \"$1\" > '{}'\n", out.display())).unwrap();
    cx.update(|_, cx| crate::settings::update(cx, |s| s.editor = Some(format!("sh {} {{file}}:{{line}}", script.display()))));
    click(cx, "panel-comments");
    pick(cx, "comment-row-1", "down down down down");
    let edited = std::iter::repeat_with(|| std::fs::read_to_string(&out).unwrap_or_default()).take(500).find(|said| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        said.ends_with('\n')
    });
    assert!(edited.expect("the editor ran").trim_end().ends_with("src/a.ts:22"));
    // One done with whose commit is in the base by now is among the resolved, and as good.
    git(&repo.path, &["commit", "-q", "--allow-empty", "-m", "next"]);
    git(&repo.path, &["checkout", "-q", "main"]);
    git(&repo.path, &["merge", "-q", "--ff-only", "feature"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    std::fs::write(repo.path.join("src/a.ts"), read(&repo, "src/a.ts") + "more\n").unwrap();
    git(&repo.path, &["commit", "-qam", "more"]);
    store(&repo).resolve(new, None, None).unwrap();
    refresh(&review, cx);
    tell(&ws, cx, &repo);
    review.read_with(cx, |r, _| assert_eq!((r.comments.thread(new).unwrap().past, r.comments.files.contains_key(&new)), (true, false)));
    assert_eq!(line(cx, new), Some((0, 22)));
    // A commit's lines needn't be those on disk.
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), file_index(r, "src/a.ts")), (nth(r, 0), 0)));
    assert_eq!(line(cx, new), None);
}

/// The menu is of what is right-clicked, never of what was before: the folders pinned over the tree
/// have their own, and a comment's card in the diff, which has buttons for it all, has none.
#[gpui::test]
fn a_menu_is_never_of_what_was_right_clicked_before(cx: &mut TestAppContext) {
    let repo = repo();
    let [one, two] = ["src/a.ts", "src/b.ts"].map(|p| leave(&repo, p, Side::New, (22, 22), "why?"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let escape = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    };
    menu(cx, "comment-row-1");
    escape(cx);
    scroll_to(&review, cx, |r| r.card_top(CardId::Thread(two)).unwrap().0 - 200.);
    pick(cx, "comment-2", TOGGLE);
    assert!(is_open(&repo, one) && is_open(&repo, two));
}

/// Asked for where the top of the card is out of view, the button there is brought into it.
#[gpui::test]
fn the_question_to_delete_a_comment_is_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    for no in 1..=9 {
        let id = leave(&repo, "src/long.ts", Side::New, (no * 8, no * 8), "and this?");
        for _ in 0..6 {
            store(&repo).reply(id, Some("Claude"), "It is used.").unwrap();
        }
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-more-9");
    let scroll = |cx: &mut VisualTestContext, y: f32| {
        review.update(cx, |r, cx| {
            r.side_scroll.set_offset(gpui::point(px(0.), px(-y)));
            cx.notify();
        });
        cx.run_until_parked();
        review.read_with(cx, |r, _| r.side_scroll.bounds())
    };
    let list = scroll(cx, 100.);
    assert!(bounds(cx, "comment-row-9").unwrap().top() < list.top());
    pick(cx, "comment-row-message-9-7", DELETE);
    let asks = bounds(cx, "comment-delete-now-9").expect("asked");
    assert!(list.contains(&asks.origin) && list.contains(&asks.bottom_right()), "{asks:?} {list:?}");
    // One whose top is in view moves nothing.
    let at = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.side_scroll.offset().y);
    cx.simulate_keystrokes("escape");
    let before = at(cx);
    pick(cx, "comment-row-8", DELETE);
    assert!(bounds(cx, "comment-delete-now-8").is_some() && at(cx) == before);
}

/// The question isn't there any more once its card was out of view, whatever took it there: a press
/// elsewhere isn't heard by it then.
#[gpui::test]
fn the_question_to_delete_a_comment_doesnt_wait(cx: &mut TestAppContext) {
    let repo = repo();
    for no in 1..=30 {
        leave(&repo, "src/long.ts", Side::New, (no * 2, no * 2), "and this?");
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let scroll = |cx: &mut VisualTestContext, y: f32| {
        review.update(cx, |r, cx| {
            r.side_scroll.set_offset(gpui::point(px(0.), px(-y)));
            cx.notify();
        });
        cx.run_until_parked();
    };
    for (away, back) in [("ctrl-1", "ctrl-3"), ("cmd-b", "cmd-b"), ("scroll", "scroll")] {
        pick(cx, "comment-row-30", DELETE);
        assert!(bounds(cx, "comment-delete-now-30").is_some(), "{away}");
        for (go, y) in [(away, 1200.), (back, 0.)] {
            if go == "scroll" { scroll(cx, y) } else { cx.simulate_keystrokes(go) }
            cx.run_until_parked();
        }
        assert!(bounds(cx, "comment-row-30").is_some() && bounds(cx, "comment-delete-now-30").is_none(), "{away}");
    }
    assert_eq!(threads(&repo).len(), 30);
}

/// Deleted with an empty answer to it open, which had the keys, they are the diff's again.
#[gpui::test]
fn the_keys_arent_lost_with_a_comment_that_was_to_be_answered(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    pick(cx, "comment-row-1", REPLY);
    assert_eq!(answering(&review, cx), Some(1));
    pick(cx, "comment-row-1", DELETE);
    click(cx, "comment-delete-now-1");
    assert!(threads(&repo).is_empty() && review.read_with(cx, |r, _| r.comments.drafts.is_empty()));
    assert!(in_diff(&review, cx));
}

/// Answered from the list before it is known where it is, it is answered once that is.
#[gpui::test]
fn a_comment_is_answered_before_it_is_placed(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    for preset in [Preset::Uncommitted, Preset::LocalBase] {
        let (commits, held) = (hold("commits"), hold("read-comments"));
        review.update(cx, |r, cx| r.pick_preset(preset, cx));
        cx.run_until_parked();
        assert!(!review.read_with(cx, |r, _| r.comments.placed));
        pick(cx, "comment-row-1", REPLY);
        release(held, cx);
        release(commits, cx);
        assert_eq!(answering(&review, cx), Some(id), "{preset:?}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        if preset == Preset::Uncommitted {
            click(cx, "comment-close-1");
        }
    }
    // Deleted meanwhile, there is nothing to answer.
    let (commits, held) = (hold("commits"), hold("read-comments"));
    review.update(cx, |r, cx| r.pick_preset(Preset::Uncommitted, cx));
    cx.run_until_parked();
    pick(cx, "comment-row-1", REPLY);
    store(&repo).delete(id, 1).unwrap();
    release(held, cx);
    release(commits, cx);
    tell(&ws, cx, &repo);
    review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty() && r.comments.answer_going.is_none()));
}

/// An answer that comes while the menu is there isn't one that was seen.
#[gpui::test]
fn an_answer_that_comes_behind_the_menu_stays_new(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/long.ts", Side::New, (70, 70), "and this?");
    store(&repo).reply(id, Some("Claude"), "It is used.").unwrap();
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    for (keys, open) in [(THIRD, true), (TOGGLE, false)] {
        menu(cx, "comment-row-1");
        store(&repo).reply(id, Some("Claude"), "But it can't stay.").unwrap();
        tell(&ws, cx, &repo);
        cx.simulate_keystrokes(keys);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!((unseen(&review, cx), is_open(&repo, id)), (vec![id], open), "{keys}");
    }
}

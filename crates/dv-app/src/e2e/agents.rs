//! Comments that agents begin, among the user's own.

use super::comments::{leave, repo, store, tell, threads};
use super::unseen::{open_active, unseen, wait};
use super::*;
use crate::commits_view::Panel;
use crate::unseen::SEEN_AFTER;
use dv_core::Repo;
use dv_core::comments::{NewThread, Side};

const SAID: &str = "The added lines are never read again, so all of this could go, and with it the import at the top of the file that is only here for them, which nothing else in it needs";

/// A comment that `agent` left on the branch's `path`.
fn said(repo: &Fixture, agent: &str, path: &str, (start, end): (u32, u32), text: &str) -> u32 {
    let git = Repo::new(&repo.path);
    let content = git.read_file(Some("feature"), path).unwrap().unwrap();
    let commit = dv_core::repo::resolve(&git, "feature").unwrap().unwrap();
    let new = NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side: Side::New, start, end, text, content: &content };
    store(repo).add_by(&new, agent).unwrap().id
}

fn bounds(cx: &mut VisualTestContext, name: String) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(name.into_boxed_str()))
}

/// It comes into the open window, new until it was on screen, and is counted as the others are.
#[gpui::test]
fn an_agents_comment_is_new_until_it_is_seen(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/b.ts", Side::New, (20, 20), "is this used?");
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    let id = said(&repo, "Codex", "src/long.ts", (70, 71), SAID);
    tell(&ws, cx, &repo);
    assert_eq!(unseen(&review, cx), [id]);
    review.read_with(cx, |r, _| assert_eq!((r.comments.open_count(), r.comments.open_in.len()), (2, 2)));
    wait(cx, SEEN_AFTER.as_millis() as u64 * 2);
    assert_eq!(unseen(&review, cx), [id], "its lines aren't on screen");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("u");
    cx.run_until_parked();
    assert!(bounds(cx, format!("unseen-{id}-1")).is_some());
    wait(cx, SEEN_AFTER.as_millis() as u64 * 2);
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
}

/// Who began a comment shows in the list and on its folded card: an agent's picture, or none for the
/// user's. Its text has the rows it takes beside that.
#[gpui::test]
fn an_agents_comment_has_its_picture(cx: &mut TestAppContext) {
    let repo = repo();
    let own = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let theirs = said(&repo, "Codex", "src/a.ts", (25, 25), SAID);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update_in(cx, |r, window, cx| {
        r.panel = Panel::Comments;
        for id in [own, theirs] {
            r.toggle_comment(id, window, cx);
        }
    });
    cx.run_until_parked();
    for at in ["comment-row-agent", "folded-agent"] {
        assert!(bounds(cx, format!("{at}-{own}")).is_none() && bounds(cx, format!("{at}-{theirs}")).is_some(), "{at}");
    }
    let (row, picture) = (bounds(cx, format!("comment-row-message-{theirs}-1")).unwrap(), bounds(cx, format!("comment-row-agent-{theirs}")).unwrap());
    assert!(row.contains(&picture.origin) && f32::from(row.size.height) > 1.5 * f32::from(picture.size.height), "on the first of its two rows");
    store(&repo).resolve(theirs, Some("Codex"), None).unwrap();
    tell(&ws, cx, &repo);
    assert!(bounds(cx, format!("folded-agent-{theirs}")).is_none(), "resolved, it has its check");
}

/// The user can be rid of what an agent began, but not write in its name; its answers stay.
#[gpui::test]
fn an_agents_comment_can_be_deleted(cx: &mut TestAppContext) {
    let repo = repo();
    let one = said(&repo, "Codex", "src/a.ts", (22, 22), "Unused");
    store(&repo).reply(one, Some("Claude"), "It is").unwrap();
    let two = said(&repo, "Codex", "src/a.ts", (25, 25), "Unused too");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let over = |cx: &mut VisualTestContext, message: u32| {
        let at = bounds(cx, format!("message-{one}-{message}")).unwrap();
        cx.simulate_mouse_move(at.origin + gpui::point(px(60.), px(16.)), None, gpui::Modifiers::default());
        cx.run_until_parked();
    };
    over(cx, 2);
    assert!(bounds(cx, format!("message-delete-{one}-2")).is_none(), "an answer stays");
    over(cx, 1);
    assert!(bounds(cx, format!("message-edit-{one}-1")).is_none());
    for name in ["message-delete", "message-delete-now"] {
        click(cx, Box::leak(format!("{name}-{one}-1").into_boxed_str()));
        cx.run_until_parked();
    }
    assert_eq!(threads(&repo).iter().map(|t| t.id).collect::<Vec<_>>(), [two]);
    click(cx, "panel-comments");
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| r.ask_to_delete(two, window, cx));
    cx.run_until_parked();
    click(cx, Box::leak(format!("comment-delete-now-{two}").into_boxed_str()));
    cx.run_until_parked();
    assert!(threads(&repo).is_empty() && review.read_with(cx, |r, _| r.notice.is_none()));
}

/// Resolved on its card or by key, a comment isn't new any more, though it wasn't on screen for a moment.
#[gpui::test]
fn a_comment_resolved_is_seen(cx: &mut TestAppContext) {
    let repo = repo();
    let ids = [said(&repo, "Codex", "src/a.ts", (22, 22), "Unused"), said(&repo, "Codex", "src/a.ts", (25, 25), "Unused too")];
    let (ws, cx) = open_active(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(unseen(&review, cx), ids);
    click(cx, Box::leak(format!("comment-toggle-{}", ids[0]).into_boxed_str()));
    cx.run_until_parked();
    assert_eq!(unseen(&review, cx), [ids[1]]);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("u shift-c");
    cx.run_until_parked();
    assert_eq!(unseen(&review, cx), Vec::<u32>::new());
    assert!(threads(&repo).iter().all(|t| !t.is_open()));
}

/// A listed comment has the rows its text takes as it is drawn, with a picture before it or without.
#[gpui::test]
fn a_listed_comment_has_the_rows_it_takes(cx: &mut TestAppContext) {
    let repo = repo();
    let texts: Vec<String> = (24..60).map(|n| "x".repeat(4) + &" x".repeat(n / 2)).collect();
    let mut left = Vec::new();
    for text in &texts {
        left.push((leave(&repo, "src/long.ts", Side::New, (1, 1), text), text, false));
        left.push((said(&repo, "Codex", "src/long.ts", (1, 1), text), text, true));
    }
    let (_, cx) = open(cx, &repo.path);
    cx.simulate_resize(gpui::size(px(1440.), px(9000.)));
    click(cx, "panel-comments");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (mut one, mut two) = (0, 0);
    for (id, text, theirs) in left {
        let row = bounds(cx, format!("comment-row-message-{id}-1")).unwrap_or_else(|| panic!("no {id}"));
        let h = f32::from(row.size.height);
        let drawn = cx.update(|window, cx| {
            let w = crate::comments_panel::text_width(cx) - if theirs { crate::theme::ux(16.) + 6. } else { 0. };
            let run = gpui::TextRun { len: text.len(), font: gpui::font(crate::theme::ui_font()), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            crate::comment_cards::text_rows(text.clone().into(), &[run], w, crate::theme::tx(crate::theme::TEXT), window).min(2)
        });
        assert_eq!((h / crate::theme::ux(18.)).round() as usize, drawn, "{} chars, an agent's: {theirs}", text.len());
        if drawn == 1 { one += 1 } else { two += 1 }
    }
    assert!(one > 4 && two > 4, "{one} and {two}");
}

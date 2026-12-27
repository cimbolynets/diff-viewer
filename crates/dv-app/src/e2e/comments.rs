//! Review comments: written in the diff, answered from outside, kept in place.

use super::*;
use crate::comments::{CardId, DraftOn};
use crate::commits_view::{Panel, Selection};
use crate::selection::{SelSide, TextPos, TextSelection};
use dv_core::Repo;
use dv_core::comments::{NewThread, Side, Store, Thread};
use dv_core::follow::Place;

/// `a.ts` (60 lines, 20–29 added on the branch), `b.ts` (a line changed), `old.ts` (removed
/// lines only).
pub(super) fn repo() -> Fixture {
    let a = |added: bool| lines(60, |i| format!("a{i}")).split_inclusive('\n').enumerate().fold(String::new(), |mut s, (i, l)| {
        if i == 19 && added {
            s += &lines(10, |k| format!("new{k}"));
        }
        s + l
    });
    Fixture::new(&[
        ("src/a.ts", a(false), a(true)),
        ("src/b.ts", lines(40, |i| format!("b{i}")), lines(40, |i| if i == 20 { "changed".into() } else { format!("b{i}") })),
        ("src/long.ts", String::new(), lines(80, |i| format!("l{i}"))),
        ("src/old.ts", lines(30, |i| format!("o{i}")), lines(30, |i| format!("o{i}")).replace("o14\no15\no16\n", "")),
    ])
}

pub(super) fn store(repo: &Fixture) -> Store {
    Store::open(&repo.path.join(".git/dv-state"), &Repo::new(&repo.path)).unwrap()
}

pub(super) fn threads(repo: &Fixture) -> Vec<Thread> {
    store(repo).threads().unwrap()
}

/// A comment left earlier on `path`, as it is in the branch.
pub(super) fn leave(repo: &Fixture, path: &str, side: Side, (start, end): (u32, u32), text: &str) -> u32 {
    let git = Repo::new(&repo.path);
    let rev = if side == Side::New { "feature" } else { "main" };
    let content = git.read_file(Some(rev), path).unwrap().unwrap();
    let commit = dv_core::repo::resolve(&git, "feature").unwrap().unwrap();
    store(repo).add(&NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side, start, end, text, content: &content }).unwrap().id
}

pub(super) fn write(repo: &Fixture, path: &str, text: &str) {
    std::fs::write(repo.path.join(path), text).unwrap();
}

pub(super) fn read(repo: &Fixture, path: &str) -> String {
    std::fs::read_to_string(repo.path.join(path)).unwrap()
}

/// What `dv reply` and `dv resolve` do after writing.
pub(super) fn tell(ws: &Entity<Workspace>, cx: &mut VisualTestContext, repo: &Fixture) {
    let repository = store(repo).repository().to_owned();
    ws.update(cx, |w, cx| w.comments_changed(&repository, cx));
    cx.run_until_parked();
}

/// Clicks what shows only while the pointer is on it.
fn click_hidden(cx: &mut VisualTestContext, over: &str, name: &str) {
    let bounds = |cx: &mut VisualTestContext, s: &str| cx.debug_bounds(Box::leak(s.to_owned().into_boxed_str()));
    let hover = |cx: &mut VisualTestContext, at| {
        cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
        cx.run_until_parked();
    };
    let at = bounds(cx, over).unwrap_or_else(|| panic!("no {over}"));
    hover(cx, at.origin + gpui::point(px(30.), px(16.)));
    let at = bounds(cx, name).unwrap_or_else(|| panic!("no {name} with the pointer on {over}"));
    hover(cx, at.center());
    click(cx, name);
}

/// Opens the composer on lines `from..=to` of `path`, shown on `side`.
pub(super) fn comment_on(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str, side: Side, (from, to): (u32, u32)) {
    cx.update(|window, cx| {
        review.update(cx, |r, cx| {
            let f = file_index(r, path);
            r.comment_on(f, side, from, to, window, cx)
        })
    });
    cx.run_until_parked();
}

/// The row a comment's card is under.
fn under(r: &Review, card: CardId) -> Option<usize> {
    r.comments.slots.iter().find(|s| s.cards.contains(&card)).map(|s| s.row as usize)
}

/// What the first line on screen says.
fn top_line(r: &Review) -> String {
    let doc = r.shown.doc.as_ref().unwrap();
    doc.row_text(&doc.rows[r.top_row()]).to_string()
}

#[gpui::test]
fn the_plus_opens_a_composer_and_its_text_is_kept_as_a_comment(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let row = review.read_with(cx, |r, _| row_of(r, "src/a.ts", 22));
    let below = review.read_with(cx, |r, _| r.shown.layout.top(row + 1));
    assert!(cx.debug_bounds(format!("plus-{row}").leak()).is_none(), "only on the line pointed at");
    point_at_row(&review, cx, row);
    click(cx, &format!("plus-{row}"));
    assert!(cx.debug_bounds("composer").is_some());
    // Letters the diff has keys for are text here.
    cx.simulate_input("just n c j");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("two");
    assert!(threads(&repo).is_empty(), "nothing is kept until it is saved");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();

    let t = threads(&repo).remove(0);
    assert_eq!((t.path.as_str(), t.side, t.start, t.end, t.branch.as_str()), ("src/a.ts", Side::New, 22, 22, "feature"));
    assert_eq!(t.messages[0].text, "just n c j\ntwo");
    assert_eq!(store(&repo).saved(&t).unwrap(), read(&repo, "src/a.ts"));
    assert!(cx.debug_bounds("composer").is_none());
    let card = cx.debug_bounds("comment-1").expect("its card");
    review.read_with(cx, |r, _| {
        assert_eq!(under(r, CardId::Thread(1)), Some(row));
        assert!(r.shown.layout.top(row + 1) > below + f32::from(card.size.height), "the lines below made room");
        assert_eq!(r.comments.open_count(), 1);
        assert_eq!(r.comments.open_in.get(&file_index(r, "src/a.ts")), Some(&1));
    });
    cx.update(|window, cx| assert!(review.read(cx).diff_focus.is_focused(window), "the keys are the diff's again"));
}

#[gpui::test]
fn c_comments_on_the_selected_lines(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let select = |cx: &mut VisualTestContext, from: (usize, u32), to: (usize, u32), side: SelSide| {
        cx.update(|window, cx| {
            review.update(cx, |r, cx| {
                let pos = |(row, offset): (usize, u32)| TextPos { row: row as u32, offset };
                r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), pos(from), pos(to), side));
                window.focus(&r.diff_focus, cx);
            })
        });
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        review.read_with(cx, |r, _| match r.comments.drafts.last().expect("a composer").on() {
            DraftOn::New(on) => (on.at.path.clone(), on.side, on.at.place.unwrap()),
            other => panic!("{other:?}"),
        })
    };
    let at = |start, end| Place::Lines { start, end, changed: false };
    let (a22, a25) = review.read_with(cx, |r, _| (row_of(r, "src/a.ts", 22), row_of(r, "src/a.ts", 25)));
    // To the start of line 25: not that line. Backwards is the same.
    assert_eq!(select(cx, (a22, 1), (a25, 0), SelSide::Unified), ("src/a.ts".into(), Side::New, at(22, 24)));
    assert_eq!(select(cx, (a25, 2), (a22, 1), SelSide::Unified), ("src/a.ts".into(), Side::New, at(22, 25)));
    review.read_with(cx, |r, _| {
        assert!((a22..=a25).all(|row| r.comments.is_covered(row, Side::New)), "the lines are marked");
        assert!(!r.comments.is_covered(a22 - 1, Side::New));
        assert_eq!(r.comments.drafts.len(), 1, "the empty one before is gone");
    });
    // Only removed lines: the old side. With the changed line after them: the new one.
    let (minus, plus) = review.read_with(cx, |r, _| {
        let plus = row_of(r, "src/b.ts", 20);
        (plus - 1, plus)
    });
    assert_eq!(select(cx, (minus, 0), (minus, 3), SelSide::Unified), ("src/b.ts".into(), Side::Old, at(20, 20)));
    assert_eq!(select(cx, (minus, 0), (plus, 3), SelSide::Unified), ("src/b.ts".into(), Side::New, at(20, 20)));
    // In split view, the side selected.
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.run_until_parked();
    let row = review.read_with(cx, |r, _| row_of(r, "src/b.ts", 21));
    assert_eq!(select(cx, (row, 0), (row, 2), SelSide::Old), ("src/b.ts".into(), Side::Old, at(21, 21)));
    // Without a selection or the pointer on a line there is nothing to comment on.
    cx.simulate_keystrokes("escape");
    review.update(cx, |r, _| r.comments.drafts.clear());
    cx.update(|window, cx| review.update(cx, |r, cx| window.focus(&r.diff_focus, cx)));
    cx.simulate_mouse_move(gpui::point(px(5.), px(5.)), None, gpui::Modifiers::default());
    cx.simulate_keystrokes("c");
    review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty()));
}

#[gpui::test]
fn text_put_away_is_back_in_its_tab_opened_again(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    comment_on(&active(&ws, cx), cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("note before closing");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("cmd-w cmd-shift-t");
    cx.run_until_parked();
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), ["note before closing"]);
}

/// A comment being written when its tab is closed is back in the tab opened again.
#[gpui::test]
fn text_being_written_is_back_in_its_tab_opened_again(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    comment_on(&active(&ws, cx), cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("my unfinished text");
    cx.simulate_keystrokes("cmd-w cmd-shift-t");
    cx.run_until_parked();
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), ["my unfinished text"]);
}

/// Text closed with Esc before its file was read, then its tab: once the file is read, the text
/// goes with its line, wherever that is by then.
#[gpui::test]
fn text_kept_before_its_file_was_read_goes_with_its_line(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let held = hold("comment");
    comment_on(&active(&ws, cx), cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("about line 22");
    cx.simulate_keystrokes("escape cmd-w");
    cx.run_until_parked();
    release(held, cx);
    let path = repo.path.join("src/a.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("inserted\n{text}")).unwrap();
    cx.simulate_keystrokes("cmd-shift-t");
    cx.run_until_parked();
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), [""]);
    cx.simulate_keystrokes("escape");
    comment_on(&review, cx, "src/a.ts", Side::New, (23, 23));
    assert_eq!(texts(&review, cx), ["about line 22"]);
}

/// A comment saved after its tab was closed is read in the other tabs.
#[gpui::test]
fn a_comment_saved_after_its_tab_closed_is_shown_in_the_others(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(first.read(cx).tab_spec(cx), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    comment_on(&second, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("from the second");
    let held = hold("write");
    cx.simulate_keystrokes("cmd-enter");
    drop(second);
    cx.simulate_keystrokes("cmd-w");
    cx.run_until_parked();
    release(held, cx);
    assert_eq!(threads(&repo).len(), 1);
    first.update(cx, |r, cx| r.settle(cx));
    cx.run_until_parked();
    first.read_with(cx, |r, _| assert_eq!(r.comments.shown.len(), 1));
}

/// Esc while a comment is being sent leaves it to be saved: its text isn't kept to be sent again.
#[gpui::test]
fn a_comment_being_sent_is_saved_once(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("one send");
    let held = hold("write");
    cx.simulate_keystrokes("cmd-enter");
    // Back in it, Esc, and in it again while it is saved.
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_keystrokes("escape");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    release(held, cx);
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo).len(), 1);
    assert_eq!(texts(&review, cx), [""; 0], "nothing left to send");
}

/// What is sent is what was typed: one on its way can't be typed on until it is saved (or
/// couldn't be), so nothing typed meanwhile is lost with its tab.
#[gpui::test]
fn a_comment_being_sent_cant_be_typed_on(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("one");
    let held = hold("write");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input(" and two");
    assert_eq!(texts(&review, cx), ["one"]);
    release(held, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "one");
    assert_eq!(texts(&review, cx), [""; 0]);
}

/// Uncommitted lines read after another branch was checked out, the repository not read again
/// yet (it is, once they are): they aren't commented on as the branch's they aren't of; once it
/// is read, as theirs.
#[gpui::test]
fn another_branchs_working_tree_isnt_commented_on_as_this_ones(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    git(&repo.path, &["checkout", "-q", "main"]);
    std::fs::write(repo.path.join("other.ts"), "on main\n").unwrap();
    let held = hold("info");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("main", false), cx));
    cx.run_until_parked();
    let write = |cx: &mut VisualTestContext| {
        comment_on(&review, cx, "other.ts", Side::New, (1, 1));
        cx.simulate_input("about other");
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
        threads(&repo).into_iter().map(|t| (t.path, t.branch, t.uncommitted)).collect::<Vec<_>>()
    };
    assert_eq!(write(cx), []);
    release(held, cx);
    assert_eq!(write(cx), [("other.ts".to_owned(), "main".to_owned(), true)]);
}

/// A comment on line 2, closed with Esc (or its tab closed) before its file was read, then a
/// line comes above it.
fn closed_before_read(cx: &mut TestAppContext, close_tab: bool) -> (Fixture, Entity<Review>, VisualTestContext) {
    let repo = Fixture::new(&[("a.ts", "zero\n".into(), "zero\nfirst\n".into())]);
    let (ws, mut cx) = open(cx, &repo.path);
    let cx = &mut cx;
    let held = hold("capture");
    comment_on(&active(&ws, cx), cx, "a.ts", Side::New, (2, 2));
    cx.simulate_input("about first");
    cx.simulate_keystrokes(if close_tab { "cmd-w" } else { "escape" });
    cx.run_until_parked();
    write(&repo, "a.ts", "zero\ninserted\nfirst\n");
    git(&repo.path, &["commit", "-q", "-am", "moved"]);
    if close_tab {
        cx.simulate_keystrokes("cmd-shift-t");
        cx.run_until_parked();
    } else {
        refresh(&active(&ws, cx), cx);
    }
    release(held, cx);
    let review = active(&ws, cx);
    (repo, review, cx.clone())
}

/// Its text is back where that line went, not on the line that came in its place.
#[gpui::test]
fn text_closed_before_its_file_was_read_follows_its_line(cx: &mut TestAppContext) {
    for close_tab in [false, true] {
        let (_repo, review, mut cx) = closed_before_read(cx, close_tab);
        let cx = &mut cx;
        comment_on(&review, cx, "a.ts", Side::New, (2, 2));
        assert_eq!(texts(&review, cx), [""], "closed: {close_tab}");
        cx.simulate_keystrokes("escape");
        comment_on(&review, cx, "a.ts", Side::New, (3, 3));
        assert_eq!(texts(&review, cx), ["about first"], "closed: {close_tab}");
    }
}

#[gpui::test]
fn escape_keeps_the_text_and_cancel_drops_it(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let text = |cx: &mut VisualTestContext| review.read_with(cx, |r, cx| r.comments.drafts.iter().map(|d| d.input.read(cx).value().to_string()).collect::<Vec<_>>());
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("half a thought");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(text(cx), [""; 0]);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(text(cx), ["half a thought"], "the same line has it again");
    // Another line: a composer of its own, the first stays.
    comment_on(&review, cx, "src/a.ts", Side::New, (24, 24));
    assert_eq!(text(cx), ["half a thought", ""]);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(text(cx).len(), 2, "the same line doesn't get a second one");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    click(cx, "draft-cancel");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(text(cx), [""], "cancelled text is gone");
    // Nothing but spaces isn't saved.
    cx.simulate_input("  ");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert!(threads(&repo).is_empty());
}

#[gpui::test]
fn an_unfinished_comment_moves_with_its_line(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 23));
    cx.simulate_input("not done");
    // The agent adds two lines above meanwhile.
    write(&repo, "src/a.ts", &read(&repo, "src/a.ts").replace("new1\n", "up1\nup2\nnew1\n"));
    ws.update(cx, |w, cx| w.refresh_tabs(cx));
    cx.run_until_parked();
    review.read_with(cx, |r, cx| {
        let d = &r.comments.drafts[0];
        assert_eq!(d.input.read(cx).value(), "not done");
        assert_eq!(under(r, CardId::Draft(d.id)), Some(row_of(r, "src/a.ts", 25)));
    });
    cx.simulate_input(" yet");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].messages[0].text, "not done yet", "typing went on in it");
    review.read_with(cx, |r, _| {
        assert_eq!(under(r, CardId::Thread(1)), Some(row_of(r, "src/a.ts", 25)));
        assert!(r.comments.thread(1).unwrap().at.unchanged());
    });
}

#[gpui::test]
fn a_comment_the_agent_resolved_folds_under_the_changed_line(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "wrong value");
    leave(&repo, "src/b.ts", Side::New, (20, 20), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let open_h = cx.debug_bounds("comment-1").expect("open").size.height;
    // Reading further down, below the card.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 18)));
    let reading = review.read_with(cx, |r, _| top_line(r));

    write(&repo, "src/a.ts", &read(&repo, "src/a.ts").replace("new3\n", "new3 = fixed\n"));
    git(&repo.path, &["commit", "-q", "-am", "fix"]);
    store(&repo).resolve(1, Some("Claude"), Some("Fixed.")).unwrap();
    store(&repo).reply(2, Some("Claude"), "Because.").unwrap();
    tell(&ws, cx, &repo);
    review.read_with(cx, |r, _| {
        let s = r.comments.thread(1).unwrap();
        assert_eq!(s.at.place, Some(Place::Lines { start: 22, end: 22, changed: true }));
        assert!(!r.comments.expanded(s));
        assert_eq!(under(r, CardId::Thread(1)), Some(row_of(r, "src/a.ts", 22)));
        assert!(r.comments.heights[&CardId::Thread(1)] < f32::from(open_h), "one line");
        assert_eq!(r.comments.thread(2).unwrap().thread.messages.len(), 2);
        assert_eq!((r.comments.open_count(), top_line(r)), (1, reading), "what is read stays where it is");
    });

    // Opened again, it shows the line as it was; replying reopens it.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/a.ts", 20)) - 60.);
    let top = review.read_with(cx, |r, _| top_line(r));
    click(cx, "comment-1");
    review.read_with(cx, |r, _| {
        assert!(r.comments.expanded(r.comments.thread(1).unwrap()));
        assert_eq!(top_line(r), top);
        let written = &r.comments.thread(1).unwrap().at.written;
        assert_eq!(written.iter().find(|l| l.commented).map(|l| l.text.as_str()), Some("new3"));
    });
    click(cx, "comment-reply-1");
    cx.simulate_input("not quite");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = &threads(&repo)[0];
    assert!(t.is_open());
    assert_eq!(t.messages.iter().map(|m| (m.agent.as_deref(), m.text.as_str())).collect::<Vec<_>>(), [(None, "wrong value"), (Some("Claude"), "Fixed."), (None, "not quite")]);
    // Resolving it here needs no words.
    click(cx, "comment-toggle-1");
    assert_eq!(threads(&repo)[0].resolved.as_ref().map(|r| r.agent.clone()), Some(None));
    review.read_with(cx, |r, _| assert!(!r.comments.expanded(r.comments.thread(1).unwrap())));
}

#[gpui::test]
fn a_file_gone_to_stays_at_the_top_when_the_diff_changes(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let go = |cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.go_to_file(file_index(r, "src/b.ts"), cx));
        cx.run_until_parked();
        review.update(cx, |r, _| r.settle_scroll());
    };
    // How far above the view its header row starts.
    let offset = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.scroll_y() - r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file_index(r, "src/b.ts")] as usize));
    go(cx);
    let before = offset(cx);
    write(&repo, "src/a.ts", &read(&repo, "src/a.ts").replace("new3\n", "new3\nnew3b\n"));
    git(&repo.path, &["commit", "-q", "-am", "more"]);
    tell(&ws, cx, &repo);
    assert_eq!(offset(cx), before);
}

#[gpui::test]
fn own_messages_can_be_changed_and_deleted(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "typo hree");
    store(&repo).reply(1, Some("Claude"), "?").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert!(cx.debug_bounds("message-edit-1-2").is_none(), "not the agent's");
    click_hidden(cx, "comment-1", "message-edit-1-1");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("typo here");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    assert_eq!((t.messages[0].text.as_str(), t.messages[0].edited.is_some(), t.messages.len()), ("typo here", true, 2));
    click_hidden(cx, "comment-1", "message-delete-1-1");
    assert_eq!(threads(&repo).len(), 1, "asked first");
    click(cx, "message-delete-now-1-1");
    assert!(threads(&repo).is_empty());
    review.read_with(cx, |r, _| assert!(r.comments.slots.is_empty() && r.comments.shown.is_empty()));
}

#[gpui::test]
fn a_registered_agents_messages_have_its_avatar(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(1, Some("Claude"), "Because.").unwrap();
    store(&repo).reply(1, Some("Codex"), "Hm.").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let _ = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| [1, 2, 3].map(|m| cx.debug_bounds(["", "avatar-1-1", "avatar-1-2", "avatar-1-3"][m]).map(|b| b.size));
    assert_eq!(shown(cx), [None; 3]);
    // Registered after it answered, with the window open.
    let agents = dv_core::agents::Agents::open(&repo.path.join(".git/dv-state"));
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(96, 96, image::Rgba([217, 119, 87, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    agents.add("claude", Some(png.get_ref())).unwrap();
    agents.add("Codex", None).unwrap();
    // Two changes in a row: the later one is what shows, however the reads end.
    cx.update(|_, cx| crate::agents::load(cx));
    cx.update(|_, cx| crate::agents::load(cx));
    cx.run_until_parked();
    let side = px(crate::theme::ux(22.));
    assert_eq!(shown(cx), [None, Some(size(side, side)), None]);
    agents.remove("Claude").unwrap();
    cx.update(|_, cx| crate::agents::load(cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), [None; 3]);
}

/// A message taller than the window.
pub(super) fn long_text() -> String {
    lines(80, |i| format!("point {i}"))
}

/// Whether any of the field being typed in is on screen.
fn field_there(review: &Entity<Review>, cx: &mut VisualTestContext) -> bool {
    let area = review.read_with(cx, |r, _| r.diff_scroll.bounds());
    cx.debug_bounds("draft-field").is_some_and(|f| f.bottom() > area.top() && f.top() < area.bottom())
}

/// Whether the field being typed in and its buttons are on screen, over the diff's own buttons.
fn field_seen(review: &Entity<Review>, cx: &mut VisualTestContext) -> bool {
    let (field, save) = (cx.debug_bounds("draft-field").expect("a field"), cx.debug_bounds("draft-save").expect("its buttons"));
    let tools = cx.debug_bounds("collapse-all").expect("the diff's buttons");
    review.read_with(cx, |r, _| field.top() >= r.diff_scroll.bounds().top() + px(r.head_h()) && save.bottom() <= tools.top())
}

/// Types a little, a row and then many, looking for the field after each.
fn type_and_look(review: &Entity<Review>, cx: &mut VisualTestContext) {
    assert!(field_seen(review, cx), "when it opens");
    for _ in 0..3 {
        cx.simulate_input("word ");
        assert!(field_seen(review, cx), "while typing");
    }
    let y = review.read_with(cx, |r, _| r.scroll_y());
    cx.simulate_input("more");
    assert_eq!(review.read_with(cx, |r, _| r.scroll_y()), y, "in view, nothing moves");
    for _ in 0..20 {
        cx.simulate_keystrokes("enter");
        assert!(field_seen(review, cx), "as it grows");
    }
    // Scrolled away from, it is back with the next letter.
    scroll_to(review, cx, |_| 0.);
    cx.simulate_input("x");
    assert!(field_seen(review, cx), "after scrolling away");
}

#[gpui::test]
fn the_answer_to_a_comment_taller_than_the_window_stays_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(1, Some("Claude"), &long_text()).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(1, window, cx)));
    cx.run_until_parked();
    type_and_look(&review, cx);
}

#[gpui::test]
fn the_end_of_an_answer_taller_than_the_window_stays_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(1, Some("Claude"), &long_text()).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_resize(size(px(800.), px(480.)));
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(1, window, cx)));
    cx.run_until_parked();
    for _ in 0..20 {
        cx.simulate_keystrokes("enter");
        let (field, save) = (cx.debug_bounds("draft-field").unwrap(), cx.debug_bounds("draft-save").unwrap());
        let (area, tools) = (review.read_with(cx, |r, _| r.diff_scroll.bounds()), cx.debug_bounds("collapse-all").unwrap());
        assert!(field.bottom() > area.top() && save.bottom() <= tools.top());
    }
}

#[gpui::test]
fn a_message_being_changed_in_a_comment_taller_than_the_window_stays_in_view(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let store = store(&repo);
    store.reply(1, Some("Claude"), &long_text()).unwrap();
    store.reply(1, None, "then do it").unwrap();
    store.reply(1, Some("Claude"), &long_text()).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(1, 3, window, cx)));
    cx.run_until_parked();
    type_and_look(&review, cx);
    // With an answer begun under it as well.
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(1, window, cx)));
    cx.run_until_parked();
    cx.simulate_input("and");
    cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(1, 3, window, cx)));
    cx.run_until_parked();
    cx.simulate_input("x");
    let field = review.read_with(cx, |r, _| {
        let d = r.comments.edit_of(1, 3).unwrap().id;
        r.comments.focused == Some(d)
    });
    assert!(field, "the edit has the keys");
}

#[gpui::test]
fn the_list_goes_to_comments_wherever_they_are(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (50, 50), "hidden between hunks");
    leave(&repo, "src/old.ts", Side::Old, (15, 15), "on a removed line");
    leave(&repo, "src/b.ts", Side::New, (20, 20), "done");
    store(&repo).resolve(3, None, None).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        // Its line isn't in the diff: under the last one before it, with the line in the card.
        assert!(r.comments.off_lines.contains(&CardId::Thread(1)));
        let doc = r.shown.doc.as_ref().unwrap();
        let row = under(r, CardId::Thread(1)).unwrap();
        assert_eq!(doc.rows[row].file as usize, file_index(r, "src/a.ts"));
        assert_eq!(r.comments.thread(1).unwrap().at.now.iter().find(|l| l.commented).map(|l| l.text.as_str()), Some("a40"));
        // The old side's line 15.
        let row = under(r, CardId::Thread(2)).unwrap();
        assert_eq!(doc.diff.lines[doc.rows[row].index as usize].old_no, 15);
    });
    click(cx, "panel-comments");
    // Folded, and hidden by the filter.
    review.update(cx, |r, cx| {
        let old = file_index(r, "src/old.ts");
        r.toggle_fold(old, cx);
    });
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| under(r, CardId::Thread(2)).is_none()));
    click(cx, "comment-row-2");
    assert!(cx.debug_bounds("comment-2").is_some());
    click(cx, "comment-row-3");
    review.read_with(cx, |r, _| {
        assert!(r.comments.expanded(r.comments.thread(3).unwrap()), "a resolved one opens");
        let (top, h) = r.card_top(CardId::Thread(3)).unwrap();
        assert!(top >= r.scroll_y() + r.head_h() && top + h <= r.scroll_y() + r.viewport_height());
    });
    // Revealing the hidden lines brings the card to its line.
    review.update(cx, |r, cx| {
        let a = file_index(r, "src/a.ts");
        let end = r.shown.doc.as_ref().unwrap().diff.files[a].hunks.len();
        r.expand(a, end, true, cx)
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(under(r, CardId::Thread(1)), Some(row_of_any(r, "src/a.ts", 50)));
        assert!(r.comments.off_lines.is_empty());
    });
}

#[gpui::test]
fn a_comment_on_a_hidden_file_shows_that_file_alone(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/old.ts", Side::Old, (15, 15), "why gone?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let hidden = vec![crate::file_mark::Kind::Code];
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = hidden.clone()));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().order.is_empty()));
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.doc.as_ref().unwrap().order, [file_index(r, "src/old.ts") as u32]);
        assert!(under(r, CardId::Thread(1)).is_some());
    });
    assert!(cx.debug_bounds("comment-1").is_some());
    assert_eq!(cx.update(|_, cx| crate::settings::settings(cx).hidden_files), hidden);
}

/// The row of new line `no` of `path`, revealed lines included.
fn row_of_any(r: &Review, path: &str, no: u32) -> usize {
    let doc = r.shown.doc.as_ref().unwrap();
    let file = file_index(r, path) as u32;
    (0..doc.rows.len())
        .find(|&i| {
            let row = doc.rows[i];
            row.file == file && row.kind == dv_core::RowKind::Line && doc.diff.lines[row.index as usize].new_no == no
        })
        .unwrap()
}

#[gpui::test]
fn a_commits_diff_has_the_comments_on_its_lines(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "first");
    write(&repo, "src/b.ts", &read(&repo, "src/b.ts").replace("b30\n", "b30 second\n"));
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    leave(&repo, "src/b.ts", Side::New, (30, 30), "second");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.comments.slots.iter().flat_map(|s| s.cards.clone()).collect::<Vec<_>>());
    assert_eq!(shown(cx), [CardId::Thread(1), CardId::Thread(2)]);
    review.update(cx, |r, cx| {
        r.set_panel(Panel::Comments, cx);
        r.select(nth(r, 1), cx)
    });
    cx.run_until_parked();
    assert_eq!(shown(cx), [CardId::Thread(2)]);
    review.read_with(cx, |r, _| assert_eq!(r.comments.open_count(), 2, "the list has all of them"));
    // One that isn't in this commit is shown in the whole comparison.
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, Selection::All));
    assert!(cx.debug_bounds("comment-1").is_some());
    // Commented on in a commit's diff: that commit's.
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "src/a.ts", Side::New, (23, 23));
    cx.simulate_input("here");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let first = dv_core::repo::resolve(&Repo::new(&repo.path), "feature~1").unwrap().unwrap();
    assert_eq!(threads(&repo)[2].commit, first);
}

/// On a line it removes, it is of the commit before.
#[gpui::test]
fn a_line_that_a_commit_removes_can_be_commented_on(cx: &mut TestAppContext) {
    let repo = repo();
    let before = read(&repo, "src/b.ts");
    write(&repo, "src/b.ts", &read(&repo, "src/b.ts").replace("b30\n", "b30 second\n"));
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "src/b.ts", Side::Old, (30, 30));
    cx.simulate_input("why?");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    assert_eq!((t.side, store(&repo).saved(&t).unwrap()), (Side::Old, before));
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let on = under(r, CardId::Thread(1)).expect("a card in the diff");
        assert_eq!((doc.row_text(&doc.rows[on]), crate::comments::numbers(doc, on)), ("b30", (30, 0)));
    });
}

#[gpui::test]
fn the_search_replaces_the_comments_list(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    review.read_with(cx, |r, _| assert_eq!(r.panel, Panel::Comments));
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("changed");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.panel, r.search.matches.len()), (Panel::Files, 1)));
}

#[gpui::test]
fn uncommitted_lines_can_be_commented_on(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/b.ts", &read(&repo, "src/b.ts").replace("b30\n", "b30 wip\n"));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (30, 30));
    cx.simulate_input("finish this");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    // Committed since, it is still there in the branch's diff.
    git(&repo.path, &["commit", "-q", "-am", "wip done"]);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, true, window, cx)));
    cx.run_until_parked();
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(under(r, CardId::Thread(1)), Some(row_of(r, "src/b.ts", 30)));
        assert!(r.comments.thread(1).unwrap().at.unchanged());
    });
}

#[gpui::test]
fn comments_on_a_remote_branch_are_that_branchs(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["remote", "add", "origin", "/nowhere"]);
    git(&repo.path, &["update-ref", "refs/remotes/origin/topic", "feature"]);
    git(&repo.path, &["checkout", "-q", "main"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "origin/topic"));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("x");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].branch, "topic");
    review.read_with(cx, |r, _| assert_eq!(r.comments.open_count(), 1));
}

/// A field scrolled out of view has the keys still: what is typed goes in it, and brings it back.
#[gpui::test]
fn a_field_out_of_view_is_typed_in_still(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("half ");
    scroll_to(&review, cx, |r| r.max_scroll());
    assert!(!field_there(&review, cx), "out of view");
    cx.simulate_input("a comment");
    cx.run_until_parked();
    assert_eq!(texts(&review, cx), ["half a comment"]);
    assert!(field_seen(&review, cx));
}

/// What the Comments tab says is in its middle: with a count beside the word, and without one once
/// every comment is resolved.
#[gpui::test]
fn the_comments_tab_says_it_in_its_middle(cx: &mut TestAppContext) {
    let repo = repo();
    for line in 20..32 {
        leave(&repo, "src/a.ts", Side::New, (line, line), "x");
    }
    let (ws, cx) = open(cx, &repo.path);
    let off = |cx: &mut VisualTestContext, last: &'static str| {
        let [tab, word, last] = ["panel-comments", "panel-comments-label", last].map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("no {s}")));
        f32::from((word.left() - tab.left()) - (tab.right() - last.right())).abs()
    };
    assert!(off(cx, "panel-comments-count") < 1.);
    for id in 1..=12 {
        store(&repo).resolve(id, None, None).unwrap();
    }
    tell(&ws, cx, &repo);
    let off = off(cx, "panel-comments-label");
    assert!(off < 1., "{off}");
}

#[gpui::test]
fn changing_tabs_of_the_panel_moves_nothing(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let _ = active(&ws, cx);
    let at = |cx: &mut VisualTestContext| ["panel-files", "panel-commits", "panel-comments"].map(|s| cx.debug_bounds(s).unwrap());
    let before = at(cx);
    for i in 0..12 {
        leave(&repo, "src/a.ts", Side::New, (20 + i % 8, 20 + i % 8), "x");
    }
    tell(&ws, cx, &repo);
    for tab in ["panel-comments", "panel-commits", "panel-files"] {
        click(cx, tab);
        assert_eq!(at(cx), before, "{tab}");
    }
}

#[gpui::test]
fn the_selection_of_a_file_left_behind_is_not_commented_on(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-a");
    let first = review.read_with(cx, |r, _| (r.shown.view_file, r.selection_text().is_some()));
    assert!(first.1);
    cx.simulate_keystrokes("shift-j");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.shown.view_file != first.0 && r.selection_text().is_none()));
    cx.simulate_mouse_move(gpui::point(px(5.), px(5.)), None, gpui::Modifiers::default());
    cx.simulate_keystrokes("c");
    review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty()));
}

#[gpui::test]
fn a_comment_belongs_to_the_branch_it_was_begun_on(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/b.ts", "uncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (1, 1));
    cx.simulate_input("about feature");
    git(&repo.path, &["checkout", "-q", "-b", "next"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((r.branch.as_ref(), r.comments.drafts.len()), ("next", 1)));
    review.update(cx, |r, cx| r.save_draft(r.comments.drafts[0].id, cx));
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].branch, "feature");
}

/// Another branch checked out from a terminal, the app in front: the working tree read next (for
/// another base, say) is that branch's, and comments begun on it go to it.
#[gpui::test]
fn comments_on_a_working_tree_read_after_a_checkout_go_to_its_branch(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/b.ts", "uncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    git(&repo.path, &["checkout", "-q", "-b", "next"]);
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("main", false), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "src/b.ts", Side::New, (1, 1));
    cx.simulate_input("about next");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let saved: Vec<_> = threads(&repo).iter().map(|t| (t.branch.clone(), t.messages[0].text.clone())).collect();
    assert_eq!(saved, [("next".to_owned(), "about next".to_owned())]);
}

#[gpui::test]
fn unfinished_text_waits_while_something_else_is_compared(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["branch", "other", "main"]);
    let id = leave(&repo, "src/b.ts", Side::New, (20, 20), "reply to me");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.simulate_input("half a reply");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("half a comment");
    let compare = |cx: &mut VisualTestContext, base: &str, target: &str| {
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct(base, target), cx));
        cx.run_until_parked();
    };
    compare(cx, "feature", "other");
    review.read_with(cx, |r, _| assert!(r.comments.slots.is_empty() && r.comments.end.is_empty(), "it isn't about this branch"));
    compare(cx, "main", "feature");
    let text = review.read_with(cx, |r, cx| r.comments.drafts.iter().map(|d| d.input.read(cx).value().to_string()).collect::<Vec<_>>());
    assert_eq!(text, ["half a reply", "half a comment"]);
    assert!(cx.debug_bounds("composer").is_some());
}

#[gpui::test]
fn a_draft_on_another_branch_leaves_the_line_free(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["checkout", "-q", "-b", "other", "main"]);
    write(&repo, "src/b.ts", &read(&repo, "src/b.ts").replace("b20\n", "other\n"));
    git(&repo.path, &["commit", "-q", "-am", "other"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (20, 20));
    cx.simulate_input("for feature");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "other"), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "src/b.ts", Side::New, (20, 20));
    assert!(cx.debug_bounds("composer").is_some(), "a comment on this branch's line");
    cx.simulate_input("for other");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let saved: Vec<_> = threads(&repo).iter().map(|t| (t.branch.clone(), t.messages[0].text.clone())).collect();
    assert_eq!(saved, [("other".to_owned(), "for other".to_owned())]);
}

#[gpui::test]
fn text_waiting_for_another_branch_leaves_the_line_free(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["checkout", "-q", "-b", "other", "main"]);
    write(&repo, "src/a.ts", &format!("{}// its own\n", read(&repo, "src/a.ts")));
    git(&repo.path, &["commit", "-q", "-am", "other"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("for feature");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("feature", "other"), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert!(cx.debug_bounds("composer").is_some(), "a comment on this branch's line");
    cx.simulate_input("for other");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let saved: Vec<_> = threads(&repo).iter().map(|t| (t.branch.clone(), t.messages[0].text.clone())).collect();
    assert_eq!(saved, [("other".to_owned(), "for other".to_owned())]);
}

#[gpui::test]
fn a_tab_with_unfinished_text_is_not_replaced(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["branch", "other", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let show = |cx: &mut VisualTestContext, branch: &str| {
        let spec = TabSpec { path: repo.path.clone(), branch: Some(branch.into()), ..TabSpec::default() };
        cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, false, false, window, cx)));
        cx.run_until_parked();
    };
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("not yet finished");
    show(cx, "other");
    ws.read_with(cx, |w, _| assert!(w.tabs.len() == 2 && w.tabs[0] == review, "it keeps its tab"));
    // Nothing is written in this one: it is replaced.
    show(cx, "main");
    ws.read_with(cx, |w, _| assert_eq!(w.tabs.len(), 2));
}

#[gpui::test]
fn every_comment_closed_with_escape_keeps_its_text(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for (line, text) in [(22, "my first thought"), (24, "and another")] {
        comment_on(&review, cx, "src/a.ts", Side::New, (line, line));
        cx.simulate_input(text);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    for (line, text) in [(22, "my first thought"), (24, "and another")] {
        comment_on(&review, cx, "src/a.ts", Side::New, (line, line));
        let shown = review.read_with(cx, |r, cx| r.comments.drafts.last().unwrap().input.read(cx).value().to_string());
        assert_eq!(shown, text);
    }
}

#[gpui::test]
fn a_comment_is_on_the_code_that_was_shown(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/a.ts", "first\nsecond\nthird\n");
    write(&repo, "src/b.ts", "only line\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    // Both change before they are commented on: one is rewritten, the other is gone.
    write(&repo, "src/a.ts", "something\nelse\nentirely\n");
    std::fs::remove_file(repo.path.join("src/b.ts")).unwrap();
    comment_on(&review, cx, "src/a.ts", Side::New, (2, 2));
    cx.simulate_input("about second");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    let saved = store(&repo).saved(&t).unwrap();
    assert_eq!((t.start, saved.lines().nth(1)), (2, Some("second")), "{saved}");
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("entirely"), "the diff caught up");
        assert_eq!(r.comments.thread(1).unwrap().at.written.iter().find(|l| l.commented).map(|l| l.text.as_str()), Some("second"));
    });
}

/// The line a comment is on, which its card shows, is wider than the card: it wraps where the diff
/// does, else it scrolls sideways.
#[gpui::test]
fn a_long_line_in_a_card_can_be_read_whole(cx: &mut TestAppContext) {
    let long = format!("start {}end", "word ".repeat(60));
    let repo = Fixture::new(&[("a.md", "old\n".into(), format!("one\n{long}\nthree\n{}", lines(60, |i| format!("line {i}"))))]);
    leave(&repo, "a.md", Side::New, (2, 2), "Too long");
    write(&repo, "a.md", &read(&repo, "a.md").replace(&long, "short"));
    git(&repo.path, &["commit", "-q", "-am", "shorter"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let bounds = |cx: &mut VisualTestContext, name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}"));
    let line_h = px(crate::theme::metrics().line_h);
    let (card, code, text) = (bounds(cx, "comment-1"), bounds(cx, "comment-code-1"), bounds(cx, "comment-text-1-1"));
    assert!(text.right() > card.right() && code.size.height < line_h * 4.);

    // Sideways to its end, and no further; its number and the diff stay.
    let at = code.center();
    let wheel = |cx: &mut VisualTestContext, delta: gpui::ScrollDelta, modifiers: gpui::Modifiers| {
        cx.simulate_event(gpui::ScrollEvent { position: at, delta, modifiers, ..Default::default() });
        cx.run_until_parked();
    };
    let number = bounds(cx, "comment-number-1-1");
    wheel(cx, gpui::ScrollDelta::Pixels(gpui::point(px(-90.), px(0.))), gpui::Modifiers::default());
    assert_eq!(bounds(cx, "comment-text-1-1").left(), text.left() - px(90.));
    wheel(cx, gpui::ScrollDelta::Pixels(gpui::point(px(-100_000.), px(0.))), gpui::Modifiers::default());
    let end = bounds(cx, "comment-text-1-1").right();
    assert!(end <= card.right() && end > card.right() - px(40.));
    assert_eq!((bounds(cx, "comment-number-1-1"), bounds(cx, "comment-1")), (number, card));
    wheel(cx, gpui::ScrollDelta::Lines(gpui::point(0., 1.)), gpui::Modifiers::shift());
    assert!(bounds(cx, "comment-text-1-1").right() > end, "a wheel with shift");
    // By its bar too.
    let bar = bounds(cx, "comment-hbar-1");
    cx.simulate_mouse_down(gpui::point(bar.left() + px(1.), bar.center().y), gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.simulate_mouse_up(gpui::point(bar.left() + px(1.), bar.center().y), gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.simulate_click(gpui::point(bar.right() - px(1.), bar.center().y), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(bounds(cx, "comment-text-1-1").right(), end);
    // Down is the diff's, which moves as frames are drawn.
    wheel(cx, gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-20.))), gpui::Modifiers::default());
    let moved = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        review.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        bounds(cx, "comment-1").top() < card.top()
    });
    assert!(moved);

    // Wrapped, all of it is in the card, which is as high as that takes.
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    assert!(cx.debug_bounds("comment-hbar-1").is_none());
    let (wrapped, text) = (bounds(cx, "comment-code-1"), bounds(cx, "comment-text-1-1"));
    let rows = (text.size.height / line_h).round();
    assert!(rows >= 3., "{rows}");
    assert!(text.right() <= card.right() && text.left() > card.left());
    assert_eq!(wrapped.size.height, line_h * (rows + 2.) + px(12.));
    let (whole, high) = (bounds(cx, "comment-1"), review.read_with(cx, |r, _| r.comments.heights[&CardId::Thread(1)]));
    assert!(px(high) > whole.size.height, "the diff made room for it");
    assert!(bounds(cx, "comment-reply-1").bottom() < whole.bottom(), "nothing is cut off");
}

#[gpui::test]
fn text_written_while_its_file_went_away_is_kept(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/b.ts", "only line\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    std::fs::remove_file(repo.path.join("src/b.ts")).unwrap();
    review.update_in(cx, |r, window, cx| {
        r.comment_on(file_index(r, "src/b.ts"), Side::New, 1, 1, window, cx);
        r.comments.drafts[0].input.update(cx, |s, cx| s.set_value("why this?", window, cx));
    });
    cx.run_until_parked();
    review.read_with(cx, |r, cx| assert_eq!(r.comments.drafts[0].input.read(cx).value(), "why this?"));
    review.update(cx, |r, cx| r.save_draft(r.comments.drafts[0].id, cx));
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    assert_eq!((t.messages[0].text.as_str(), store(&repo).saved(&t).unwrap().as_str()), ("why this?", "only line\n"));
}

#[gpui::test]
fn saving_twice_saves_once(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("only once");
    review.update(cx, |r, cx| {
        let id = r.comments.drafts[0].id;
        r.save_draft(id, cx);
        r.save_draft(id, cx);
    });
    cx.run_until_parked();
    assert_eq!(threads(&repo).len(), 1);
    review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty()));
}

#[gpui::test]
fn text_typed_while_saving_goes_on_as_an_edit(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("one line");
    review.update_in(cx, |r, window, cx| {
        let id = r.comments.drafts[0].id;
        r.save_draft(id, cx);
        r.comments.drafts[0].input.update(cx, |s, cx| s.set_value("one line and the next", window, cx));
    });
    cx.run_until_parked();
    assert_eq!(threads(&repo)[0].messages[0].text, "one line");
    let id = review.read_with(cx, |r, cx| {
        let d = &r.comments.drafts[0];
        assert!(matches!(d.on(), DraftOn::Edit { thread: 1, message: 1, .. }), "{:?}", d.on());
        assert_eq!(d.input.read(cx).value().as_ref(), "one line and the next");
        d.id
    });
    review.update(cx, |r, cx| r.save_draft(id, cx));
    cx.run_until_parked();
    let t = threads(&repo);
    assert_eq!((t.len(), t[0].messages[0].text.as_str()), (1, "one line and the next"));
}

#[gpui::test]
fn a_comment_whose_saved_file_is_lost_takes_nothing_with_it(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "an old one");
    let saved = threads(&repo)[0].saved.clone();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let folders = std::fs::read_dir(repo.path.join(".git/dv-state/comments")).unwrap().map(|e| e.unwrap().path());
    let folder = folders.into_iter().find(|p| p.is_dir()).unwrap();
    std::fs::remove_file(folder.join("files").join(saved)).unwrap();
    comment_on(&review, cx, "src/b.ts", Side::New, (20, 20));
    cx.simulate_input("a new one");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(threads(&repo).len(), 2);
    review.read_with(cx, |r, _| {
        assert!(r.comments.drafts.is_empty(), "it was saved");
        let texts: Vec<&str> = r.comments.shown.iter().map(|s| s.thread.messages[0].text.as_str()).collect();
        assert_eq!(texts, ["an old one", "a new one"]);
    });
}

// ---- nothing written is lost, and all of it is where it belongs ----------------------------

pub(super) fn texts(review: &Entity<Review>, cx: &mut VisualTestContext) -> Vec<String> {
    review.read_with(cx, |r, cx| r.comments.drafts.iter().map(|d| d.input.read(cx).value().to_string()).collect())
}

fn save_first(review: &Entity<Review>, cx: &mut VisualTestContext) {
    review.update(cx, |r, cx| r.save_draft(r.comments.drafts[0].id, cx));
    cx.run_until_parked();
}

/// The text of the row a comment's card is under.
fn text_over(r: &Review, card: CardId) -> Option<String> {
    let doc = r.shown.doc.as_ref().unwrap();
    under(r, card).map(|row| doc.row_text(&doc.rows[row]).to_string())
}

#[gpui::test]
fn an_edit_begun_before_another_one_doesnt_replace_it_unasked(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(1, 1, window, cx)));
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("begun earlier");
    store(&repo).edit(1, 1, "original", "from another window").unwrap();
    save_first(&review, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "from another window");
    assert_eq!(texts(&review, cx), ["begun earlier"]);
    review.read_with(cx, |r, _| assert!(r.notice.as_ref().is_some_and(|n| n.contains("from another window"))));
    // Knowing of it, it is replaced.
    save_first(&review, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "begun earlier");
    assert!(texts(&review, cx).is_empty());
}

/// An edit sent as its tab closed that another one overtook: its text is back in the other tab
/// of its branch, which says why it wasn't saved; saved again, it replaces what it says now.
#[gpui::test]
fn an_edit_that_couldnt_be_saved_once_its_tab_closed_is_back_in_another(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(first.read(cx).tab_spec(cx), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    cx.update(|window, cx| second.update(cx, |r, cx| r.edit_message(1, 1, window, cx)));
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("intended revision");
    let held = hold("write");
    cx.simulate_keystrokes("cmd-enter cmd-w");
    cx.run_until_parked();
    store(&repo).edit(1, 1, "original", "concurrent edit").unwrap();
    release(held, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "concurrent edit");
    assert_eq!(texts(&first, cx), ["intended revision"]);
    first.read_with(cx, |r, _| assert!(r.notice.as_ref().is_some_and(|n| n.contains("concurrent edit")), "{:?}", r.notice));
    assert!(cx.read_from_clipboard().is_none());
    save_first(&first, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "intended revision");
    assert!(texts(&first, cx).is_empty());
}

/// Two of them, with no tab left: both are back when the tab is opened again, which says so.
#[gpui::test]
fn every_edit_that_couldnt_be_saved_after_the_last_tab_closed_is_back(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    leave(&repo, "src/b.ts", Side::New, (20, 20), "original");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let mut held = Vec::new();
    for id in 1..=2 {
        cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(id, 1, window, cx)));
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(&format!("intended {id}"));
        held.push(hold("write"));
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
    }
    cx.simulate_keystrokes("cmd-w");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |w, _| w.tabs.is_empty()));
    for (id, held) in (1..=2).zip(held) {
        store(&repo).edit(id, 1, "original", "concurrent").unwrap();
        release(held, cx);
    }
    cx.simulate_keystrokes("cmd-shift-t");
    cx.run_until_parked();
    let review = active(&ws, cx);
    let mut back = texts(&review, cx);
    back.sort();
    assert_eq!(back, ["intended 1", "intended 2"]);
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("2 comments not saved")));
    assert!(cx.read_from_clipboard().is_none());
}

/// The window closed (and the app quit) as an edit was being saved, which then couldn't be: it
/// is back when the app starts again, which says why.
#[gpui::test]
fn an_edit_that_couldnt_be_saved_as_the_app_quit_is_back(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(1, 1, window, cx)));
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("intended");
    // Made as the app quits, the window long gone.
    let held = hold("write");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    store(&repo).edit(1, 1, "original", "concurrent").unwrap();
    let state = quit(&repo, &ws, cx);
    drop((ws, review));
    let (ws, cx) = start_again(state, cx);
    let review = active(&ws, cx);
    assert_eq!(texts(&review, cx), ["intended"]);
    review.read_with(cx, |r, _| assert!(r.notice.as_ref().is_some_and(|n| n.contains("concurrent")), "{:?}", r.notice));
    assert!(cx.read_from_clipboard().is_none());
    save_first(&review, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "intended");
    drop(held);
}

/// The app closed as it quits, with what it keeps of the comments being written: what it showed.
pub(super) fn quit(repo: &Fixture, ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> State {
    let state = ws.read_with(cx, |w, cx| w.state(cx));
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    crate::comments::finish_writes_of(store(repo).id());
    crate::drafts::flush();
    serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap()
}

/// The app started again on `state`.
pub(super) fn start_again(state: State, cx: &mut VisualTestContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    // Of that size from its first frame on.
    let window = cx.open_window(size(px(1440.), px(900.)), |window, cx| {
        // Nothing is known from before.
        crate::explorer::forget_shown(cx);
        cx.set_global(crate::marks::Marks::default());
        Workspace::new(state, None, window, cx)
    });
    let ws = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    (ws, cx)
}

pub(super) fn restart<'a>(repo: &Fixture, ws: Entity<Workspace>, cx: &'a mut VisualTestContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let state = quit(repo, &ws, cx);
    drop(ws);
    start_again(state, cx)
}

fn kept_on_disk(repo: &Fixture) -> Vec<dv_core::drafts::Record> {
    crate::drafts::flush();
    dv_core::drafts::Drafts::new(&repo.path.join(".git/dv-state")).all()
}

/// A comment being written as the app quits is there when it starts again, on the lines it was
/// begun on; once saved, nothing of it is kept.
#[gpui::test]
fn text_being_written_is_back_after_a_restart(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    comment_on(&active(&ws, cx), cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("half a thought");
    let (ws, cx) = restart(&repo, ws, cx);
    let review = active(&ws, cx);
    assert_eq!(texts(&review, cx), ["half a thought"]);
    save_first(&review, cx);
    let t = threads(&repo).remove(0);
    assert_eq!((t.path.as_str(), t.start, t.end, t.messages[0].text.as_str()), ("src/a.ts", 22, 22, "half a thought"));
    assert_eq!(store(&repo).saved(&t).unwrap(), read(&repo, "src/a.ts"));
    assert_eq!(kept_on_disk(&repo), []);
}

/// One closed with Esc is back where it was put away: on its lines.
#[gpui::test]
fn text_put_away_is_back_after_a_restart(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    comment_on(&active(&ws, cx), cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("for later");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let (ws, cx) = restart(&repo, ws, cx);
    let review = active(&ws, cx);
    assert!(texts(&review, cx).is_empty(), "put away");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), ["for later"]);
}

/// One thrown away isn't.
#[gpui::test]
fn text_thrown_away_is_not_back_after_a_restart(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("never mind");
    let id = review.read_with(cx, |r, _| r.comments.drafts[0].id);
    cx.update(|window, cx| review.update(cx, |r, cx| r.cancel_draft(id, false, window, cx)));
    cx.run_until_parked();
    assert_eq!(kept_on_disk(&repo), []);
    let (ws, cx) = restart(&repo, ws, cx);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), [""]);
}

/// A comment being written in one tab isn't in another of its branch, until its own is closed:
/// then it is that one's, put away.
#[gpui::test]
fn text_being_written_is_in_one_tab_at_a_time(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    comment_on(&first, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("mine");
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(first.read(cx).tab_spec(cx), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    refresh(&second, cx);
    assert!(texts(&second, cx).is_empty());
    second.read_with(cx, |r, _| assert!(!r.comments.has_kept()));
    ws.update_in(cx, |w, window, cx| w.close_tab(0, window, cx));
    cx.run_until_parked();
    assert!(texts(&second, cx).is_empty(), "put away");
    comment_on(&second, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&second, cx), ["mine"]);
}

/// Comments being saved as the app quit: offered again as it starts, unless they were saved.
#[gpui::test]
fn a_comment_sent_as_the_app_quit_is_back_unless_it_was_saved(cx: &mut TestAppContext) {
    use dv_core::drafts::{Drafts, Record, State, Target};
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    store(&repo).reply(1, None, "made it").unwrap();
    let repository = store(&repo).id().clone();
    let sent = |text: &str| Record {
        key: dv_core::drafts::new_key(),
        repository: repository.clone(),
        branch: "feature".into(),
        target: Target::Reply { thread: 1, instead: None },
        text: text.into(),
        reviewed: None,
        state: State::Sent,
        time: dv_core::comments::now() - 1,
    };
    let (made, lost) = (sent("made it"), sent("lost on the way"));
    let drafts = Drafts::new(&repo.path.join(".git/dv-state"));
    drafts.put(&made).unwrap();
    drafts.put(&lost).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(texts(&review, cx), ["lost on the way"]);
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("Not saved: the app quit while it was being saved")));
    assert_eq!(kept_on_disk(&repo).iter().map(|r| (r.key, r.state.clone())).collect::<Vec<_>>(), [(lost.key, State::Open)]);
    save_first(&review, cx);
    assert_eq!(threads(&repo)[0].messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["original", "made it", "lost on the way"]);
    assert_eq!(kept_on_disk(&repo), []);
}

#[gpui::test]
fn what_was_sent_is_what_is_saved(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let reading = hold("comment");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("intended");
    cx.simulate_keystrokes("cmd-enter");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input(" and more");
    release(reading, cx);
    assert_eq!(threads(&repo)[0].messages[0].text, "intended");
    assert_eq!(texts(&review, cx).len(), 1, "the rest is still being written");
}

#[gpui::test]
fn an_answer_to_a_deleted_comment_is_kept_as_a_comment(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(1, window, cx)));
    cx.simulate_input("a long answer");
    store(&repo).delete(1, 1).unwrap();
    refresh(&review, cx);
    assert_eq!(texts(&review, cx), ["a long answer"]);
    save_first(&review, cx);
    let t = threads(&repo).remove(0);
    assert_eq!((t.path.as_str(), t.start, t.messages[0].text.as_str()), ("src/a.ts", 22, "a long answer"));
    assert_eq!(store(&repo).saved(&t).unwrap(), read(&repo, "src/a.ts"));
}

#[gpui::test]
fn a_change_to_a_deleted_reply_is_kept_as_a_reply(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "original");
    store(&repo).reply(1, None, "a reply").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(1, 2, window, cx)));
    cx.simulate_input(", extended");
    let text = texts(&review, cx);
    store(&repo).delete(1, 2).unwrap();
    refresh(&review, cx);
    assert!(cx.debug_bounds("draft-save").is_some(), "it can be seen and saved");
    save_first(&review, cx);
    let t = threads(&repo).remove(0);
    assert_eq!(t.messages.iter().map(|m| m.text.clone()).collect::<Vec<_>>(), ["original".to_owned(), text[0].clone()]);
}

#[gpui::test]
fn text_closed_with_escape_moves_with_its_line(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("about new2");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    write(&repo, "src/a.ts", &format!("inserted\n{}", read(&repo, "src/a.ts")));
    refresh(&review, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), [""], "another line by now");
    comment_on(&review, cx, "src/a.ts", Side::New, (23, 23));
    assert_eq!(texts(&review, cx), ["about new2"]);
    save_first(&review, cx);
    let t = threads(&repo).remove(0);
    let line = |text: String| text.lines().nth(t.start as usize - 1).map(str::to_owned);
    assert_eq!(line(store(&repo).saved(&t).unwrap()).as_deref(), Some("new3"));
}

#[gpui::test]
fn text_closed_with_escape_is_back_after_another_branch_was_shown(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("still thinking");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    for branch in ["main", "feature"] {
        let f = ws.read_with(cx, |w, _| w.repos[0].features(0).into_iter().find(|f| f.branch == branch).unwrap());
        ws.update_in(cx, |w, window, cx| w.open_feature(&f, false, window, cx));
        cx.run_until_parked();
    }
    ws.read_with(cx, |w, _| assert_eq!(w.tabs.len(), 1));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), ["still thinking"]);
}

#[gpui::test]
fn the_same_words_on_two_lines_are_two_texts(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("why?");
    cx.simulate_keystrokes("escape");
    comment_on(&review, cx, "src/a.ts", Side::New, (24, 24));
    cx.simulate_input("why?");
    review.update_in(cx, |r, window, cx| {
        let id = r.comments.drafts[0].id;
        r.save_draft(id, cx);
        r.cancel_draft(id, true, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(threads(&repo).len(), 1);
    comment_on(&review, cx, "src/a.ts", Side::New, (24, 24));
    assert_eq!(texts(&review, cx), [""], "saved");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&review, cx), ["why?"], "not saved");
}

#[gpui::test]
fn what_is_about_to_be_replaced_takes_no_comments(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    let loading = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "a.ts", Side::New, (3, 3));
    review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty(), "line 3 is another one in what is loading"));
    release(loading, cx);
    comment_on(&review, cx, "a.ts", Side::New, (3, 3));
    review.read_with(cx, |r, _| assert_eq!(r.comments.drafts.len(), 1));
}

#[gpui::test]
fn a_comment_on_what_is_still_shown_is_the_branchs_it_was_read_from(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "src/b.ts", "feature only\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    git(&repo.path, &["checkout", "-q", "-f", "main"]);
    write(&repo, "src/b.ts", "main only\n");
    let reading = hold("refresh");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(contents(r).contains("feature only")));
    review.update_in(cx, |r, window, cx| {
        r.comment_on(file_index(r, "src/b.ts"), Side::New, 1, 1, window, cx);
        r.comments.drafts[0].input.update(cx, |s, cx| s.set_value("about feature", window, cx));
        r.save_draft(r.comments.drafts[0].id, cx);
    });
    cx.run_until_parked();
    release(reading, cx);
    let t = threads(&repo).remove(0);
    assert_eq!((t.branch.as_str(), store(&repo).saved(&t).unwrap().lines().next()), ("feature", Some("feature only")));
}

/// A branch that isn't checked out has no uncommitted changes: what is on disk is another's.
#[gpui::test]
fn a_branch_never_shows_another_ones_working_tree(cx: &mut TestAppContext) {
    use dv_core::compare::{Comparison, Preset};
    let repo = repo();
    write(&repo, "src/b.ts", "on feature\n");
    let (ws, cx) = open(cx, &repo.path);
    let spec = TabSpec { path: repo.path.clone(), branch: Some("feature".into()), comparison: Some(Comparison::new(Preset::Uncommitted)), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, true, window, cx));
    cx.run_until_parked();
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(contents(r).contains("on feature")));
    git(&repo.path, &["checkout", "-q", "-f", "main"]);
    write(&repo, "src/b.ts", "on main\n");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(!contents(r).contains("on main") && contents(r).contains("new2"), "the branch against its base"));

    // With nothing to compare it with, it says so.
    git(&repo.path, &["branch", "-q", "-m", "main", "stable"]);
    let spec = TabSpec { path: repo.path.clone(), branch: Some("feature".into()), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert!(r.shown.doc.is_none() && matches!(r.state, crate::review::LoadState::Failed(_))));
}

#[gpui::test]
fn uncommitted_changes_are_to_the_commit_they_were_read_from(cx: &mut TestAppContext) {
    let repo = commits_repo();
    write(&repo, "a.ts", "base\nfirst\nsecond\nuncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    comment_on(&review, cx, "a.ts", Side::Old, (4, 4));
    cx.simulate_input("about needle");
    save_first(&review, cx);
    let t = threads(&repo).remove(0);
    assert_eq!(store(&repo).saved(&t).unwrap().lines().nth(3), Some("needle"));
}

#[gpui::test]
fn a_comment_is_under_its_line_when_the_file_changed_since(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    let line = review.read_with(cx, |r, _| text_over(r, CardId::Draft(r.comments.drafts[0].id)));
    cx.simulate_input("about this line");
    write(&repo, "src/a.ts", &format!("inserted\n{}", read(&repo, "src/a.ts")));
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(text_over(r, CardId::Thread(1)), line));
}

#[gpui::test]
fn a_branch_named_in_full_is_that_branch(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["checkout", "-q", "main"]);
    git(&repo.path, &["tag", "feature", "main"]);
    for (i, target) in ["heads/feature", "refs/heads/feature"].into_iter().enumerate() {
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", target));
        let review = active(&ws, cx);
        comment_on(&review, cx, "src/a.ts", Side::New, (22 + i as u32, 22 + i as u32));
        cx.simulate_input("about feature");
        save_first(&review, cx);
        assert_eq!(threads(&repo)[i].branch, "feature");
    }
}

#[gpui::test]
fn another_repository_in_the_same_place_has_its_own_comments(cx: &mut TestAppContext) {
    let repo = repo();
    let other = Fixture::new(&[("src/a.ts", "old\n".into(), "new\n".into())]);
    leave(&repo, "src/a.ts", Side::New, (22, 22), "about the first");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let (here, aside) = (repo.path.join(".git"), repo.path.join("aside.git"));
    std::fs::rename(&here, &aside).unwrap();
    std::fs::rename(other.path.join(".git"), &here).unwrap();
    std::fs::rename(aside.join("dv-state"), here.join("dv-state")).unwrap();
    write(&repo, "src/a.ts", "new\n");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(contents(r).contains("new\n") && r.comments.shown.is_empty()));
    comment_on(&review, cx, "src/a.ts", Side::New, (1, 1));
    cx.simulate_input("about the second");
    save_first(&review, cx);
    assert_eq!(threads(&repo).iter().map(|t| t.messages[0].text.as_str()).collect::<Vec<_>>(), ["about the second"]);
}

#[gpui::test]
fn a_comment_in_a_folded_file_is_gone_to_from_a_commit(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "about the first commit");
    write(&repo, "src/b.ts", "unrelated\n");
    git(&repo.path, &["commit", "-q", "-am", "other"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.toggle_fold(file_index(r, "src/a.ts"), cx);
        r.set_panel(Panel::Comments, cx);
        r.select(nth(r, 1), cx);
    });
    cx.run_until_parked();
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, Selection::All));
    assert!(cx.debug_bounds("comment-1").is_some());
}

#[gpui::test]
fn a_comment_that_was_sent_is_saved_though_its_tab_is_closed(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let reading = hold("comment");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("sent");
    cx.simulate_keystrokes("cmd-enter cmd-w");
    let closed = review.downgrade();
    drop(review);
    cx.run_until_parked();
    ws.read_with(cx, |w, _| assert!(w.tabs.is_empty()));
    assert!(closed.upgrade().is_none());
    release(reading, cx);
    let t = threads(&repo).remove(0);
    assert_eq!((t.messages[0].text.as_str(), t.branch.as_str(), t.start), ("sent", "feature", 22));
}

#[gpui::test]
fn a_comment_sent_while_its_file_is_read_is_saved_though_put_away(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let reading = hold("comment");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("sent");
    cx.simulate_keystrokes("cmd-enter");
    // Its composer again, then Esc.
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_keystrokes("escape");
    release(reading, cx);
    let t = threads(&repo);
    assert_eq!(t.iter().map(|t| t.messages[0].text.as_str()).collect::<Vec<_>>(), ["sent"]);
    review.read_with(cx, |r, _| assert!(!r.comments.has_kept(), "nothing left to write"));
}

#[gpui::test]
fn a_comment_sent_is_saved_when_the_app_quits_first(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let _reading = hold("comment");
    let _writing = hold("write");
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("sent");
    cx.simulate_keystrokes("cmd-enter");
    // As the app quits: its windows go.
    cx.cx.update(|cx| cx.shutdown());
    let t = threads(&repo);
    assert_eq!(t.iter().map(|t| (t.messages[0].text.as_str(), t.start)).collect::<Vec<_>>(), [("sent", 22)]);
}

/// Files that git converts for its diffs: a comment's lines are counted in what is shown.
#[gpui::test]
fn comments_and_hidden_lines_of_converted_files(cx: &mut TestAppContext) {
    let text = |change: &str| format!("title\n{}", lines(40, |i| if i == 5 || i == 35 { format!("{change} {i}") } else { format!("line {i}") }));
    let repo = Fixture::new(&[(".gitattributes", "*.b diff=body\n".into(), "*.b diff=body\n".into()), ("b.ts.b", text("old"), text("new"))]);
    git(&repo.path, &["config", "diff.body.textconv", "sed 1d"]);
    for spec in [DiffSpec::merge_base("main", "feature"), DiffSpec::working_tree("main", false)] {
        let (ws, cx) = open_spec(cx, &repo.path, spec);
        let review = active(&ws, cx);
        review.update(cx, |r, cx| r.expand(0, 1, true, cx));
        comment_on(&review, cx, "b.ts.b", Side::New, (5, 5));
        cx.simulate_input("here");
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            assert!(contents(r).contains("line 20"), "{:?}", r.notice);
            let at = &r.comments.shown.last().expect("a comment").at;
            assert!(at.unchanged());
            assert_eq!(at.now.iter().find(|l| l.commented).unwrap().text, "new 5");
        });
        cx.update(|window, _| window.remove_window());
    }
}

/// The messages of comment `thread` that are drawn.
fn messages_drawn(cx: &mut VisualTestContext, thread: u32, n: u32) -> Vec<u32> {
    (1..=n).filter(|m| cx.debug_bounds(Box::leak(format!("message-{thread}-{m}").into_boxed_str())).is_some()).collect()
}

/// Comment 1 with answers by `who` (the user: none).
fn talk(repo: &Fixture, who: &[Option<&str>]) {
    leave(repo, "src/a.ts", Side::New, (22, 22), "why?");
    for (i, w) in who.iter().enumerate() {
        store(repo).reply(1, *w, &format!("answer {i}")).unwrap();
    }
}

#[gpui::test]
fn a_comment_shows_what_each_side_said_last(cx: &mut TestAppContext) {
    let (you, claude) = (None, Some("Claude"));
    let repo = repo();
    talk(&repo, &[claude, you, claude, you, you]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(messages_drawn(cx, 1, 6), [4, 5, 6], "two answers in a row are both the last");
    let h = |cx: &mut VisualTestContext| f32::from(cx.debug_bounds("comment-1").unwrap().size.height);
    let (short, at) = (h(cx), cx.debug_bounds("comment-earlier-1").unwrap());
    click(cx, "comment-earlier-1");
    assert_eq!(messages_drawn(cx, 1, 6), [1, 2, 3, 4, 5, 6]);
    assert!(h(cx) > short);
    assert_eq!(cx.debug_bounds("comment-earlier-1").unwrap(), at, "what was clicked stays where it was");
    click(cx, "comment-earlier-1");
    assert_eq!((messages_drawn(cx, 1, 6), h(cx)), (vec![4, 5, 6], short));

    // An earlier message being changed stays, also when the others are hidden.
    click(cx, "comment-earlier-1");
    cx.update(|window, cx| review.update(cx, |r, cx| r.edit_message(1, 3, window, cx)));
    cx.run_until_parked();
    click(cx, "comment-earlier-1");
    assert_eq!(messages_drawn(cx, 1, 6), [3, 4, 5, 6]);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(messages_drawn(cx, 1, 6), [4, 5, 6]);

    // The next answer takes the place of the last.
    store(&repo).reply(1, claude, "done").unwrap();
    tell(&ws, cx, &repo);
    assert_eq!(messages_drawn(cx, 1, 7), [5, 6, 7]);
}

#[gpui::test]
fn a_short_comment_hides_nothing(cx: &mut TestAppContext) {
    let repo = repo();
    talk(&repo, &[Some("Claude"), Some("Codex")]);
    let (_ws, cx) = open(cx, &repo.path);
    assert_eq!(messages_drawn(cx, 1, 3), [1, 2, 3], "agents are one side");
    assert!(cx.debug_bounds("comment-earlier-1").is_none());
}

#[gpui::test]
fn an_open_comment_folds_to_a_line(cx: &mut TestAppContext) {
    let repo = repo();
    talk(&repo, &[Some("Claude")]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let total = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.layout.total());
    let card = total(cx);
    click(cx, "comment-fold-1");
    assert!(messages_drawn(cx, 1, 2).is_empty());
    assert!(total(cx) < card);
    review.read_with(cx, |r, _| assert_eq!(r.comments.open_count(), 1, "still open"));
    // An answer doesn't open it.
    store(&repo).reply(1, Some("Claude"), "one more thing").unwrap();
    tell(&ws, cx, &repo);
    assert!(messages_drawn(cx, 1, 3).is_empty());
    click(cx, "comment-1");
    assert_eq!(messages_drawn(cx, 1, 3), [1, 2, 3]);
    // Going to it does.
    click(cx, "comment-fold-1");
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    assert_eq!(messages_drawn(cx, 1, 3), [1, 2, 3]);
}

#[gpui::test]
fn a_comment_taller_than_the_window_folds_from_its_end_too(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    leave(&repo, "src/b.ts", Side::New, (20, 20), "short");
    store(&repo).reply(1, Some("Claude"), &long_text()).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| {
        let (top, h) = r.card_top(CardId::Thread(1)).unwrap();
        top + h - r.viewport_height() / 2.
    });
    click(cx, "comment-fold-end-1");
    assert!(messages_drawn(cx, 1, 2).is_empty());
    let line = cx.debug_bounds("comment-1").expect("its line");
    review.read_with(cx, |r, _| {
        let area = r.diff_scroll.bounds();
        assert!(line.top() >= area.top() + px(r.head_h()) && line.bottom() <= area.bottom(), "in view");
    });
    click(cx, "panel-comments");
    click(cx, "comment-row-2");
    assert!(cx.debug_bounds("comment-2").is_some() && cx.debug_bounds("comment-fold-end-2").is_none(), "a short one has no need");
}

#[gpui::test]
fn folding_a_comment_keeps_the_answer_begun_in_it(cx: &mut TestAppContext) {
    let repo = repo();
    talk(&repo, &[Some("Claude")]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "comment-reply-1");
    cx.simulate_input("half a thought");
    click(cx, "comment-fold-1");
    assert!(messages_drawn(cx, 1, 2).is_empty());
    cx.update(|window, cx| assert!(review.read(cx).diff_focus.is_focused(window)));
    click(cx, "comment-1");
    click(cx, "comment-reply-1");
    assert_eq!(texts(&review, cx), ["half a thought"]);
}

#[gpui::test]
fn control_and_a_digit_change_the_panels_tab(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let panel = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.panel);
    // The second three: digits typed with shift (Slovak).
    for keys in [["ctrl-3", "ctrl-2", "ctrl-1"], ["ctrl-š", "ctrl-ľ", "ctrl-+"]] {
        for (key, shown) in keys.into_iter().zip([Panel::Comments, Panel::Commits, Panel::Files]) {
            cx.simulate_keystrokes(key);
            assert_eq!(panel(cx), shown, "{key}");
        }
    }
    // From the search field, which the comments don't have: the keys are the diff's then.
    cx.simulate_keystrokes("cmd-shift-f ctrl-3");
    cx.update(|window, cx| assert!(review.read(cx).diff_focus.is_focused(window)));
    // A hidden panel opens.
    cx.simulate_keystrokes("cmd-b");
    assert!(cx.debug_bounds("side-panel").is_none());
    cx.simulate_keystrokes("ctrl-2");
    assert!(cx.debug_bounds("side-panel").is_some());
    assert_eq!(panel(cx), Panel::Commits);
    // An answer being written keeps the keys.
    click(cx, "comment-reply-1");
    cx.simulate_input("a");
    cx.simulate_keystrokes("ctrl-3");
    cx.simulate_input("b");
    assert_eq!((panel(cx), texts(&review, cx)), (Panel::Comments, vec!["ab".to_owned()]));
}

/// The comments in the panel's list.
fn listed(cx: &mut VisualTestContext, n: u32) -> Vec<u32> {
    (1..=n).filter(|id| cx.debug_bounds(Box::leak(format!("comment-row-{id}").into_boxed_str())).is_some()).collect()
}

/// 1, 2 and 3 open (2 answered twice), 4 resolved.
fn four(repo: &Fixture) {
    leave(repo, "src/a.ts", Side::New, (22, 22), "Where does this come from?");
    leave(repo, "src/b.ts", Side::New, (20, 20), "Use `findMany` here");
    leave(repo, "src/long.ts", Side::New, (70, 72), &format!("{}needle", "Some words before it. ".repeat(40)));
    leave(repo, "src/a.ts", Side::New, (25, 25), "Is this needed?");
    let store = store(repo);
    store.reply(2, Some("Claude"), "It can't, the ids are strings").unwrap();
    store.reply(2, None, "then map them").unwrap();
    store.resolve(4, Some("Claude"), Some("Gone, it was a leftover")).unwrap();
}

#[gpui::test]
fn the_lists_sections_fold(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "panel-comments");
    assert_eq!(listed(cx, 4), [1, 2, 3, 4]);
    let at = cx.debug_bounds("comments-resolved").unwrap();
    click(cx, "comments-resolved");
    assert_eq!(listed(cx, 4), [1, 2, 3]);
    assert_eq!(cx.debug_bounds("comments-resolved").unwrap(), at, "its line stays");
    click(cx, "comments-open");
    assert!(listed(cx, 4).is_empty());
    click(cx, "comments-resolved");
    click(cx, "comments-open");
    assert_eq!(listed(cx, 4), [1, 2, 3, 4]);
}

/// The comments in the panel's list, from the top.
fn in_order(cx: &mut VisualTestContext, n: u32) -> Vec<u32> {
    let mut at: Vec<(gpui::Pixels, u32)> = (1..=n).filter_map(|id| cx.debug_bounds(Box::leak(format!("comment-row-{id}").into_boxed_str())).map(|b| (b.top(), id))).collect();
    at.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    at.into_iter().map(|(_, id)| id).collect()
}

#[gpui::test]
fn the_newest_comments_come_first_unless_the_oldest_are_chosen(cx: &mut TestAppContext) {
    let repo = repo();
    // Unanswered, so the times on their cards are when they were written (the same second or not).
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Where does this come from?");
    leave(&repo, "src/b.ts", Side::New, (20, 20), "Use `findMany` here");
    leave(&repo, "src/long.ts", Side::New, (70, 72), "Some words");
    leave(&repo, "src/a.ts", Side::New, (25, 25), "Is this needed?");
    store(&repo).resolve(4, Some("Claude"), None).unwrap();
    let (_ws, cx) = open(cx, &repo.path);
    let (field, funnel) = (cx.debug_bounds("search-field").unwrap(), cx.debug_bounds("filter-files").unwrap());
    click(cx, "panel-comments");
    assert_eq!(in_order(cx, 4), [3, 2, 1, 4], "the open ones, then the resolved");
    // Where the files' search and funnel are: nothing moves from tab to tab.
    let (search, order) = (cx.debug_bounds("comment-search").unwrap(), cx.debug_bounds("comment-order").unwrap());
    assert_eq!((search.left(), search.right(), order), (field.left(), field.right(), funnel));
    click(cx, "comment-order");
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert_eq!(in_order(cx, 4), [1, 2, 3, 4]);
    assert!(cx.update(|_, cx| crate::settings::settings(cx).oldest_comments_first), "kept");
    assert_eq!((cx.debug_bounds("comment-search"), cx.debug_bounds("comment-order")), (Some(search), Some(order)));
    // Searched for, they are in that order too.
    cx.simulate_keystrokes("ctrl-3");
    cx.simulate_input("src/");
    cx.run_until_parked();
    assert_eq!(in_order(cx, 4), [1, 2, 3, 4]);
    click(cx, "comment-order");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(in_order(cx, 4), [3, 2, 1, 4]);
    // Its button closes the menu too: the keys pick nothing then.
    click(cx, "comment-order");
    click(cx, "comment-order");
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert_eq!(in_order(cx, 4), [3, 2, 1, 4]);
}

#[gpui::test]
fn comments_are_searched_by_their_words_files_and_numbers(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (_ws, cx) = open(cx, &repo.path);
    cx.simulate_keystrokes("ctrl-3");
    click(cx, "comments-resolved");
    // ⌃3 once more: the field has the keys.
    cx.simulate_keystrokes("ctrl-3");
    let mut search = |query: &str| {
        cx.simulate_keystrokes("cmd-a backspace");
        cx.simulate_input(query);
        cx.run_until_parked();
        listed(cx, 4)
    };
    assert_eq!(search("WHERE does"), [1], "whatever the case");
    assert_eq!(search("use findmany here"), [2], "as shown, without backticks");
    assert_eq!(search("strings"), [2], "in an answer that isn't the last");
    assert_eq!(search("needle"), [3], "far into a message");
    assert_eq!(search("leftover"), [4], "among the folded ones too, in their answers");
    assert_eq!(search("a.ts"), [1, 4]);
    assert_eq!(search("a.ts:22"), [1]);
    assert_eq!(search("src/a.ts:22"), [1]);
    assert_eq!(search("src/"), [1, 2, 3, 4]);
    assert_eq!(search("#3"), [3]);
    assert_eq!(search("nowhere"), Vec::<u32>::new());
    assert_eq!(search("  "), [1, 2, 3], "nothing is searched for: the folded ones stay so");
}

#[gpui::test]
fn enter_goes_through_the_comments_found(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("ctrl-3 ctrl-3");
    cx.simulate_input("a.ts");
    let current = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.comments.current);
    for (key, id) in [("enter", 1), ("enter", 4), ("enter", 1), ("shift-enter", 4)] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_eq!(current(cx), Some(id), "{key}");
        assert!(cx.debug_bounds(Box::leak(format!("comment-{id}").into_boxed_str())).is_some(), "shown in the diff");
    }
    // Esc gives the keys to the diff; the list stays as it was searched.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(listed(cx, 4), [1, 4]);
    cx.simulate_keystrokes("ctrl-3 cmd-a");
    cx.simulate_input("#2");
    assert_eq!(listed(cx, 4), [2]);
    click(cx, "clear-comment-search");
    assert_eq!(listed(cx, 4), [1, 2, 3, 4]);
    // The field goes with its tab: the keys are the diff's.
    cx.simulate_keystrokes("ctrl-3 ctrl-1");
    cx.update(|window, cx| assert!(review.read(cx).diff_focus.is_focused(window)));
    // One that stays keeps them.
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("a2");
    cx.simulate_keystrokes("ctrl-2");
    cx.simulate_input("0");
    cx.simulate_keystrokes("ctrl-1");
    cx.simulate_input("c");
    review.read_with(cx, |r, cx| assert_eq!((r.search_input.read(cx).value().to_string().as_str(), r.comments.drafts.len()), ("a20c", 0)));
}

/// Where message `m` of comment `thread` is drawn, and the part of the view the file's header
/// and the buttons over the diff leave free.
fn message_in_view(review: &Entity<Review>, cx: &mut VisualTestContext, thread: u32, m: u32) -> (gpui::Bounds<gpui::Pixels>, f32, f32) {
    let at = cx.debug_bounds(Box::leak(format!("message-{thread}-{m}").into_boxed_str())).unwrap_or_else(|| panic!("message {m} isn't drawn"));
    let (top, bottom) = review.read_with(cx, |r, _| {
        let area = r.diff_scroll.bounds();
        (f32::from(area.top()) + r.head_h(), f32::from(area.bottom()) - crate::diff_pane::TOOLS_CLEAR)
    });
    (at, top, bottom)
}

#[track_caller]
fn assert_in_view(review: &Entity<Review>, cx: &mut VisualTestContext, thread: u32, m: u32) {
    let (at, top, bottom) = message_in_view(review, cx, thread, m);
    assert!(f32::from(at.top()) >= top && f32::from(at.bottom()) <= bottom, "message {m}: {at:?}, the view is {top}–{bottom}");
}

/// A comment on `src/a.ts` whose conversation is taller than the window: 12 messages, the user's
/// and the agent's in turn, the last three the agent's.
pub(super) fn long_talk(repo: &Fixture) {
    leave(repo, "src/a.ts", Side::New, (22, 22), "why?");
    for i in 2..=12 {
        let who = (i % 2 == 0 || i > 10).then_some("Claude");
        store(repo).reply(1, who, &format!("answer {i}\n{}", lines(6, |l| format!("line {l} of it")).trim_end())).unwrap();
    }
}

#[gpui::test]
fn a_click_on_a_listed_comment_goes_to_what_was_said_last(cx: &mut TestAppContext) {
    let repo = repo();
    long_talk(&repo);
    leave(&repo, "src/b.ts", Side::New, (20, 20), "short");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    assert_in_view(&review, cx, 1, 12);
    let reply = cx.debug_bounds("comment-reply-1").expect("its buttons");
    let (_, _, bottom) = message_in_view(&review, cx, 1, 12);
    assert!(f32::from(reply.bottom()) <= bottom, "with the button that answers it: {reply:?}");
    // In view already: nothing moves.
    let y = review.read_with(cx, |r, _| r.scroll_y());
    click(cx, "comment-row-1");
    review.read_with(cx, |r, _| assert_eq!(r.scroll_y(), y));
    // A short one is shown with its line, a third down the view.
    click(cx, "comment-row-2");
    assert_in_view(&review, cx, 2, 1);
    review.read_with(cx, |r, _| {
        let row = under(r, CardId::Thread(2)).unwrap();
        let (line, view) = (r.shown.layout.top(row) - r.scroll_y() - r.head_h(), r.viewport_height() - r.head_h());
        assert!((line - view / 3.).abs() < 1., "its line is at {line} of {view}");
    });
    // From below too.
    scroll_to(&review, cx, |r| r.shown.layout.total());
    click(cx, "comment-row-1");
    assert_in_view(&review, cx, 1, 12);
}

#[gpui::test]
fn a_last_message_taller_than_the_window_is_shown_from_its_start(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    store(&repo).reply(1, Some("Claude"), &long_text()).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    let (at, top, bottom) = message_in_view(&review, cx, 1, 2);
    assert!(f32::from(at.size.height) > bottom - top);
    assert!((top..top + 30.).contains(&f32::from(at.top())), "{at:?}, the view starts at {top}");
}

#[gpui::test]
fn the_last_message_is_gone_to_wherever_its_comment_is(cx: &mut TestAppContext) {
    let repo = repo();
    long_talk(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    // Folded to a line, in a folded file.
    click(cx, "comment-fold-1");
    review.update(cx, |r, cx| {
        let a = file_index(r, "src/a.ts");
        r.toggle_fold(a, cx);
    });
    cx.run_until_parked();
    click(cx, "comment-row-1");
    assert_in_view(&review, cx, 1, 12);
    // In split view, then one file at a time.
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |_| 0.);
    click(cx, "comment-row-1");
    assert_in_view(&review, cx, 1, 12);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |_| 0.);
    click(cx, "comment-row-1");
    assert_in_view(&review, cx, 1, 12);
}

#[gpui::test]
fn a_jump_that_cant_be_made_isnt_made_later(cx: &mut TestAppContext) {
    let repo = repo();
    long_talk(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let hide = |kinds: &[crate::file_mark::Kind], cx: &mut gpui::App| crate::settings::update(cx, |s| s.hidden_files = kinds.to_vec());
    cx.update(|_, cx| {
        review.update(cx, |r, cx| r.go_to_message(1, 12, cx));
        // Its file is gone from the diff before the next frame.
        hide(&[crate::file_mark::Kind::Code], cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| hide(&[], cx));
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| r.scroll_y()), 0.);
}

#[gpui::test]
fn a_message_cancels_an_earlier_commit_switch(cx: &mut TestAppContext) {
    let repo = repo();
    long_talk(&repo);
    write(&repo, "src/b.ts", "second\n");
    git(&repo.path, &["commit", "-qam", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    let held = hold("select");
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    click(cx, "comment-row-1");
    assert_in_view(&review, cx, 1, 12);
    release(held, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::All, Selection::All)));
    assert_in_view(&review, cx, 1, 12);
}

/// The messages of comment `thread` that are listed in the panel.
fn messages_listed(cx: &mut VisualTestContext, thread: u32, n: u32) -> Vec<u32> {
    (1..=n).filter(|m| cx.debug_bounds(Box::leak(format!("comment-row-message-{thread}-{m}").into_boxed_str())).is_some()).collect()
}

#[gpui::test]
fn a_listed_comment_opens_to_all_its_messages_and_goes_to_each(cx: &mut TestAppContext) {
    use crate::flash::On;
    let repo = repo();
    long_talk(&repo);
    leave(&repo, "src/b.ts", Side::New, (20, 20), "nobody answered");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    assert_eq!(messages_listed(cx, 1, 12), [1, 12], "the comment and the last answer");
    assert!(cx.debug_bounds("comment-row-more-2").is_none(), "nothing more to list");
    // What unfolds them is a line of its own, between the comment and its answers.
    let [text, line, last] = ["comment-row-message-1-1", "comment-row-more-1", "comment-row-message-1-12"].map(|n| cx.debug_bounds(n).unwrap());
    assert!(text.bottom() < line.top() && line.bottom() <= last.top(), "{text:?} {line:?} {last:?}");
    let (y, more) = (review.read_with(cx, |r, _| r.scroll_y()), cx.debug_bounds("comment-row-more-1").unwrap());
    click(cx, "comment-row-more-1");
    assert_eq!(messages_listed(cx, 1, 12), Vec::from_iter(1..=12));
    assert_eq!(cx.debug_bounds("comment-row-more-1").unwrap(), more, "what was clicked stays where it was");
    assert!(cx.debug_bounds("comment-row-message-1-2").unwrap().top() >= more.bottom(), "the earlier ones are under it");
    review.read_with(cx, |r, _| assert_eq!((r.scroll_y(), r.comments.current), (y, None), "it goes nowhere"));
    assert!(messages_drawn(cx, 1, 12).iter().all(|&m| m >= 9), "the diff's card is as it was");

    for m in [3, 12, 1, 7, 11, 2] {
        click(cx, Box::leak(format!("comment-row-message-1-{m}").into_boxed_str()));
        assert_in_view(&review, cx, 1, m);
        review.read_with(cx, |r, _| {
            assert_eq!((r.comments.current, r.comments.current_message), (Some(1), Some(m)));
            assert!(r.comments.is_whole(1), "the earlier ones show once one of them is gone to");
            assert_eq!(r.shown.flash.as_ref().map(|f| f.on), Some(On::Message(1, m)));
        });
    }
    // The card around them still goes to the last one.
    click(cx, "comment-row-time-1");
    assert_in_view(&review, cx, 1, 12);
    click(cx, "comment-row-more-1");
    assert_eq!(messages_listed(cx, 1, 12), [1, 12]);
}

#[gpui::test]
fn a_comment_with_one_answer_has_nothing_to_unfold(cx: &mut TestAppContext) {
    let repo = repo();
    talk(&repo, &[Some("Claude")]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    assert_eq!(messages_listed(cx, 1, 2), [1, 2]);
    assert!(cx.debug_bounds("comment-row-more-1").is_none());
    // Wherever it is clicked, it goes to what was said last.
    for m in ["comment-row-message-1-1", "comment-row-message-1-2"] {
        click(cx, m);
        review.read_with(cx, |r, _| assert_eq!((r.comments.current, r.comments.current_message), (Some(1), Some(2))));
    }
}

#[gpui::test]
fn a_message_that_shows_anyway_leaves_the_earlier_ones_hidden(cx: &mut TestAppContext) {
    let repo = repo();
    talk(&repo, &[Some("Claude"), None, Some("Claude")]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    click(cx, "comment-row-1");
    click(cx, "comment-row-more-1");
    click(cx, "comment-row-message-1-3");
    assert_eq!(messages_drawn(cx, 1, 4), [3, 4]);
    click(cx, "comment-row-message-1-2");
    assert_eq!(messages_drawn(cx, 1, 4), [1, 2, 3, 4]);
    assert_in_view(&review, cx, 1, 2);
}

#[gpui::test]
fn a_search_in_the_comments_goes_to_the_message_found(cx: &mut TestAppContext) {
    let repo = repo();
    long_talk(&repo);
    four(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("ctrl-3 ctrl-3");
    cx.simulate_input("answer 4");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_in_view(&review, cx, 1, 4);
    assert_eq!(messages_listed(cx, 1, 12), [1, 4]);
    // The others unfold around it.
    let more = cx.debug_bounds("comment-row-more-1").unwrap();
    click(cx, "comment-row-more-1");
    assert_eq!((messages_listed(cx, 1, 12), cx.debug_bounds("comment-row-more-1").unwrap()), (Vec::from_iter(1..=12), more));
    click(cx, "comment-row-more-1");
    click(cx, "comment-search");
    // By its number: the last message.
    cx.simulate_keystrokes("cmd-a backspace");
    cx.simulate_input("#1");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_in_view(&review, cx, 1, 12);
    // A resolved one, found by its only answer: there is no more of it.
    cx.simulate_keystrokes("cmd-a backspace");
    cx.simulate_input("leftover");
    cx.run_until_parked();
    assert_eq!(messages_listed(cx, 4, 2), [1, 2]);
    assert!(cx.debug_bounds("comment-row-more-4").is_none());
}

#[gpui::test]
fn a_resolved_comment_lists_its_messages_too(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    assert_eq!(messages_listed(cx, 4, 2), [1]);
    let more = cx.debug_bounds("comment-row-more-4").unwrap();
    click(cx, "comment-row-more-4");
    assert_eq!((messages_listed(cx, 4, 2), cx.debug_bounds("comment-row-more-4").unwrap()), (vec![1, 2], more));
    click(cx, "comment-row-message-4-2");
    assert_in_view(&review, cx, 4, 2);
}

#[gpui::test]
fn the_list_scrolls_to_the_comment_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    for i in 1..=30 {
        leave(&repo, "src/long.ts", Side::New, (i, i), &format!("number {i}"));
    }
    let (_ws, cx) = open(cx, &repo.path);
    cx.simulate_keystrokes("ctrl-3 ctrl-3 shift-enter");
    cx.run_until_parked();
    // The newest first: the oldest is the last.
    let (card, panel) = (cx.debug_bounds("comment-row-1").expect("the last one"), cx.debug_bounds("side-panel").unwrap());
    assert!(card.bottom() <= panel.bottom() && card.top() > panel.top());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (card, field) = (cx.debug_bounds("comment-row-30").expect("the first one"), cx.debug_bounds("comment-search").unwrap());
    assert!(card.top() >= field.bottom());
}

#[gpui::test]
fn the_diff_is_where_it_was_after_a_commit(cx: &mut TestAppContext) {
    let repo = repo();
    // Its card, above what is read, is there for the whole comparison only once it was read.
    leave(&repo, "src/a.ts", Side::New, (22, 22), &lines(30, |i| format!("said {i}\n")));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let (card, below) = review.read_with(cx, |r, _| (row_of(r, "src/a.ts", 22), row_of(r, "src/b.ts", 21)));
    // At a line under the card, then in the middle of the card.
    for (row, into) in [(below, 5.), (card, 300.)] {
        review.update(cx, |r, cx| {
            r.set_scroll_y(r.shown.layout.top(row) - r.head_h() + into);
            cx.notify();
        });
        cx.run_until_parked();
        let at = |r: &Review| (r.top_row(), r.shown.layout.top(r.top_row()) - r.scroll_y());
        let before = review.read_with(cx, |r, _| at(r));
        assert_eq!(before.0, row);
        review.update(cx, |r, cx| r.select(nth(r, 0), cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), r.scroll_y()), (nth(r, 0), 0.)));
        review.update(cx, |r, cx| r.select(Selection::All, cx));
        review.read_with(cx, |r, _| assert_eq!(at(r), before, "at once"));
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!(at(r), before, "and once the comments are read again"));
    }
}

/// A comment saved while what is shown can't be told to be of a branch (another checked out
/// since, the repository not read again yet): it is saved, on the branch it was begun on.
#[gpui::test]
fn a_comment_saved_while_a_checkout_is_read_is_saved(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("begun on feature");
    git(&repo.path, &["checkout", "-q", "main"]);
    let held = hold("info");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("main", false), cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        let id = r.comments.drafts[0].id;
        r.save_draft(id, cx)
    });
    cx.run_until_parked();
    release(held, cx);
    let saved: Vec<_> = threads(&repo).iter().map(|t| (t.branch.clone(), t.messages[0].text.clone())).collect();
    assert_eq!(saved, [("feature".to_owned(), "begun on feature".to_owned())]);
    review.read_with(cx, |r, _| assert!(r.comments.drafts.is_empty()));
}

/// Text closed with Esc in a tab closed then: the other tabs of its branch have it.
#[gpui::test]
fn text_put_away_in_a_tab_closed_since_is_in_the_others(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    comment_on(&first, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("mine");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(first.read(cx).tab_spec(cx), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    ws.update_in(cx, |w, window, cx| w.close_tab(0, window, cx));
    cx.run_until_parked();
    comment_on(&second, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&second, cx), ["mine"]);
}

/// Text closed with Esc in a tab that shows another branch in its place: a tab of its own branch
/// has it.
#[gpui::test]
fn text_put_away_in_a_tab_given_another_branch_is_in_a_tab_of_its_own(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["branch", "other", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("mine");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let common = review.read_with(cx, |r, _| r.info.as_ref().unwrap().common_dir.clone());
    let show = |cx: &mut VisualTestContext, branch: &str, new_tab: bool| {
        let spec = TabSpec { path: repo.path.clone(), branch: Some(branch.into()), ..TabSpec::default() };
        let key = crate::workspace::FeatureKey { repo: common.clone(), worktree: None, branch: branch.into() };
        cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, Some(key), new_tab, false, window, cx)));
        cx.run_until_parked();
        active(&ws, cx)
    };
    show(cx, "other", false);
    ws.read_with(cx, |w, _| assert_eq!(w.tabs.len(), 1, "in its place"));
    let feature = show(cx, "feature", true);
    comment_on(&feature, cx, "src/a.ts", Side::New, (22, 22));
    assert_eq!(texts(&feature, cx), ["mine"]);
}

/// Everything a message can have in it.
pub(super) const RICH: &str = "## Why it is built by hand\n\nThere are **two reasons**, see [the docs](https://example.com/a):\n\n1. `warnings` has no `toString()`, so joining it gives `[object Object]`, which nobody can read in a terminal of the usual width\n2. each needs a frame:\n   - one\n   - two\n\n```ts\nconst messages = warnings.map(\n\t(warning) => `${warning.message}` + generateCodeFrame(css, warning.loc) + somethingLongEnoughToWrap,\n)\n```\n\n> Said before,\n> on two lines.\n>\n> - and a list\n\n| File | Lines | Why |\n|:--|--:|---|\n| `css.ts` | 12 | the warnings are joined here and nowhere else, as it was before the change |\n| `utils.ts` | 1,204 | same |\n\n- [x] covered\n- [ ] not covered\n\n---\n\nDone.";

/// A message is as high as it was measured, at any width: nothing under it moves once it is drawn.
#[gpui::test]
fn a_message_with_everything_in_it_is_as_high_as_measured(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), RICH);
    store(&repo).reply(1, Some("Claude"), RICH).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for w in [1440., 1000., 760.] {
        cx.simulate_resize(size(px(w), px(3000.)));
        cx.run_until_parked();
        scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/a.ts", 22)));
        cx.run_until_parked();
        let spans = cx.update(|window, cx| review.update(cx, |r, cx| r.message_spans(1, window, cx))).expect("shown");
        for (id, from, to) in spans {
            let drawn = cx.debug_bounds(Box::leak(format!("message-1-{id}").into_boxed_str())).expect("drawn");
            assert!((f32::from(drawn.size.height) - (to - from)).abs() < 0.6, "message {id} at {w}: measured {}, drawn {}", to - from, drawn.size.height);
        }
    }
}

/// Each link of a message is its own: pressed and let go on it, it opens its page.
#[gpui::test]
fn a_link_in_a_message_opens_its_page(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "See [the docs](https://a.example) and then [the fix, which is told of with so many words that it has to go on in the next row, or in more of them](https://b.example)");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_resize(size(px(760.), px(900.)));
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/a.ts", 22)));
    let [docs, fix, more] = ["message-link-0-0", "message-link-1-0", "message-link-1-1"].map(|n| cx.debug_bounds(n).unwrap_or_else(|| panic!("no {n}")).center());
    let press = |cx: &mut VisualTestContext, at, button, up| {
        cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
        cx.simulate_event(gpui::MouseDownEvent { position: at, button, modifiers: gpui::Modifiers::default(), click_count: 1, first_mouse: false });
        cx.simulate_mouse_move(up, button, gpui::Modifiers::default());
        cx.simulate_event(gpui::MouseUpEvent { position: up, button, modifiers: gpui::Modifiers::default(), click_count: 1 });
        cx.run_until_parked();
    };
    let left = gpui::MouseButton::Left;
    press(cx, docs, gpui::MouseButton::Right, docs);
    press(cx, docs, left, fix);
    let away = gpui::point(docs.x, docs.y + px(200.));
    press(cx, docs, left, away);
    press(cx, away, left, docs);
    assert_eq!(cx.opened_url(), None, "none of these is a click on it");
    press(cx, docs, left, docs);
    assert_eq!(cx.opened_url().as_deref(), Some("https://a.example"));
    press(cx, more, left, more);
    assert_eq!(cx.opened_url().as_deref(), Some("https://b.example"), "in its second row too");
}

/// What is being written: a reply to that comment, or a comment on that line of the new side.
fn writing(review: &Entity<Review>, cx: &mut VisualTestContext) -> Option<(Option<u32>, Option<u32>)> {
    review.read_with(cx, |r, _| {
        assert!(r.comments.drafts.len() < 2, "one at a time");
        r.comments.drafts.first().map(|d| match d.on() {
            DraftOn::Reply { thread, .. } => (Some(*thread), None),
            DraftOn::New(on) => match on.at.place {
                Some(Place::Lines { end, .. }) => (None, Some(end)),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
    })
}

/// Moves the pointer to `at`, as a hand does: over what is on the way.
fn move_to(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>) {
    for by in [20., 10., 0.] {
        cx.simulate_mouse_move(at + gpui::point(px(by), px(0.)), None, gpui::Modifiers::default());
    }
    cx.run_until_parked();
}

pub(super) fn on_line(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str, no: u32) -> gpui::Point<gpui::Pixels> {
    review.read_with(cx, |r, _| {
        let y = r.shown.layout.top(row_of(r, path, no)) - r.scroll_y() + 5.;
        r.diff_scroll.bounds().origin + gpui::point(px(r.code_x0(SelSide::Unified) + 40.), px(y))
    })
}

/// C and ⇧C are about the comment the pointer is on, open or folded.
#[gpui::test]
fn the_keys_answer_and_resolve_the_comment_pointed_at(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let open = |id: u32| threads(&repo).iter().find(|t| t.id == id).unwrap().is_open();
    for split in [false, true] {
        ws.update(cx, |w, cx| w.set_split(split, cx));
        cx.run_until_parked();
        focus_diff(&review, cx);
        // An open one, and the resolved one, which is one line.
        for id in [1, 4] {
            let at = cx.debug_bounds(Box::leak(format!("comment-{id}").into_boxed_str())).unwrap();
            move_to(cx, at.origin + gpui::point(px(60.), px(12.)));
            cx.simulate_keystrokes("c");
            cx.run_until_parked();
            assert_eq!(writing(&review, cx), Some((Some(id), None)), "split: {split}");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert_eq!(writing(&review, cx), None);
        }
        let at = cx.debug_bounds("comment-1").unwrap();
        move_to(cx, at.origin + gpui::point(px(60.), px(12.)));
        for now in [false, true] {
            cx.simulate_keystrokes("shift-c");
            cx.run_until_parked();
            assert_eq!(open(1), now, "split: {split}");
        }
        assert!(!open(4));
        // Beside a card is no comment's.
        let line = on_line(&review, cx, "src/a.ts", 22);
        move_to(cx, line);
        cx.simulate_keystrokes("shift-c");
        cx.run_until_parked();
        assert!(open(1) && review.read_with(cx, |r, _| r.notice.is_some()));
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        assert_eq!(writing(&review, cx).map(|w| w.0), Some(None));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

/// Gone to a comment by key or from the list, the keys are about that one, wherever the pointer
/// was left, until it is moved over the diff.
#[gpui::test]
fn the_keys_answer_and_resolve_the_comment_gone_to(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    store(&repo).reply(1, Some("Claude"), "From the config").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let open = |id: u32| threads(&repo).iter().find(|t| t.id == id).unwrap().is_open();
    focus_diff(&review, cx);
    let line = on_line(&review, cx, "src/a.ts", 22);
    move_to(cx, line);
    for (keys, id) in [("u", 1), ("m", 2), ("m", 3)] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| r.comments.current), Some(id), "{keys}");
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        assert_eq!(writing(&review, cx), Some((Some(id), None)), "{keys}");
        cx.simulate_input("said");
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
        for now in [false, true] {
            cx.simulate_keystrokes("shift-c");
            cx.run_until_parked();
            assert_eq!(open(id), now, "{keys}");
        }
    }
    // At once, the view still on its way there.
    scroll_to(&review, cx, |_| 0.);
    cx.simulate_keystrokes("shift-m shift-m m c");
    cx.run_until_parked();
    assert_eq!(writing(&review, cx), Some((Some(2), None)));
    cx.simulate_keystrokes("escape m");
    cx.run_until_parked();
    // Out of sight, it is gone back to before it is resolved; C is about the line under the pointer.
    scroll_to(&review, cx, |_| 0.);
    assert!(cx.debug_bounds("comment-3").is_none());
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(writing(&review, cx).map(|w| w.0), Some(None));
    cx.simulate_keystrokes("escape shift-c");
    cx.run_until_parked();
    assert!(open(3) && cx.debug_bounds("comment-3").is_some());
    cx.simulate_keystrokes("shift-c");
    cx.run_until_parked();
    assert!(!open(3));
    cx.simulate_keystrokes("shift-c");
    // From the list.
    cx.simulate_keystrokes("ctrl-3");
    cx.run_until_parked();
    click(cx, "comment-row-1");
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(writing(&review, cx), Some((Some(1), None)));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    // Moved, the pointer says what they are about.
    let line = on_line(&review, cx, "src/a.ts", 22);
    move_to(cx, line);
    cx.simulate_keystrokes("shift-c");
    cx.run_until_parked();
    assert!(open(1));
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(writing(&review, cx), Some((None, Some(22))));
}

/// The comment gone to comes before text selected earlier; text selected since comes before it.
#[gpui::test]
fn c_answers_the_comment_gone_to_though_text_is_selected(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let word = |cx: &mut VisualTestContext, no: u32| {
        let at = on_line(&review, cx, "src/a.ts", no) - gpui::point(px(30.), px(0.));
        for click_count in [1, 2] {
            cx.simulate_event(gpui::MouseDownEvent { position: at, click_count, button: gpui::MouseButton::Left, ..Default::default() });
            cx.simulate_event(gpui::MouseUpEvent { position: at, click_count, button: gpui::MouseButton::Left, ..Default::default() });
        }
        cx.run_until_parked();
        assert!(review.read_with(cx, |r, _| r.shown.text_sel.is_some()));
    };
    word(cx, 24);
    cx.simulate_keystrokes("m c");
    cx.run_until_parked();
    let id = review.read_with(cx, |r, _| r.comments.current);
    assert_eq!(writing(&review, cx), Some((id, None)));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| r.held_comment()), id);
    // Not moved, the pointer says nothing: the click does.
    word(cx, 24);
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(writing(&review, cx), Some((None, Some(24))));
}

/// Scrolled away from the comment gone to, both keys are about the one now under the pointer.
#[gpui::test]
fn both_keys_are_about_the_comment_under_the_pointer_once_the_other_is_gone(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let at = cx.debug_bounds("comment-1").unwrap().origin + gpui::point(px(60.), px(12.));
    move_to(cx, at);
    let y = review.read_with(cx, |r, _| r.scroll_y());
    cx.simulate_keystrokes("m m");
    cx.run_until_parked();
    let gone_to = review.read_with(cx, |r, _| r.comments.current);
    assert_ne!(gone_to, Some(1));
    scroll_to(&review, cx, |_| y);
    assert!(!review.read_with(cx, |r, cx| r.comment_in_view(gone_to.unwrap(), cx)), "off the screen");
    cx.simulate_keystrokes("shift-c");
    cx.run_until_parked();
    assert!(!threads(&repo).iter().find(|t| t.id == 1).unwrap().is_open());
    assert_eq!(review.read_with(cx, |r, _| r.scroll_y()), y);
}

/// The command answers the comment gone to also where its card isn't drawn: it is gone back to.
#[gpui::test]
fn the_reply_command_goes_back_to_the_comment(cx: &mut TestAppContext) {
    let repo = repo();
    four(&repo);
    write(&repo, "src/b.ts", "other\n");
    git(&repo.path, &["commit", "-q", "-am", "without the lines"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let folded = |r: &mut Review, cx: &mut gpui::Context<Review>| r.set_all_folded(true, cx);
    let commit = |r: &mut Review, cx: &mut gpui::Context<Review>| r.select(nth(r, 1), cx);
    for away in [folded as fn(&mut Review, &mut gpui::Context<Review>), commit] {
        cx.simulate_keystrokes("m");
        cx.run_until_parked();
        let id = review.read_with(cx, |r, _| r.held_comment()).unwrap();
        review.update(cx, away);
        cx.run_until_parked();
        review.update_in(cx, |r, window, cx| crate::palette::Command::Reply.run(r, window, cx));
        cx.run_until_parked();
        assert_eq!(writing(&review, cx), Some((Some(id), None)));
        cx.simulate_input("typed");
        assert_eq!(review.read_with(cx, |r, cx| r.comments.reply_to(id).unwrap().input.read(cx).value().to_string()), "typed");
        cx.simulate_keystrokes("cmd-a backspace escape");
        cx.run_until_parked();
    }
}

/// A file named in full is that one, whichever changed file is called like it; a name with spaces
/// is one in code, and so are those with nothing but a sign between them.
#[gpui::test]
fn a_place_named_in_full_is_that_file(cx: &mut TestAppContext) {
    let same = || lines(30, |i| format!("s{i}"));
    let changed = || (same(), lines(30, |i| if i == 3 { "new".into() } else { format!("s{i}") }));
    let ((a, b), (c, d), (e, f)) = (changed(), changed(), changed());
    let repo = Fixture::new(&[("src/a.ts", a, b), ("lib/src/x.ts", c, d), ("src/x.ts", same(), same()), ("docs/My notes.md", e, f), ("Makefile", same(), same())]);
    let root = repo.path.canonicalize().unwrap();
    leave(&repo, "src/a.ts", Side::New, (3, 3), "why?");
    let answer = format!("`src/x.ts:9`, `{}/src/x.ts:9`, lib/src/x.ts:3, `docs/My notes.md:3`, `make -f Makefile:12`, `src/a.ts:3`/`src/x.ts:4`, at 10:30", root.display());
    store(&repo).reply(1, Some("Claude"), &answer).unwrap();
    let held = hold("mentions");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let to = |cx: &mut VisualTestContext, path: &str| review.read_with(cx, |r, _| r.mentioned(path));
    // Until all the files are listed, not the other one.
    assert_eq!((to(cx, "src/x.ts"), to(cx, "lib/src/x.ts").as_deref()), (None, Some("lib/src/x.ts")));
    release(held, cx);
    cx.run_until_parked();
    assert_eq!(to(cx, "src/x.ts").as_deref(), Some("src/x.ts"));
    assert_eq!(to(cx, &format!("{}/src/x.ts", root.display())).as_deref(), Some("src/x.ts"));
    assert_eq!(to(cx, &format!("{}/x.ts", root.display())), None, "from the root it is all of it");
    let shown = |cx: &mut VisualTestContext, n: usize| cx.debug_bounds(Box::leak(format!("message-link-{n}-0").into_boxed_str())).is_some();
    let go = |cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.go_to_message(1, 2, cx));
        cx.run_until_parked();
    };
    go(cx);
    assert!(shown(cx, 6) && !shown(cx, 7), "all but the hour");
    for (link, path, line) in [(3, "docs/My notes.md", 3), (0, "src/x.ts", 9)] {
        go(cx);
        click(cx, Box::leak(format!("message-link-{link}-0").into_boxed_str()));
        active(&ws, cx).read_with(cx, |r, _| {
            assert_eq!(r.file.as_ref().map(|f| f.path.as_str()), (path == "src/x.ts").then_some(path));
            assert!(on_screen(r, row_of(r, path, line)), "{path}");
        });
    }
}

/// Going to an answer shows the lines it is about with it, when there is room for both, however
/// much is between them.
#[gpui::test]
fn an_answer_gone_to_is_shown_with_its_lines(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (5, 5), "first");
    leave(&repo, "src/long.ts", Side::New, (40, 46), lines(6, |i| format!("the question goes on, {i}")).trim_end());
    store(&repo).reply(2, Some("Claude"), "changed as you say\n\nand checked").unwrap();
    // The lines changed since: the card has what they were.
    write(&repo, "src/long.ts", &lines(80, |i| if (40..=46).contains(&i) { format!("other {i}") } else { format!("l{i}") }));
    git(&repo.path, &["commit", "-qam", "Address the comment"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for split in [false, true] {
        ws.update(cx, |w, cx| w.set_split(split, cx));
        for from in ["the start", "the end", "its answer alone"] {
            scroll_to(&review, cx, |r| match from {
                "the start" => 0.,
                "the end" => r.max_scroll(),
                // As far down as it is still in view.
                _ => r.card_top(CardId::Thread(2)).map(|(top, h)| top + h - 160.).unwrap(),
            });
            review.update(cx, |r, _| r.comments.current = None);
            focus_diff(&review, cx);
            cx.simulate_keystrokes("shift-m");
            cx.run_until_parked();
            assert_in_view(&review, cx, 2, 2);
            review.read_with(cx, |r, _| {
                let line = r.shown.layout.top(row_of(r, "src/long.ts", 40)) - r.scroll_y();
                assert!(line >= r.head_h() && line < r.viewport_height() / 3. + 1., "split: {split}, from {from}: the lines are at {line}");
            });
        }
    }
}

/// A place an answer tells is a link to it, if it is in one file: a changed one, or another.
#[gpui::test]
fn a_place_in_an_answer_is_gone_to(cx: &mut TestAppContext) {
    let same = lines(90, |i| format!("s{i}"));
    let long = |w: &str| lines(200, |i| if i == 150 { w.to_owned() } else { format!("l{i}") });
    let repo = Fixture::new(&[
        ("src/a.ts", lines(20, |i| format!("a{i}")), lines(20, |i| if i == 3 { "new".into() } else { format!("a{i}") })),
        ("src/long.ts", long("old"), long("new")),
        ("src/same.ts", same.clone(), same.clone()),
        ("one/twice.ts", same.clone(), same.clone()),
        ("two/twice.ts", same.clone(), same),
    ]);
    leave(&repo, "src/a.ts", Side::New, (3, 3), "why?");
    let answer = "See `long.ts:150`, src/same.ts:70 and [a](https://a.b/c.ts:1), not twice.ts:3, gone.ts:4 or long.ts\n\n| where |\n|---|\n| **long.ts:100-120** |";
    store(&repo).reply(1, Some("Claude"), answer).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext, n: usize| cx.debug_bounds(Box::leak(format!("message-link-{n}-0").into_boxed_str())).is_some();
    // The page, and the two places in the text; the one in the table is the first of its cell.
    assert!(shown(cx, 0) && shown(cx, 1) && shown(cx, 2) && !shown(cx, 3));
    review.read_with(cx, |r, _| {
        assert_eq!(r.mentioned("long.ts").as_deref(), Some("src/long.ts"));
        assert_eq!(r.mentioned("src/same.ts").as_deref(), Some("src/same.ts"));
        assert_eq!((r.mentioned("twice.ts"), r.mentioned("gone.ts")), (None, None));
    });
    let height = review.read_with(cx, |r, _| r.card_top(CardId::Thread(1)));
    click(cx, "message-link-1-0");
    review.read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "src/long.ts", 150)), "gone to"));
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| r.card_top(CardId::Thread(1))), height, "back, and nothing moved");
    click(cx, "message-link-2-0");
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!(r.file.as_ref().map(|f| f.path.as_str()), Some("src/same.ts"));
        assert!(on_screen(r, row_of(r, "src/same.ts", 70)));
    });
}

/// Its comments are numbered from one too.
#[gpui::test]
fn an_answer_stays_with_its_repository(cx: &mut TestAppContext) {
    let a = Fixture::new(&[("a.ts", "one\n".into(), "two\n".into())]);
    let b = Fixture::new(&[("a.ts", "oneB\n".into(), "twoB\n".into())]);
    leave(&a, "a.ts", Side::New, (1, 1), "about first");
    let (ws, cx) = open(cx, &a.path);
    let r = active(&ws, cx);
    click(cx, "comment-reply-1");
    cx.simulate_input("for the first");
    cx.run_until_parked();
    assert!(crate::drafts::flush());
    replace_repository(&a, &b);
    write(&a, "a.ts", "twoB\n");
    assert_eq!(leave(&a, "a.ts", Side::New, (1, 1), "about second"), 1);
    refresh(&r, cx);
    let said = |r: &Review| r.comments.shown.iter().map(|s| s.thread.messages[0].text.clone()).collect::<Vec<_>>();
    assert_eq!(r.read_with(cx, |r, _| said(r)), ["about second"]);
    let answers = |cx: &mut VisualTestContext| r.read_with(cx, |r, _| r.comments.reply_to(1).is_some());
    assert!(!answers(cx), "an answer to another comment");
    // It is there again with its repository.
    put_back_repository(&a, &b);
    write(&a, "a.ts", "two\n");
    refresh(&r, cx);
    assert_eq!(r.read_with(cx, |r, _| said(r)), ["about first"]);
    assert!(answers(cx));
    save_first(&r, cx);
    assert_eq!(threads(&a)[0].messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["about first", "for the first"]);
}

/// Whichever thread is the first to get to them.
#[gpui::test]
fn changes_to_comments_are_made_in_the_order_they_are_asked_for(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "one\n".into(), "two\n".into())]);
    leave(&repo, "a.ts", Side::New, (1, 1), "Why?");
    let (ws, cx) = open(cx, &repo.path);
    let r = active(&ws, cx);
    let held = hold("write");
    click(cx, "comment-toggle-1");
    assert!(threads(&repo)[0].is_open());
    click(cx, "comment-reply-1");
    cx.simulate_input("Wait, still relevant.");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    release(held, cx);
    r.update(cx, |r, cx| r.settle(cx));
    cx.run_until_parked();
    let t = &threads(&repo)[0];
    assert_eq!(t.messages[1].text, "Wait, still relevant.");
    assert!(t.is_open() && r.read_with(cx, |r, _| r.comments.shown[0].thread.is_open()));
}

/// The old side is the copy that was viewed, whose lines aren't those of the comparison's old side.
#[gpui::test]
fn a_comment_on_a_passage_removed_since_viewed_is_on_its_lines(cx: &mut TestAppContext) {
    let base = "# Guide\n# Two\n# Three\n# Four\n# Five\n# Six\n# Remove me\n# Eight\n# Keep this\n# Other\n# End\n";
    let viewed = format!("# Extra\n# Extra two\n{base}");
    let repo = Fixture::new(&[("a.md", base.into(), viewed.clone())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.toggle_preview(0, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.toggle_viewed(0, cx));
    cx.run_until_parked();
    write(&repo, "a.md", &viewed.replace("# Remove me\n", "").replace("# Extra two\n", ""));
    git(&repo.path, &["commit", "-q", "-a", "-m", "removed"]);
    refresh(&review, cx);
    click(cx, "since-viewed-0");
    let row = |r: &Review, text: &str| {
        let doc = r.shown.doc.as_ref().unwrap();
        (0..doc.rows.len()).find(|&row| doc.said(row, false).is_some_and(|s| s.text.contains(text))).unwrap()
    };
    // The comparison's old side has no such line.
    let gone = review.read_with(cx, |r, _| row(r, "Extra two"));
    assert!(cx.debug_bounds(format!("passage-{gone}-0").leak()).is_some());
    point_at_row(&review, cx, gone);
    assert!(cx.debug_bounds(format!("plus-{gone}").leak()).is_none());
    review.read_with(cx, |r, _| assert_eq!(r.plus_lines(gone, SelSide::Unified), None));
    let at = review.read_with(cx, |r, _| row(r, "Remove me"));
    point_at_row(&review, cx, at);
    click(cx, &format!("plus-{at}"));
    cx.simulate_input("why remove it");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).remove(0);
    let saved = store(&repo).saved(&t).unwrap();
    assert_eq!((t.side, t.start, saved.lines().nth(t.start as usize - 1)), (Side::Old, 7, Some("# Remove me")));
    // Its card is under what it is about.
    let under = review.read_with(cx, |r, _| r.comments.slots.iter().find(|s| s.cards.contains(&CardId::Thread(t.id))).map(|s| s.row as usize));
    assert_eq!(under, Some(review.read_with(cx, |r, _| row(r, "Remove me"))));
}

/// Which files there are is asked again as the version shown becomes another one, its patch being the
/// same.
#[gpui::test]
fn a_place_in_a_file_the_base_adds_is_a_link(cx: &mut TestAppContext) {
    for late in [false, true] {
        let repo = repo();
        leave(&repo, "src/a.ts", Side::New, (22, 22), "as in src/new.ts:1");
        let held = late.then(|| hold("mentions"));
        let (ws, cx) = open(cx, &repo.path);
        let review = active(&ws, cx);
        let known = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.mentioned("src/new.ts"));
        assert_eq!(known(cx), None);
        git(&repo.path, &["checkout", "-q", "main"]);
        write(&repo, "src/new.ts", "new\n");
        git(&repo.path, &["add", "-A"]);
        git(&repo.path, &["commit", "-q", "-m", "the base's"]);
        git(&repo.path, &["checkout", "-q", "feature"]);
        git(&repo.path, &["rebase", "-q", "main"]);
        refresh(&review, cx);
        if let Some(held) = held {
            release(held, cx);
        }
        assert_eq!(known(cx).as_deref(), Some("src/new.ts"), "late: {late}");
    }
}

/// Nor are the commits that its messages name this one's, also those found late.
#[gpui::test]
fn commits_named_in_another_repository_arent_known_in_this_one(cx: &mut TestAppContext) {
    for late in [false, true] {
        let repo = repo();
        let other = Fixture::new(&[("src/a.ts", "old\n".into(), "new\n".into())]);
        let sha = dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "feature").unwrap().unwrap();
        leave(&repo, "src/a.ts", Side::New, (22, 22), &format!("as in {sha}"));
        let held = late.then(|| hold("named"));
        let (ws, cx) = open(cx, &repo.path);
        let review = active(&ws, cx);
        let known = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.revision_named(&sha).is_some());
        assert_eq!(known(cx), !late);
        let (here, aside) = (repo.path.join(".git"), repo.path.join("aside.git"));
        std::fs::rename(&here, &aside).unwrap();
        std::fs::rename(other.path.join(".git"), &here).unwrap();
        std::fs::rename(aside.join("dv-state"), here.join("dv-state")).unwrap();
        write(&repo, "src/a.ts", "new\n");
        refresh(&review, cx);
        if let Some(held) = held {
            release(held, cx);
        }
        assert!(!known(cx), "late: {late}");
    }
}

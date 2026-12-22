//! Commits named in messages: links to their diffs.

use super::comments::{leave, store, tell};
use super::*;
use crate::comments::CardId;
use crate::commits_view::Selection;
use dv_core::comments::Side;

/// The commits of [`commits_repo`]: the base, and those of the branch.
fn hashes(repo: &Fixture) -> [String; 4] {
    ["feature~3", "feature~2", "feature~1", "feature"].map(|rev| dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), rev).unwrap().unwrap())
}

fn link(cx: &mut VisualTestContext, n: usize) -> Option<gpui::Point<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(format!("message-link-{n}-0").into_boxed_str())).map(|b| b.center())
}

fn press(cx: &mut VisualTestContext, n: usize, modifiers: gpui::Modifiers) {
    let at = link(cx, n).unwrap_or_else(|| panic!("no link {n}"));
    cx.simulate_mouse_move(at, None, modifiers);
    cx.simulate_click(at, modifiers);
    cx.run_until_parked();
}

fn explicit(review: &Entity<Review>, cx: &mut VisualTestContext) -> Option<DiffSpec> {
    review.read_with(cx, |r, _| r.explicit.clone())
}

/// One of the commits compared is gone to in the list, and Back returns. What git has no commit for is
/// just text, as is a branch called like a hash.
#[gpui::test]
fn a_commit_an_answer_names_is_gone_to(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let [base, first, two, three] = hashes(&repo);
    git(&repo.path, &["branch", "abcdef1", "feature"]);
    leave(&repo, "a.ts", Side::New, (2, 2), "why?");
    let answer = format!("Not in 1234567, abcdef1 or {}, but `{}` ({})", &base[..7], &two[..7], &three[..12]);
    store(&repo).reply(1, Some("Claude"), &answer).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert!(link(cx, 0).is_some() && link(cx, 1).is_some() && link(cx, 2).is_none(), "the two of the branch");
    review.read_with(cx, |r, _| {
        assert_eq!(r.revision_named(&two[..7]).as_deref(), Some("two"));
        assert_eq!(r.revision_named(&base[..7]), None, "it has nothing to be compared with");
    });
    let before = explicit(&review, cx);
    press(cx, 0, Default::default());
    review.read_with(cx, |r, _| {
        let Selection::Commit(i) = r.shown else { panic!("a commit") };
        assert_eq!(commit_list(r).list[i].sha, two);
        assert!(contents(r).contains("temp"));
    });
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 1);
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.shown == Selection::All) && explicit(&review, cx) == before);
    // Said while the app is open.
    store(&repo).reply(1, Some("Claude"), &format!("And {}", &first[..8])).unwrap();
    tell(&ws, cx, &repo);
    review.read_with(cx, |r, _| assert_eq!(r.revision_named(&first[..8]).as_deref(), Some("change")));
}

/// One that isn't among those compared, or what is between two, is a comparison of its own, with the
/// branch's comments still there.
#[gpui::test]
fn a_commit_not_in_the_list_is_compared(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let [_, first, two, three] = hashes(&repo);
    leave(&repo, "a.ts", Side::New, (3, 3), "why?");
    let (first, two, three) = (&first[..7], &two[..7], &three[..7]);
    let answer = format!("From {two}, or {first}..{three}, or {two}^...{three}");
    store(&repo).reply(1, Some("Claude"), &answer).unwrap();
    let spec = DiffSpec::direct("feature~1", "feature");
    for (n, to) in [DiffSpec::direct(&format!("{two}^"), two), DiffSpec::direct(first, three), DiffSpec::merge_base(&format!("{two}^"), three)].into_iter().enumerate() {
        let (ws, cx) = open_spec(cx, &repo.path, spec.clone());
        let review = active(&ws, cx);
        // In place, and back.
        press(cx, n, Default::default());
        assert_eq!((explicit(&review, cx), ws.read_with(cx, |w, _| w.tabs.len())), (Some(to.clone()), 1));
        review.read_with(cx, |r, _| {
            assert!(r.doc.is_some() && r.comments.thread(1).is_some());
            assert!(contents(r).contains("second"), "{}", contents(r));
        });
        cx.simulate_keystrokes("cmd-[");
        cx.run_until_parked();
        assert_eq!(explicit(&review, cx), Some(spec.clone()));
        // In a tab of its own: one, however often.
        for _ in 0..2 {
            press(cx, n, gpui::Modifiers::command());
            let tab = active(&ws, cx);
            assert!(tab != review);
            assert_eq!((explicit(&tab, cx), explicit(&review, cx)), (Some(to.clone()), Some(spec.clone())));
            tab.read_with(cx, |r, _| assert!(r.comments.thread(1).is_some() && contents(r).contains("second")));
            cx.simulate_keystrokes("cmd-[");
            cx.run_until_parked();
            assert!(active(&ws, cx) == review);
        }
        assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 2);
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

/// Back from a commit, the view is where it was: with the end of a card at its top too, which comes only
/// after the lines.
#[gpui::test]
fn back_from_a_commit_is_where_it_was(cx: &mut TestAppContext) {
    let repo = super::comments::repo();
    let commit = dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "feature").unwrap().unwrap();
    leave(&repo, "src/long.ts", Side::New, (10, 10), &lines(8, |i| format!("line {i}\n")));
    leave(&repo, "src/long.ts", Side::New, (14, 14), "why?");
    store(&repo).reply(2, Some("Claude"), &format!("See {}", &commit[..7])).unwrap();
    super::comments::write(&repo, "src/b.ts", "other\n");
    git(&repo.path, &["commit", "-qam", "later"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    cx.run_until_parked();
    let at = |cx: &mut VisualTestContext, id: u32| review.read_with(cx, |r, _| r.card_top(CardId::Thread(id)).unwrap());
    for from in ["in the card", "over it"] {
        let (top, h) = at(cx, 1);
        scroll_to(&review, cx, |_| if from == "in the card" { top + h / 2. } else { top - 60. });
        let before = review.read_with(cx, |r, _| (r.scroll_y(), r.card_top(CardId::Thread(2))));
        // Not one of those listed: compared by itself.
        review.update(cx, |r, cx| {
            cx.emit(crate::review::ReviewEvent::Jump(r.look()));
            r.set_explicit(DiffSpec::direct("feature~2", "feature~1"), cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-[");
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| (r.scroll_y(), r.card_top(CardId::Thread(2)))), before, "{from}");
        // Gone on from there, it isn't held.
        scroll_to(&review, cx, |r| r.scroll_y() + 100.);
        assert_eq!(review.read_with(cx, |r, _| r.scroll_y()), before.0 + 100., "{from}");
    }
}

/// Pressed again while one of its commits is shown, what is between two is shown whole again, here and
/// in its own tab.
#[gpui::test]
fn what_is_between_two_commits_is_shown_whole(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let [_, first, two, three] = hashes(&repo);
    leave(&repo, "a.ts", Side::New, (2, 2), "why?");
    store(&repo).reply(1, Some("Claude"), &format!("{}..{}", &first[..7], &three[..7])).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for modifiers in [gpui::Modifiers::default(), gpui::Modifiers::command()] {
        press(cx, 0, modifiers);
        let tab = active(&ws, cx);
        tab.update(cx, |r, cx| {
            let at = commit_list(r).list.iter().position(|c| c.sha == two).unwrap();
            r.select(Selection::Commit(at), cx);
        });
        cx.run_until_parked();
        assert_ne!(tab.read_with(cx, |r, _| r.shown), Selection::All);
        ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
        cx.run_until_parked();
        let named = format!("{}..{}", &first[..7], &three[..7]);
        review.update(cx, |r, cx| r.go_to_revision(&named, modifiers.platform, cx));
        cx.run_until_parked();
        assert!(active(&ws, cx) == tab && tab.read_with(cx, |r, _| r.shown == Selection::All));
    }
}

/// The comments stay those of the branch compared, one that isn't checked out too: in the tab, back in
/// it, in a tab of its own, and in that once the app is started again.
#[gpui::test]
fn a_commit_of_another_branch_keeps_its_comments(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let [_, first, two, three] = hashes(&repo);
    leave(&repo, "a.ts", Side::New, (2, 2), "why?");
    store(&repo).reply(1, Some("Claude"), &format!("{}..{} or {0}..{}", &first[..7], &two[..7], &three[..7])).unwrap();
    git(&repo.path, &["checkout", "-q", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let shown = |review: &Entity<Review>, cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.branch_compared(), r.comments.thread(1).is_some()));
    let its = (Some("feature".to_owned()), true);
    assert_eq!(shown(&review, cx), its);
    press(cx, 0, Default::default());
    assert_eq!((shown(&review, cx), explicit(&review, cx)), (its.clone(), Some(DiffSpec::direct(&first[..7], &two[..7]))));
    let (a, b) = (format!("{}..{}", &first[..7], &three[..7]), format!("{}..{}", &first[..7], &two[..7]));
    review.update(cx, |r, cx| r.go_to_revision(&a, false, cx));
    cx.run_until_parked();
    assert_eq!(shown(&review, cx), its);
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert_eq!((shown(&review, cx), explicit(&review, cx)), (its.clone(), Some(DiffSpec::direct(&first[..7], &two[..7]))));
    review.update(cx, |r, cx| r.go_to_revision(&a, true, cx));
    cx.run_until_parked();
    let tab = active(&ws, cx);
    assert!(tab != review);
    assert_eq!(shown(&tab, cx), its);
    let kept = tab.read_with(cx, |r, cx| r.tab_state(cx));
    ws.update_in(cx, |w, window, cx| w.open(crate::review::TabSpec::from_state(&kept), None, true, false, window, cx));
    cx.run_until_parked();
    let again = active(&ws, cx);
    assert!(again != tab);
    assert_eq!(shown(&again, cx), its);
    // Refs picked by hand say themselves whose comments they are with.
    again.update(cx, |r, cx| r.set_explicit(DiffSpec::direct(&b, "main"), cx));
    assert_eq!(again.read_with(cx, |r, _| r.branch_compared()).as_deref(), Some("main"));
}

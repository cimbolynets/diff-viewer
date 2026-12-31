//! One commit of the comparison: opened from the list, its files in the panel, and back.

use super::*;
use crate::commits_view::{Panel, Selection};

/// `n` commits on the branch, the `i`th (from 1) changing `src/f<i>.ts` only; every other one
/// with a subject that takes two rows.
fn history(n: usize) -> Fixture {
    let repo = Fixture::new(&[("src/first.ts", lines(5, |i| format!("a{i}")), lines(60, |i| format!("a{i}")))]);
    for i in 2..=n {
        std::fs::write(repo.path.join(format!("src/f{i}.ts")), lines(60, |l| format!("f{i} {l}"))).unwrap();
        let subject = if i % 2 == 0 { format!("change {i}") } else { format!("change {i}, whose subject is so long that it takes more than a row of the panel") };
        git(&repo.path, &["add", "-A"]);
        git(&repo.path, &["commit", "-q", "-m", &subject]);
    }
    repo
}

/// A file picked in the palette opened on all of the changes, once a commit took their place: the
/// commit's, found by its path.
#[gpui::test]
fn a_file_picked_in_the_palette_once_a_commit_is_shown_is_the_commits(cx: &mut TestAppContext) {
    let repo = Fixture::new(&["a.ts", "b.ts", "c.ts"].map(|n| (n, format!("{n}\n"), format!("{n}\nchanged\n"))));
    std::fs::write(repo.path.join("a.ts"), "a.ts\nchanged\nagain\n").unwrap();
    std::fs::write(repo.path.join("c.ts"), "c.ts\nchanged\nagain\n").unwrap();
    git(&repo.path, &["commit", "-q", "-am", "again"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("cmd-p");
    cx.simulate_input("c.ts");
    cx.run_until_parked();
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.palette.is_some(), r.shown.sel.clone(), files_listed(r).len()), (true, nth(r, 1), 2)));
    cx.press("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let at = r.current_file().map(|f| r.shown.doc.as_ref().unwrap().diff.files[f].path().to_owned());
        assert_eq!(at.as_deref(), Some("c.ts"));
    });
}

fn has(cx: &mut VisualTestContext, name: &'static str) -> bool {
    cx.debug_bounds(name).is_some()
}

fn shown(review: &Entity<Review>, cx: &mut VisualTestContext) -> (Panel, Selection, usize) {
    review.read_with(cx, |r, _| (r.panel, r.shown.sel.clone(), files_listed(r).len()))
}

#[gpui::test]
fn a_commit_opens_as_the_files_do_and_goes_back(cx: &mut TestAppContext) {
    let repo = history(4);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("ctrl-2");
    assert!(has(cx, "commit-row-0") && has(cx, "commit-row-4") && !has(cx, "commit-bar"));
    // Rows: all changes, then the commits from the newest.
    click(cx, "commit-row-1");
    assert_eq!(shown(&review, cx), (Panel::Commits, nth_of(&review, cx, 3), 1));
    click(cx, "commit-back");
    click(cx, "commit-row-2");
    assert_eq!(shown(&review, cx), (Panel::Commits, nth_of(&review, cx, 2), 1));
    assert!(has(cx, "commit-bar") && has(cx, "tree-counts-1") && has(cx, "filter-files"));
    assert!(!has(cx, "commit-row-0"), "instead of the list, not in it");
    click(cx, "commit-back");
    assert_eq!(shown(&review, cx), (Panel::Commits, Selection::All, 4));
    assert!(has(cx, "commit-row-2") && !has(cx, "commit-bar"));
    // The same by key, and by a click on the tab.
    for tab in [false, true] {
        click(cx, "commit-row-3");
        assert_eq!(shown(&review, cx).1, nth_of(&review, cx, 1));
        if tab { click(cx, "panel-commits") } else { cx.press("ctrl-2") }
        cx.run_until_parked();
        assert_eq!(shown(&review, cx).1, Selection::All);
    }
}

#[gpui::test]
fn the_list_is_where_it_was_after_a_commit(cx: &mut TestAppContext) {
    let repo = history(60);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("ctrl-2");
    let y = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| f32::from(-r.list_scroll().offset().y));
    review.update(cx, |r, cx| {
        r.list_scroll().set_offset(gpui::point(px(0.), px(-900.)));
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "commit-row-24");
    assert_eq!((shown(&review, cx).1, y(cx)), (nth_of(&review, cx, 36), 0.), "its files from the top");
    click(cx, "commit-back");
    assert_eq!(y(cx), 900.);
    // Gone on down to one far from there: that one is in view.
    click(cx, "commit-row-24");
    for _ in 0..25 {
        cx.press("alt-down");
        cx.run_until_parked();
    }
    click(cx, "commit-back");
    let (row, panel) = (cx.debug_bounds("commit-row-49").expect("the one left"), cx.debug_bounds("side-panel").unwrap());
    assert!(row.top() > panel.top() && row.bottom() < panel.bottom());
}

#[gpui::test]
fn from_one_commit_to_the_next_nothing_moves(cx: &mut TestAppContext) {
    let repo = history(5);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("ctrl-2");
    // The newest, at the top: down from there are the older ones.
    click(cx, "commit-row-1");
    let at = |cx: &mut VisualTestContext| ["commit-back", "commit-prev", "commit-next", "filter-files"].map(|n| cx.debug_bounds(n).unwrap());
    let before = at(cx);
    for i in 1..5 {
        click(cx, "commit-next");
        let older = nth_of(&review, cx, 4 - i);
        assert_eq!((shown(&review, cx).1, at(cx)), (older, before), "long subject or short");
    }
    // Under the oldest there is none, and over the newest only the way back.
    click(cx, "commit-next");
    assert_eq!(shown(&review, cx).1, nth_of(&review, cx, 0));
    for _ in 0..6 {
        click(cx, "commit-prev");
    }
    assert_eq!(shown(&review, cx).1, nth_of(&review, cx, 4));
    cx.press("alt-up");
    cx.run_until_parked();
    assert_eq!(shown(&review, cx).1, Selection::All);
}

#[gpui::test]
fn a_commit_stays_when_the_panels_tab_changes(cx: &mut TestAppContext) {
    let repo = history(3);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("ctrl-2");
    click(cx, "commit-row-2");
    let diff = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.diff_scroll.bounds());
    let before = diff(cx);
    for (key, panel) in [("ctrl-1", Panel::Files), ("ctrl-3", Panel::Comments), ("ctrl-2", Panel::Commits)] {
        cx.press(key);
        cx.run_until_parked();
        assert_eq!(shown(&review, cx), (panel, nth_of(&review, cx, 1), 1));
        assert!(has(cx, "commit-bar"));
        assert_eq!(diff(cx), before, "the diff doesn't move");
    }
    // Stepping keeps the tab too.
    cx.press("ctrl-1 alt-down");
    cx.run_until_parked();
    assert_eq!(shown(&review, cx), (Panel::Files, nth_of(&review, cx, 0), 1));
    click(cx, "commit-back");
    assert_eq!(shown(&review, cx), (Panel::Files, Selection::All, 3));
    // Without the panel, it is told over the diff.
    cx.press("alt-down");
    cx.run_until_parked();
    assert!(!has(cx, "header-commit-next"));
    cx.press("cmd-b");
    assert!(has(cx, "header-commit-next") && !has(cx, "commit-bar"));
}

#[gpui::test]
fn hits_in_all_commits_stay_in_place_when_one_is_opened(cx: &mut TestAppContext) {
    let repo = history(4);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "f3 1");
    cx.run_until_parked();
    let funnel = cx.debug_bounds("filter-files").unwrap();
    review.update(cx, |r, cx| r.step_hit(true, cx));
    cx.run_until_parked();
    assert_eq!(shown(&review, cx).1, nth_of(&review, cx, 2));
    assert!(!has(cx, "commit-bar"), "they are of every commit");
    assert_eq!(cx.debug_bounds("filter-files").unwrap(), funnel);
    // The tab, there already, leaves them and the commit alone.
    cx.press("ctrl-2");
    cx.run_until_parked();
    assert_eq!(shown(&review, cx).1, nth_of(&review, cx, 2));
    // Without the search it is that commit's files.
    review.update_in(cx, |r, window, cx| r.set_query_text("", window, cx));
    cx.run_until_parked();
    assert!(has(cx, "commit-bar") && has(cx, "tree-counts-1"));
    click(cx, "commit-back");
    assert!(has(cx, "commit-row-3"));
}

#[gpui::test]
fn uncommitted_changes_have_a_way_back_without_commits_too(cx: &mut TestAppContext) {
    let repo = history(3);
    std::fs::write(repo.path.join("src/f2.ts"), "edited\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    cx.press("ctrl-2");
    // All changes, these, then three commits.
    click(cx, "commit-row-1");
    assert_eq!(shown(&review, cx), (Panel::Commits, Selection::Wip, 1));
    assert!(has(cx, "commit-bar"));
    // The base has the commits by now: none are left to list.
    git(&repo.path, &["branch", "-f", "main", "feature"]);
    review.update(cx, |r, cx| r.refresh(cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(commit_list(r).list.is_empty()));
    assert_eq!(shown(&review, cx).1, Selection::Wip);
    click(cx, "commit-back");
    assert_eq!(shown(&review, cx).1, Selection::All);
}

/// Back to uncommitted changes there are none of now: nothing is shown, and nothing later, once
/// there are some again.
#[gpui::test]
fn back_to_uncommitted_changes_gone_since_isnt_taken_later(cx: &mut TestAppContext) {
    let repo = history(3);
    std::fs::write(repo.path.join("src/f2.ts"), "edited\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    cx.press("ctrl-2");
    click(cx, "commit-row-1");
    assert_eq!(shown(&review, cx).1, Selection::Wip);
    click(cx, "commit-back");
    assert_eq!(shown(&review, cx).1, Selection::All);
    git(&repo.path, &["checkout", "-q", "--", "src/f2.ts"]);
    review.update(cx, |r, cx| r.refresh(cx));
    cx.run_until_parked();
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(shown(&review, cx).1, Selection::All);
    std::fs::write(repo.path.join("src/f3.ts"), "edited\n").unwrap();
    std::fs::write(repo.path.join("src/later.ts"), "later\n").unwrap();
    git(&repo.path, &["add", "src/later.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "later"]);
    review.update(cx, |r, cx| r.refresh(cx));
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| (r.shown.sel.clone(), r.selection.clone())), (Selection::All, Selection::All));
}

/// A tab opened again on a commit, and a file asked for in all of the changes before its
/// commits are listed: all of the changes stay, at that file.
#[gpui::test]
fn a_file_asked_for_in_a_tab_opened_again_on_a_commit_is_shown_in_all_of_the_changes(cx: &mut TestAppContext) {
    let repo = history(3);
    let (ws, cx) = open(cx, &repo.path);
    cx.press("ctrl-2");
    click(cx, "commit-row-2");
    assert!(matches!(shown(&active(&ws, cx), cx).1, Selection::Commit(_)));
    cx.press("cmd-w");
    cx.run_until_parked();
    let held = hold("commits");
    cx.press("cmd-shift-t");
    cx.run_until_parked();
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("src/f3.ts".into()), line: Some(2), ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    release(held, cx);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::All, Selection::All));
        assert!(r.pending_target.is_none());
    });
}

/// Picking what is shown gives up what is on its way: the reader stays where they are.
#[gpui::test]
fn the_commit_shown_picked_again_stays_as_it_is(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 90)) - 60.);
    let at = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.sel.clone(), r.selection.clone(), r.scroll_y(), r.shown.serial));
    let was = at(cx);
    let held = hold("select");
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    assert_eq!(at(cx).1, nth_of(&review, cx, 0));
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    assert_eq!(at(cx), was);
    release(held, cx);
    assert_eq!(at(cx), was);
}

#[gpui::test]
fn back_gives_up_the_commit_on_its_way(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let at = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.sel.clone(), r.selection.clone()));
    cx.press("ctrl-2");
    let held = hold("select");
    click(cx, "commit-row-1");
    assert_eq!(at(cx), (Selection::All, nth_of(&review, cx, 1)));
    cx.press("cmd-[");
    assert_eq!(at(cx), (Selection::All, Selection::All));
    release(held, cx);
    assert_eq!(at(cx), (Selection::All, Selection::All));
    // Forward is that commit.
    cx.press("cmd-]");
    cx.run_until_parked();
    assert_eq!(at(cx), (nth_of(&review, cx, 1), nth_of(&review, cx, 1)));
}

/// On its way because of Back, it is given up by Forward.
#[gpui::test]
fn forward_gives_up_the_commit_gone_back_to(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let at = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.sel.clone(), r.selection.clone()));
    cx.press("ctrl-2");
    click(cx, "commit-row-1");
    // As the list's own row does.
    ws.update(cx, |w, cx| w.leave(cx));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    assert_eq!(at(cx), (Selection::All, Selection::All));
    let held = hold("select");
    cx.press("cmd-[");
    assert_eq!(at(cx), (Selection::All, nth_of(&review, cx, 1)));
    cx.press("cmd-]");
    assert_eq!(at(cx), (Selection::All, Selection::All));
    release(held, cx);
    assert_eq!(at(cx), (Selection::All, Selection::All));
}

/// The results are of all commits, whichever one is shown.
#[gpui::test]
fn the_results_stay_where_they_are_as_a_hits_commit_is_shown(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    std::fs::write(repo.path.join("c.ts"), lines(120, |i| format!("b later {i}"))).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "newer"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "b");
    cx.run_until_parked();
    let held = hold("select");
    review.update(cx, |r, cx| r.open_hit(1, 0, cx));
    cx.run_until_parked();
    let list = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.side_scroll.offset().y);
    let was = list(cx);
    assert!(was < gpui::px(-500.), "{was:?}");
    release(held, cx);
    review.read_with(cx, |r, _| assert!(r.shown.sel == nth(r, 1) && r.current_match.is_some()));
    assert_eq!(list(cx), was);
}

/// Nothing is picked then, and what is shown stays.
#[gpui::test]
fn a_commit_that_isnt_listed_isnt_picked(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let base = dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "main").unwrap().unwrap();
    for shown in [Selection::All, nth_of(&review, cx, 1)] {
        review.update(cx, |r, cx| r.select(shown.clone(), cx));
        cx.run_until_parked();
        let serial = review.read_with(cx, |r, _| r.shown.serial);
        for gone in [base.as_str(), "0000000000000000000000000000000000000000"] {
            review.update(cx, |r, cx| r.select(Selection::Commit(gone.into()), cx));
            cx.run_until_parked();
            review.read_with(cx, |r, _| assert_eq!((&r.shown.sel, &r.selection, r.shown.serial), (&shown, &shown, serial)));
        }
    }
}

/// Its comments go with the branch by the name that has now, whether its commits are others too.
#[gpui::test]
fn a_commit_shown_is_of_its_branch_as_that_is_called_by_now(cx: &mut TestAppContext) {
    for more in [false, true] {
        let repo = commits_repo();
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
        let review = active(&ws, cx);
        let first = nth_of(&review, cx, 0);
        review.update(cx, |r, cx| r.select(first.clone(), cx));
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| r.shown.branch.clone()).as_deref(), Some("feature"));
        git(&repo.path, &["branch", "-m", "feature", "renamed"]);
        if more {
            git(&repo.path, &["commit", "-q", "--allow-empty", "-m", "more"]);
        }
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!((&r.shown.sel, r.shown.branch.as_deref()), (&first, Some("renamed")), "more: {more}"));
        // So are all of the changes, at once.
        review.update(cx, |r, cx| {
            r.select(Selection::All, cx);
            assert_eq!((&r.shown.sel, r.shown.branch.as_deref()), (&Selection::All, Some("renamed")));
        });
        cx.update(|window, _| window.remove_window());
    }
}

/// The files are under a commit's header in the commits, and right under the panel's tabs beside them:
/// each list is drawn to its end at once, wherever the one before it stood.
#[gpui::test]
fn the_files_are_drawn_to_their_end_after_a_commit(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..120).map(|i| format!("file_{i:03}.txt")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), "a\n".into(), "b\n".into())).collect();
    let repo = Fixture::new(&files);
    for i in 0..60 {
        std::fs::write(repo.path.join("file_000.txt"), format!("c{i}\n")).unwrap();
        git(&repo.path, &["commit", "-q", "-am", &format!("change {i}")]);
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let filled = |cx: &mut VisualTestContext, name: &str, when: &str| {
        let list = review.read_with(cx, |r, _| r.list_scroll().bounds());
        let rows: Vec<_> = (0..130).filter_map(|i| cx.debug_bounds(Box::leak(format!("{name}-{i}").into_boxed_str()))).collect();
        let (top, end) = (rows.iter().map(|b| b.top()).min().unwrap(), rows.iter().map(|b| b.bottom()).max().unwrap());
        assert!(top <= list.top() + px(1.) && end >= list.bottom() - px(11.), "{when}: rows from {top} to {end} in a list from {} to {}", list.top(), list.bottom());
    };
    filled(cx, "tree-row", "the files");
    click(cx, "panel-commits");
    filled(cx, "commit-row", "the commits");
    // The first one has all of the files.
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    filled(cx, "tree-row", "a commit's files");
    click(cx, "commit-back");
    filled(cx, "commit-row", "back in the commits");
    click(cx, "panel-files");
    filled(cx, "tree-row", "the files after a commit");
    // The same from the end of each.
    let to_end = |cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| {
            r.list_scroll().set_offset(gpui::point(px(0.), px(-100_000.)));
            cx.notify();
        });
        cx.run_until_parked();
    };
    to_end(cx);
    filled(cx, "tree-row", "the end of the files");
    click(cx, "panel-commits");
    to_end(cx);
    filled(cx, "commit-row", "the end of the commits");
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    to_end(cx);
    filled(cx, "tree-row", "the end of a commit's files");
    click(cx, "commit-back");
    filled(cx, "commit-row", "back at the end of the commits");
    click(cx, "panel-files");
    filled(cx, "tree-row", "the end of the files after a commit");
}

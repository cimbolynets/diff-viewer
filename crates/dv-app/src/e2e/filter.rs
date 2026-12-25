//! Leaving files out: the menu under the funnel, the kinds it hides and what is typed there.

use super::*;
use crate::commits_view::{Panel, Selection};
use crate::file_mark::Kind;
use crate::file_tab::FileRef;
use crate::review::ReviewEvent;
use gpui::Focusable;

/// Code, its tests (by name and by folder, with what they use) and a lock file: each with
/// the word `total`.
fn shop() -> Fixture {
    let file = |name: &'static str| (name, "// old\n".to_owned(), lines(60, |i| format!("total {i}")));
    Fixture::new(&[
        file("e2e/checkout.ts"),
        file("src/cart.test.ts"),
        file("src/cart.ts"),
        file("src/latest.ts"),
        file("tests/fixtures/orders.json"),
        file("yarn.lock"),
    ])
}

const NO_TESTS: [&str; 3] = ["src/cart.ts", "src/latest.ts", "yarn.lock"];

fn shown(r: &Review) -> Vec<String> {
    let doc = r.shown.doc.as_ref().unwrap();
    let mut v: Vec<String> = doc.order.iter().map(|&f| doc.diff.files[f as usize].path().to_owned()).collect();
    v.sort_unstable();
    v
}

#[track_caller]
fn assert_shown(review: &Entity<Review>, cx: &mut VisualTestContext, want: &[&str]) {
    assert_eq!(review.read_with(cx, |r, _| shown(r)), want);
}

fn hidden(cx: &mut VisualTestContext) -> Vec<Kind> {
    cx.update(|_, cx| crate::settings::settings(cx).hidden_files)
}

fn hide_tests(cx: &mut VisualTestContext) {
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![Kind::Test]));
    cx.run_until_parked();
}

fn has(cx: &mut VisualTestContext, name: &'static str) -> bool {
    cx.debug_bounds(name).is_some()
}

#[gpui::test]
fn a_kind_is_hidden_everywhere_and_stays_so(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::direct("main", "feature")), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec.clone(), window, cx));
    ws.update_in(cx, |w, window, cx| w.activate(1, window, cx));
    cx.run_until_parked();
    let second = active(&ws, cx);
    assert_eq!(second.read_with(cx, |r, _| shown(r).len()), 6);

    click(cx, "filter-files");
    assert!(has(cx, "kind-Code") && has(cx, "kind-Lock files") && !has(cx, "kind-Images"));
    click(cx, "kind-Tests");
    assert!(has(cx, "filter-menu"), "more can be changed");
    for review in [&first, &second] {
        assert_shown(review, cx, &NO_TESTS);
    }
    second.update_in(cx, |r, window, cx| r.set_query_text("total 7", window, cx));
    cx.run_until_parked();
    second.read_with(cx, |r, _| {
        assert_eq!(r.search.matches.len(), 3);
        assert_eq!(r.shown.tree_rows.iter().filter(|row| matches!(row.kind, dv_core::tree::TreeRowKind::File { .. })).count(), 3);
    });
    // Saved: a tab opened later is the same, and so is the app started again.
    assert_eq!(crate::persist::Settings::load(&repo.path.join(".git/dv-state/settings.json")).hidden_files, [Kind::Test]);
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    ws.update_in(cx, |w, window, cx| w.activate(2, window, cx));
    cx.run_until_parked();
    let third = active(&ws, cx);
    assert_shown(&third, cx, &NO_TESTS);

    click(cx, "filter-files");
    click(cx, "kind-Tests");
    assert!(hidden(cx).is_empty());
    for review in [&first, &second, &third] {
        assert_eq!(review.read_with(cx, |r, _| shown(r).len()), 6);
    }
}

#[gpui::test]
fn a_hidden_kind_can_be_brought_back_where_there_is_none_of_it(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "filter-files");
    assert!(!has(cx, "kind-Tests"));
    hide_tests(cx);
    click(cx, "kind-Tests");
    assert!(hidden(cx).is_empty() && !has(cx, "kind-Tests"));
}

#[gpui::test]
fn what_is_typed_is_this_tabs_and_adds_to_the_kinds_hidden(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    hide_tests(cx);
    click(cx, "filter-files");
    cx.simulate_input("!latest");
    cx.run_until_parked();
    assert_shown(&review, cx, &["src/cart.ts", "yarn.lock"]);
    click(cx, "clear-filter");
    assert_shown(&review, cx, &NO_TESTS);
    assert!(has(cx, "filter-menu") && !has(cx, "clear-filter"));
}

#[gpui::test]
fn the_menu_closes_and_gives_the_diff_its_keys_back(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| (review.read(cx).filter_input.focus_handle(cx).is_focused(window), review.read(cx).diff_focus.is_focused(window)))
    };
    for close in ["escape", "enter", "outside", "funnel", "cmd-b"] {
        click(cx, "filter-files");
        assert!(has(cx, "filter-menu") && focused(cx).0, "before {close}");
        match close {
            "outside" => cx.simulate_click(gpui::point(px(1200.), px(600.)), gpui::Modifiers::default()),
            "funnel" => click(cx, "filter-files"),
            key => cx.simulate_keystrokes(key),
        }
        cx.run_until_parked();
        assert!(!has(cx, "filter-menu"), "{close}");
        assert_eq!(focused(cx), (false, true), "{close}");
    }
    cx.simulate_keystrokes("cmd-b");
    click(cx, "filter-files");
    click(cx, "kind-Tests");
    cx.simulate_keystrokes("escape");
    assert!(!has(cx, "filter-menu") && focused(cx).1, "after a kind was changed");
    cx.simulate_keystrokes("cmd-b");
    // The command opens the panel with it.
    assert!(!has(cx, "side-panel"));
    cx.dispatch_action(crate::actions::FilterFiles);
    cx.run_until_parked();
    let [menu, funnel, panel] = ["filter-menu", "filter-files", "side-panel"].map(|n| cx.debug_bounds(n).unwrap());
    assert!(menu.top() >= funnel.bottom() && menu.left() >= panel.left() && menu.right() <= panel.right());
    assert!(focused(cx).0);
}

#[gpui::test]
fn the_menu_and_the_comparisons_options_take_turns(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let state = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.filter_open, r.compare_open));
    click(cx, "filter-files");
    cx.simulate_keystrokes("cmd-l");
    assert_eq!(state(cx), (false, true));
    cx.dispatch_action(crate::actions::FilterFiles);
    assert_eq!(state(cx), (true, false));
    cx.simulate_keystrokes("cmd-l escape");
    assert_eq!(state(cx), (false, false));
}

#[gpui::test]
fn going_to_a_hidden_file_shows_it_alone(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    hide_tests(cx);
    let with_one = ["src/cart.test.ts", "src/cart.ts", "src/latest.ts", "yarn.lock"];
    review.update(cx, |r, cx| r.show_file("src/cart.test.ts".into(), Some(50), cx));
    cx.run_until_parked();
    assert_shown(&review, cx, &with_one);
    review.read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "src/cart.test.ts", 50))));
    assert_eq!(hidden(cx), [Kind::Test]);
    // Still there after the diff is read again and when another kind goes.
    refresh(&review, cx);
    assert_shown(&review, cx, &with_one);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files.push(Kind::Lock)));
    assert_shown(&review, cx, &with_one[..3]);
    // Tests shown and hidden again are all hidden.
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files.clear()));
    hide_tests(cx);
    assert_shown(&review, cx, &NO_TESTS);
}

#[gpui::test]
fn the_palette_goes_to_a_hidden_file_in_the_diff(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    hide_tests(cx);
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("cart.test");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 1);
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/cart.test.ts"))));
}

#[gpui::test]
fn a_test_opened_in_its_own_tab_is_shown(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let file = review.read_with(cx, |r, _| FileRef { path: "src/cart.test.ts".into(), version: r.version(false).unwrap() });
    hide_tests(cx);
    review.update(cx, |_, cx| cx.emit(ReviewEvent::OpenFile { file, line: None, keep: false, preview: None }));
    cx.run_until_parked();
    let tab = active(&ws, cx);
    assert!(tab.read_with(cx, |r, _| r.file.is_some()));
    assert_shown(&tab, cx, &["src/cart.test.ts"]);
    // And stays when the kinds hidden change.
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![Kind::Code, Kind::Test]));
    assert_shown(&tab, cx, &["src/cart.test.ts"]);
}

#[gpui::test]
fn with_every_file_hidden_they_can_be_shown(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![Kind::Code, Kind::Test]));
    set_filter(&review, cx, "!yarn");
    cx.run_until_parked();
    assert_shown(&review, cx, &[]);
    click(cx, "show-hidden");
    assert_eq!(review.read_with(cx, |r, _| shown(r).len()), 6);
    assert_eq!(hidden(cx), [Kind::Code, Kind::Test], "the setting stays");
}

#[gpui::test]
fn a_commits_files_and_the_search_of_all_commits_leave_tests_out(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    hide_tests(cx);
    review.update(cx, |r, cx| {
        r.set_panel(Panel::Commits, cx);
        r.select(nth(r, 0), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(files_listed(r).len(), 3));
    assert!(has(cx, "filter-files"), "the funnel is there too");
    search_commits(&review, cx, "total 7");
    cx.run_until_parked();
    let found = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.all_hits.as_ref().unwrap().hits.iter().map(|h| h.result.matches.len()).sum::<usize>());
    assert_eq!(found(cx), 3);
    // Changed meanwhile, the search follows; so does the comparison once it is back.
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files.clear()));
    cx.run_until_parked();
    assert_eq!(found(cx), 6);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| shown(r).len()), 6);
}

#[gpui::test]
fn files_of_a_hidden_kind_arent_found_in_the_repository(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "feature"));
    let diff = active(&ws, cx);
    let found = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        diff.read_with(cx, |r, _| {
            let mut paths: Vec<_> = r.found().unwrap().hits.iter().map(|h| h.path.clone()).collect();
            paths.sort();
            paths.dedup();
            paths
        })
    };
    hide_tests(cx);
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("total 7".into()), window, cx));
    super::navigation::wait(cx, 200);
    let shown = diff.read_with(cx, |r, _| r.search.matches.len());
    assert_eq!((found(cx).len(), shown), (3, 3));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files.clear()));
    super::navigation::wait(cx, 200);
    assert_eq!(found(cx).len(), 6);
    cx.update(|window, cx| diff.update(cx, |r, cx| r.set_filter_for_script("checkout", window, cx)));
    super::navigation::wait(cx, 200);
    let paths = found(cx);
    assert!(!paths.is_empty() && paths.iter().all(|p| p.contains("checkout")), "{paths:?}");
}

/// One file at a time, the first is one of those that the filter shows, whatever is shown.
#[gpui::test]
fn the_first_file_is_one_that_the_filter_shows(cx: &mut TestAppContext) {
    let repo = Fixture::new(&["a.ts", "b.ts", "c.ts"].map(|p| (p, "1\n".to_owned(), "2\n".to_owned())));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    set_filter(&review, cx, "b.ts");
    let shown = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().diff.files[r.shown.view_file].path().to_owned())
    };
    assert_eq!(shown(cx), "b.ts");
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    assert_eq!(shown(cx), "b.ts");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    assert_eq!(shown(cx), "b.ts");
}

//! Searches that take long: what is shown goes on, and what is asked for meanwhile is done after.

use super::comments::write;
use super::*;

/// Lines 1 to 60 say `total`, in two files.
fn totals() -> Fixture {
    let file = |name: &'static str| (name, "// old\n".to_owned(), lines(60, |i| format!("total {i}")));
    Fixture::new(&[file("a.ts"), file("b.ts")])
}

fn summary(review: &Entity<Review>, cx: &mut VisualTestContext) -> String {
    review.read_with(cx, |r, _| r.results_summary().to_string())
}

fn found(review: &Entity<Review>, cx: &mut VisualTestContext) -> (usize, Option<usize>) {
    review.read_with(cx, |r, _| (r.search.matches.len(), r.current_match))
}

/// The search field, for regexes, with the keys.
fn search_by_regex(review: &Entity<Review>, cx: &mut VisualTestContext) {
    review.update(cx, |r, cx| r.toggle_search_opt(|o| o.regex = true, cx));
    cx.simulate_keystrokes("cmd-shift-f");
}

#[gpui::test]
fn a_search_that_takes_long_holds_nothing_up(cx: &mut TestAppContext) {
    let repo = totals();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_by_regex(&review, cx);
    let held = hold("search");
    cx.simulate_input("5");
    cx.run_until_parked();
    assert_eq!((summary(&review, cx), found(&review, cx)), ("…".into(), (0, None)));
    // Enter goes to the first once it is known.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(found(&review, cx), (0, None));
    release(held, cx);
    cx.run_until_parked();
    assert_eq!((summary(&review, cx), found(&review, cx)), ("1 / 32".into(), (32, Some(0))));
}

#[gpui::test]
fn a_newer_search_takes_the_place_of_one_that_goes_on(cx: &mut TestAppContext) {
    let repo = totals();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_by_regex(&review, cx);
    let held = hold("search");
    cx.simulate_input("5");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.simulate_input("9");
    cx.run_until_parked();
    assert_eq!((summary(&review, cx), found(&review, cx)), ("2 in 2 files".into(), (2, None)));
    assert!(held.is_canceled(), "the one before has ended");
}

#[gpui::test]
fn finding_in_a_file_holds_nothing_up_either(cx: &mut TestAppContext) {
    let repo = totals();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-f");
    review.update(cx, |r, _| r.find.as_mut().unwrap().opts.regex = true);
    let held = hold("search");
    cx.simulate_input("5");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let state = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.find.as_ref().map(|f| (f.result.matches.len(), f.current, f.searching.is_some())));
    assert_eq!(state(cx), Some((0, None, true)));
    release(held, cx);
    cx.run_until_parked();
    assert_eq!(state(cx), Some((16, Some(0), false)));
}

/// The diff is read again while its search goes on: the match that was current is it again.
#[gpui::test]
fn the_current_match_stays_when_the_search_is_done_after_a_refresh(cx: &mut TestAppContext) {
    let repo = totals();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_by_regex(&review, cx);
    cx.simulate_input("5");
    cx.simulate_keystrokes("enter enter enter");
    cx.run_until_parked();
    assert_eq!(found(&review, cx), (32, Some(2)));
    write(&repo, "a.ts", &format!("5\n{}", lines(60, |i| format!("total {i}"))));
    git(&repo.path, &["commit", "-qam", "one more"]);
    let held = hold("search");
    refresh(&review, cx);
    assert_eq!(found(&review, cx), (0, None));
    release(held, cx);
    cx.run_until_parked();
    assert_eq!(found(&review, cx), (33, Some(3)));
}

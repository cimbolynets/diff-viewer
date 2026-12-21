//! What a frame draws: only what is in view, and of the panels only those that changed.
//!
//! [`frames`] says what a frame costs with a lot to show. It fails on nothing: run it before and
//! after changing what is drawn, with nothing else running, and compare:
//!
//! `cargo test --release -p dv-app --features dev-tools e2e::frames::frames -- --ignored --nocapture`

use super::*;
use crate::commits_view::Panel;
use dv_core::comments::{NewThread, Side, Store};
use std::io::Write;
use std::time::{Duration, Instant};
use gpui::point;

const FRAMES: usize = 200;

/// Milliseconds per frame, the median and the 95th percentile, with `step` before each.
fn time(what: &str, cx: &mut VisualTestContext, mut step: impl FnMut(usize, &mut VisualTestContext)) {
    for i in 0..20 {
        step(i, cx);
    }
    let mut took: Vec<Duration> = (20..20 + FRAMES)
        .map(|i| {
            let start = Instant::now();
            step(i, cx);
            start.elapsed()
        })
        .collect();
    took.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.;
    println!("{what:<52} {:>7.2} {:>7.2}", ms(took[FRAMES / 2]), ms(took[FRAMES * 95 / 100]));
}

/// Scrolls the diff a little further with each frame.
fn scroll_diff(review: &Entity<Review>) -> impl FnMut(usize, &mut VisualTestContext) + '_ {
    move |i, cx| scroll_to(review, cx, |_| 2000. + i as f32 * 37.)
}

fn add_branches(repo: &Path, n: usize) {
    let sha = Command::new("git").args(["rev-parse", "main"]).current_dir(repo).output().unwrap().stdout;
    let sha = String::from_utf8(sha).unwrap();
    let mut git = Command::new("git").args(["update-ref", "--stdin"]).current_dir(repo).stdin(std::process::Stdio::piped()).spawn().unwrap();
    let all: String = (0..n).map(|i| format!("create refs/heads/someone/topic-{i:04} {}\n", sha.trim())).collect();
    git.stdin.take().unwrap().write_all(all.as_bytes()).unwrap();
    assert!(git.wait().unwrap().success());
}

fn add_comments(repo: &Path, files: &[String], n: usize) {
    let git = dv_core::Repo::new(repo);
    let store = Store::open(&repo.join(".git/dv-state"), &git).unwrap();
    let commit = dv_core::repo::resolve(&git, "feature").unwrap().unwrap();
    let contents: Vec<Vec<u8>> = files.iter().map(|f| git.read_file(Some("feature"), f).unwrap().unwrap()).collect();
    for i in 0..n {
        let (path, line) = (&files[i % files.len()], (i / files.len() * 7 % 390 + 1) as u32);
        let text = format!("Comment {i}: this changes how `value_{line}` is computed, and the callers in the other modules still pass the old state, so check them too.");
        let new = NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side: Side::New, start: line, end: line, text: &text, content: &contents[i % files.len()] };
        store.add(&new).unwrap();
    }
}

#[gpui::test]
#[ignore = "timing, by hand"]
fn frames(cx: &mut TestAppContext) {
    let old = |f: usize| lines(400, |i| format!("    let value_{i} = compute(state, {f}, {i});"));
    let new = |f: usize| lines(400, |i| if i % 3 == 0 { format!("    const value_{i} = compute(other, {f}, {i});") } else { format!("    let value_{i} = compute(state, {f}, {i});") });
    let names: Vec<String> = (0..200).map(|f| format!("src/part_{}/module_{f}.ts", f / 10)).collect();
    let files: Vec<(&str, String, String)> = names.iter().enumerate().map(|(f, n)| (n.as_str(), old(f), new(f))).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let panels = |cx: &mut VisualTestContext, sidebar: bool, side: bool| {
        ws.update(cx, |_, cx| {
            crate::ui::set_panels(cx, |p| (p.sidebar_open, p.side_open) = (sidebar, side));
            cx.notify();
        });
        cx.run_until_parked();
    };
    let panel = |cx: &mut VisualTestContext, p: Panel| {
        review.update(cx, |r, cx| r.set_panel(p, cx));
        cx.run_until_parked();
    };
    println!("\n{:<52} {:>7} {:>7}", "ms per frame", "median", "95%");
    panels(cx, false, false);
    time("scrolling the diff alone", cx, scroll_diff(&review));
    panels(cx, false, true);
    time("… with the file tree", cx, scroll_diff(&review));
    panel(cx, Panel::Commits);
    time("… with the commits", cx, scroll_diff(&review));
    panel(cx, Panel::Files);
    panels(cx, true, true);
    time("… with the file tree and the sidebar (2 branches)", cx, scroll_diff(&review));
    add_branches(&repo.path, 500);
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |w, _| w.repos[0].features(0).len() > 500));
    time("… with the file tree and the sidebar (502 branches)", cx, scroll_diff(&review));
    let sidebar_scroll = |i: usize, cx: &mut VisualTestContext| {
        let at = point(px(150.), px(400.));
        let dy = if (i / 60).is_multiple_of(2) { -40. } else { 40. };
        cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() });
        cx.run_until_parked();
    };
    time("scrolling the sidebar (502 branches)", cx, sidebar_scroll);
    panels(cx, false, true);
    add_comments(&repo.path, &names, 1000);
    panel(cx, Panel::Comments);
    review.update(cx, |r, cx| {
        r.comments.stale = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.comments.shown.len() == 1000));
    time("scrolling the diff with the comments listed (1,000)", cx, scroll_diff(&review));
    let list_scroll = |i: usize, cx: &mut VisualTestContext| {
        let at = point(px(150.), px(500.));
        let dy = if (i / 60).is_multiple_of(2) { -40. } else { 40. };
        cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() });
        cx.run_until_parked();
    };
    time("scrolling the list of comments (1,000)", cx, list_scroll);
}

/// One file long enough to scroll through.
fn long_diff() -> Fixture {
    Fixture::new(&[("src/a.ts", lines(400, |i| format!("a{i}")), lines(400, |i| if i % 2 == 0 { format!("b{i}") } else { format!("a{i}") }))])
}

#[gpui::test]
fn the_sidebar_draws_the_rows_in_view_and_only_when_it_changes(cx: &mut TestAppContext) {
    let repo = long_diff();
    add_branches(&repo.path, 300);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    let last: &str = format!("feature-0-{}", ws.read_with(cx, |w, _| w.repos[0].features(0).len()) - 1).leak();
    // Rows are as high as what is in them: a worktree's has its path under its name.
    let at_sizes = |cx: &mut VisualTestContext| {
        let mut h = |name: &'static str| f32::from(cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}")).size.height);
        let (row, name, path) = (h("feature-0-0"), h("feature-name-0-0"), h("feature-path-0-0"));
        assert!((row - (name + 1. + path + 10.)).abs() < 0.01, "{row} for {name} and {path}");
        let (row, name) = (h("feature-0-1"), h("feature-name-0-1"));
        assert!((row - (name + 10.)).abs() < 0.01, "{row} for {name}");
    };
    at_sizes(cx);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = 16.));
    cx.run_until_parked();
    at_sizes(cx);
    assert!(cx.debug_bounds("feature-0-0").is_some());
    assert!(cx.debug_bounds(last).is_none(), "far down the list, not drawn");
    let renders = |cx: &mut VisualTestContext| ws.read_with(cx, |w, cx| w.sidebar().read(cx).renders);
    let before = renders(cx);
    for i in 0..5 {
        scroll_to(&review, cx, |_| 200. + i as f32 * 40.);
    }
    assert_eq!(renders(cx), before, "the diff moved, the sidebar didn't change");
    let sidebar = ws.read_with(cx, |w, _| w.sidebar().clone());
    sidebar.update(cx, |s, cx| {
        s.scroll.set_offset(point(px(0.), px(-100_000.)));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(last).is_some(), "at its end");
    assert!(cx.debug_bounds("feature-0-0").is_none());
    // A change shows at once.
    ws.update(cx, |w, cx| w.toggle_repo(0, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(last).is_none() && cx.debug_bounds("repo-row-0").is_some(), "folded");
}

#[gpui::test]
fn the_comments_are_listed_once_and_only_those_in_view_are_made(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..20).map(|f| format!("src/m{f}.ts")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), lines(400, |i| format!("a{i}")), lines(400, |i| if i % 3 == 0 { format!("b{i}") } else { format!("a{i}") }))).collect();
    let repo = Fixture::new(&files);
    add_comments(&repo.path, &names, 300);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("ctrl-3");
    assert_eq!(review.read_with(cx, |r, _| r.comments.shown.len()), 300);
    assert!(cx.debug_bounds("comment-row-300").is_some(), "the newest, at the top");
    assert!(cx.debug_bounds("comment-row-1").is_none(), "far down the list, not made");
    let made = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.comments.lists_made);
    let before = made(cx);
    for i in 0..5 {
        scroll_to(&review, cx, |_| 200. + i as f32 * 40.);
    }
    assert_eq!(made(cx), before, "the diff moved, the list didn't change");
    // Searched for, it is listed again: once for each change of the query.
    let query = "Comment 299:";
    cx.simulate_keystrokes("ctrl-3");
    cx.simulate_input(query);
    cx.run_until_parked();
    assert_eq!(made(cx), before + query.len());
    assert!(cx.debug_bounds("comment-row-300").is_some() && cx.debug_bounds("comment-row-1").is_none());
}

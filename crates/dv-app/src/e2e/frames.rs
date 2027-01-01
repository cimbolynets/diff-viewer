//! What a frame draws: only what is in view, and of the panels only those that changed.
//!
//! [`frames`] says what a frame costs with a lot to show. No time is too long for it: run it before and
//! after changing what is drawn, with nothing else running, and compare:
//!
//! `cargo test --release -p dv-app --features dev-tools e2e::frames::frames -- --ignored --nocapture`
//!
//! [`transitions`] says the same of what takes the place of a diff of 200,000 lines: a commit of it, all
//! of it again, and a later read.

use super::*;
use crate::commits_view::{Panel, Selection};
use dv_core::comments::{NewThread, Side, Store};
use std::io::Write;
use std::time::{Duration, Instant};
use gpui::point;

const FRAMES: usize = 200;

/// Milliseconds per frame, the median and the 95th percentile, and millions of instructions where the
/// system counts them, with `step` before each.
fn time(what: &str, cx: &mut VisualTestContext, mut step: impl FnMut(usize, &mut VisualTestContext)) {
    for i in 0..20 {
        step(i, cx);
    }
    let before = crate::system::instructions();
    let mut took: Vec<Duration> = (20..20 + FRAMES)
        .map(|i| {
            let start = Instant::now();
            step(i, cx);
            start.elapsed()
        })
        .collect();
    let done = done_since(before).map_or("-".into(), |n| format!("{:.2}", n as f64 / FRAMES as f64 / 1e6));
    took.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.;
    println!("{what:<52} {:>7.2} {:>7.2} {done:>7}", ms(took[FRAMES / 2]), ms(took[FRAMES * 95 / 100]));
}

/// The instructions run since there were `before`.
fn done_since(before: Option<u64>) -> Option<u64> {
    Some(crate::system::instructions()? - before?)
}

/// A click of the wheel over the diff before each frame.
fn scroll_diff(i: usize, cx: &mut VisualTestContext) {
    let click = crate::system::desktop().wheel_clicks(point(0., 1.)).map_or(1., |clicks| 1. / clicks.y);
    let lines = if (i / 110).is_multiple_of(2) { -click } else { click };
    cx.simulate_event(gpui::ScrollEvent { position: point(px(900.), px(500.)), delta: gpui::ScrollDelta::Lines(point(0., lines)), ..Default::default() });
    cx.run_until_parked();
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
    panels(cx, false, false);
    let top = |cx: &mut VisualTestContext| f32::from(-review.read_with(cx, |r, _| r.diff_scroll.offset().y));
    let from = top(cx);
    scroll_diff(0, cx);
    let click = crate::smooth::WHEEL_LINE * cx.update(|_, cx| crate::settings::settings(cx).scroll_speed);
    assert_eq!(top(cx) - from, click, "what is measured is a whole click");
    println!("\n{:<52} {:>7} {:>7} {:>7}", "ms per frame, and millions of instructions", "median", "95%", "instr.");
    time("scrolling the diff alone", cx, scroll_diff);
    panels(cx, false, true);
    time("… with the file tree", cx, scroll_diff);
    panel(cx, Panel::Commits);
    time("… with the commits", cx, scroll_diff);
    panel(cx, Panel::Files);
    panels(cx, true, true);
    time("… with the file tree and the sidebar (2 branches)", cx, scroll_diff);
    add_branches(&repo.path, 500);
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |w, _| w.repos[0].features(0).len() > 500));
    time("… with the file tree and the sidebar (502 branches)", cx, scroll_diff);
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
    time("scrolling the diff with the comments listed (1,000)", cx, scroll_diff);
    let list_scroll = |i: usize, cx: &mut VisualTestContext| {
        let at = point(px(150.), px(500.));
        let dy = if (i / 60).is_multiple_of(2) { -40. } else { 40. };
        cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() });
        cx.run_until_parked();
    };
    time("scrolling the list of comments (1,000)", cx, list_scroll);
    panel(cx, Panel::Files);
    time("moving the pointer over the code", cx, |i, cx| {
        cx.simulate_mouse_move(point(px(500. + (i * 13 % 300) as f32), px(200. + (i * 7 % 400) as f32)), None, gpui::Modifiers::default());
        cx.run_until_parked();
    });
    cx.press("cmd-,");
    cx.run_until_parked();
    time("scrolling the settings", cx, |i, cx| {
        let dy = if (i / 40).is_multiple_of(2) { -40. } else { 40. };
        cx.simulate_event(gpui::ScrollEvent { position: point(px(800.), px(500.)), delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() });
        cx.run_until_parked();
    });
    println!("\n{:<62} {:>8} {:>8} {:>8}", "ms, and millions of instructions", "median", "longest", "instr.");
    let close = |_: usize, cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| w.close_settings(window, cx));
        cx.run_until_parked();
    };
    time_each("opening the settings, to their first frame", cx, close, |(), cx| {
        // Their first frame is drawn as this ends; what they look for in the background isn't in it.
        ws.update_in(cx, |w, window, cx| w.open_settings(window, cx));
    });
}

/// How long `what` takes, the median and the longest of ten times, and the instructions of the app
/// itself, which are the same however busy the computer is, where the system counts them; `ready` comes
/// before each.
fn time_each<T>(what: &str, cx: &mut VisualTestContext, mut ready: impl FnMut(usize, &mut VisualTestContext) -> T, mut then: impl FnMut(T, &mut VisualTestContext)) {
    let (mut took, mut done): (Vec<f64>, Vec<Option<u64>>) = (0..10)
        .map(|i| {
            let ready = ready(i, cx);
            let (start, before) = (Instant::now(), crate::system::instructions());
            then(ready, cx);
            (start.elapsed().as_secs_f64() * 1000., done_since(before))
        })
        .unzip();
    took.sort_by(f64::total_cmp);
    done.sort_unstable();
    let done = done[5].map_or("-".into(), |n| format!("{:.1}", n as f64 / 1e6));
    println!("{what:<62} {:>8.1} {:>8.1} {done:>8}", took[5], took[9]);
}

#[gpui::test]
#[ignore = "timing, by hand"]
fn transitions(cx: &mut TestAppContext) {
    let text = |f: usize, to: &str| lines(1000, |i| format!("    {to} value_{i} = compute(state, {f}, {i});"));
    let names: Vec<String> = (0..100).map(|f| format!("src/part_{}/module_{f}.ts", f / 10)).collect();
    let files: Vec<(&str, String, String)> = names.iter().enumerate().map(|(f, n)| (n.as_str(), text(f, "let"), text(f, "const"))).collect();
    let repo = Fixture::new(&files);
    for (f, name) in names.iter().enumerate().take(20) {
        std::fs::write(repo.path.join(name), text(f, "var")).unwrap();
    }
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    add_comments(&repo.path, &names, 1000);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.highlight(cx));
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().diff.lines.len() >= 200_000 && r.comments.shown.len() == 1000));
    let second = nth_of(&review, cx, 1);
    let show = |cx: &mut VisualTestContext, sel: Selection| review.update(cx, |r, cx| r.select(sel, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    };
    let settle = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        review.update(cx, |r, cx| r.highlight(cx));
        cx.run_until_parked();
    };
    let edit = |i: usize| std::fs::write(repo.path.join(&names[50]), text(50, "const") + &format!("// {i}\n")).unwrap();
    println!("\n{:<62} {:>8} {:>8} {:>8}", "", "ms", "longest", "M instr.");
    let all = |_: usize, cx: &mut VisualTestContext| {
        show(cx, Selection::All);
        settle(cx);
    };
    let part = |_: usize, cx: &mut VisualTestContext| {
        show(cx, second.clone());
        settle(cx);
    };
    time_each("a commit, until it is all there", cx, all, |(), cx| {
        show(cx, second.clone());
        cx.run_until_parked();
    });
    let read = |i: usize, cx: &mut VisualTestContext| {
        all(i, cx);
        let held = hold("select");
        show(cx, second.clone());
        cx.run_until_parked();
        held
    };
    time_each("… from when it is read", cx, read, release);
    time_each("all of the changes again, until they are drawn", cx, part, |(), cx| {
        show(cx, Selection::All);
        draw(cx);
    });
    time_each("… until all is there", cx, part, |(), cx| {
        show(cx, Selection::All);
        cx.run_until_parked();
    });
    all(0, cx);
    time_each("read again, with nothing changed", cx, |_, _| (), |(), cx| {
        review.update(cx, |r, cx| r.refresh_diff(cx));
        cx.run_until_parked();
    });
    let changed = |i: usize, cx: &mut VisualTestContext| {
        settle(cx);
        edit(i);
        let held = hold("refresh");
        review.update(cx, |r, cx| r.refresh_diff(cx));
        cx.run_until_parked();
        held
    };
    time_each("read again, with a file changed, from when it is read", cx, changed, release);
    println!("{:<62} {:>8}", "MB of memory, at most", dv_platform::this_process().usage().peak_memory / 1024 / 1024);
}

/// All of the changes are put aside while a commit is shown, and taken back, as they are.
#[gpui::test]
fn a_diff_is_never_copied(cx: &mut TestAppContext) {
    let repo = long_diff();
    std::fs::write(repo.path.join("src/b.ts"), "b\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let at = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| {
            let d = &r.shown.doc.as_ref().unwrap().diff;
            (std::sync::Arc::as_ptr(d) as usize, d.text.as_ptr() as usize, std::sync::Arc::strong_count(d))
        })
    };
    let was = at(cx);
    assert_eq!(was.2, 1, "nothing else has it");
    for sel in [nth_of(&review, cx, 1), nth_of(&review, cx, 0), Selection::All] {
        review.update(cx, |r, cx| r.select(sel, cx));
        cx.run_until_parked();
    }
    assert_eq!(at(cx), was);
    // Read again, it is the same one.
    review.update(cx, |r, cx| r.refresh_diff(cx));
    cx.run_until_parked();
    assert_eq!(at(cx), was);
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

/// What is kept as it was drawn is as it would be drawn now, whatever was done: the panels' keys,
/// scrolling, the settings over it all.
#[gpui::test]
fn what_is_kept_is_as_drawn_anew(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..80).map(|f| format!("m{f:02}.ts")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), lines(60, |i| format!("a{i}")), lines(60, |i| format!("b{i}")))).collect();
    let repo = Fixture::new(&files);
    add_comments(&repo.path, &names, 40);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Nothing is painted of what hasn't begun to fade in.
    let settle = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    };
    let check = |after: &str, cx: &mut VisualTestContext| {
        settle(cx);
        let painted = |window: &gpui::Window| window.painted_quads().iter().map(|q| format!("{q:?}")).collect::<Vec<_>>();
        let (kept, anew) = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let kept = painted(window);
            window.refresh();
            window.draw(cx).clear(cx);
            (kept, painted(window))
        });
        assert!(kept == anew, "after {after}: {} kept, {} anew", kept.len(), anew.len());
    };
    let wheel = |x: f32, lines: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::ScrollEvent { position: point(px(x), px(500.)), delta: gpui::ScrollDelta::Lines(point(0., lines)), ..Default::default() });
    };
    settle(cx);
    let (tree, area) = review.read_with(cx, |r, _| (r.tree_scroll.bounds(), r.diff_scroll.bounds()));
    let selection = gpui::Background::from(crate::theme::ca(crate::theme::SELECTION));
    let within = |b: gpui::Bounds<gpui::Pixels>, q: &gpui::Quad, scale: f32| b.contains(&point(px(q.bounds.origin.x.0 / scale), px(q.bounds.origin.y.0 / scale)));
    let (marked, lines) = cx.update(|window, _| {
        let (quads, scale) = (window.painted_quads(), window.scale_factor());
        (quads.iter().any(|q| within(tree, q, scale) && q.background == selection), quads.iter().filter(|q| within(area, q, scale)).count())
    });
    assert!(marked && lines > 40, "the current file is marked in the list, and {lines} rectangles are of the diff");
    let list = f32::from(tree.center().x);
    for round in 0..3 {
        for keys in ["cmd-b", "cmd-b", "alt-cmd-b", "alt-cmd-b", "alt-cmd-b", "cmd-b", "cmd-b", "alt-cmd-b", "ctrl-3", "ctrl-1", "cmd-,", "escape"] {
            let before = cx.update(|_, cx| crate::ui::panels(cx));
            cx.press(keys);
            let now = cx.update(|_, cx| crate::ui::panels(cx));
            assert_eq!((now.side_open != before.side_open, now.sidebar_open != before.sidebar_open), (keys == "cmd-b", keys == "alt-cmd-b"), "{keys}");
            check(keys, cx);
        }
        for i in 0..12 {
            wheel(900., if round == 1 { 9. } else { -14. }, cx);
            check(&format!("the wheel over the diff, {round} {i}"), cx);
        }
        wheel(list, -5., cx);
        check("the wheel over the list", cx);
    }
}

/// The wheel over the diff, or over the list beside it, draws that alone; whatever changes is drawn.
#[gpui::test]
fn scrolling_draws_only_what_scrolls(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..80).map(|f| format!("m{f:02}.ts")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), lines(200, |i| format!("a{i}")), lines(200, |i| format!("b{i}")))).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let draws = |cx: &mut VisualTestContext| review.read_with(cx, |r, cx| (r.side.read(cx).draws, r.pane.read(cx).draws));
    let wheel = |cx: &mut VisualTestContext, x: f32, lines: f32| {
        let before = draws(cx);
        cx.simulate_event(gpui::ScrollEvent { position: point(px(x), px(500.)), delta: gpui::ScrollDelta::Lines(point(0., lines)), ..Default::default() });
        cx.run_until_parked();
        let after = draws(cx);
        (after.0 > before.0, after.1 > before.1)
    };
    let marked = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.current_file());
    wheel(cx, 900., -1.);
    assert_eq!(wheel(cx, 900., -1.), (false, true), "the diff");
    let list = review.read_with(cx, |r, _| f32::from(r.tree_scroll.bounds().center().x));
    // The pointer leaves the line it was on.
    wheel(cx, list, -1.);
    assert_eq!(wheel(cx, list, -1.), (true, false), "the list");
    // The next file is marked in the list as soon as it is at the top.
    let first = marked(cx);
    while marked(cx) == first {
        let drawn = wheel(cx, 900., -8.);
        assert_eq!(drawn, (marked(cx) != first, true));
    }
    // Marks and settings are shown wherever they are changed.
    let before = draws(cx);
    cx.update(|_, cx| cx.set_global(crate::marks::Marks::default()));
    cx.run_until_parked();
    let marks = draws(cx);
    assert!(marks.0 > before.0 && marks.1 > before.1);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.oldest_comments_first ^= true));
    cx.run_until_parked();
    let settings = draws(cx);
    assert!(settings.0 > marks.0 && settings.1 > marks.1);
    // What is typed over the list is told to the field alone, and still shown.
    let before = draws(cx);
    let field = review.read_with(cx, |r, _| r.search_input.clone());
    field.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(draws(cx).0, before.0 + 1);
}

#[gpui::test]
fn the_settings_are_drawn_once_for_each_step_they_scroll(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    super::settings::scroll_to(&ws, cx, "section-text");
    let view = ws.read_with(cx, |w, _| w.settings().cloned().unwrap());
    let draws = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.draws);
    let wheel = |cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::ScrollEvent { position: point(px(800.), px(500.)), delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-10.))), ..Default::default() });
        cx.run_until_parked();
    };
    // The pointer comes to what is under it.
    wheel(cx);
    let (before, y) = (draws(cx), cx.debug_bounds("code-font").unwrap().top());
    (0..3).for_each(|_| wheel(cx));
    assert!(cx.debug_bounds("code-font").unwrap().top() < y, "it is in view, and moves");
    assert_eq!(draws(cx) - before, 3);
}

#[gpui::test]
fn the_comments_are_listed_once_and_only_those_in_view_are_made(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..20).map(|f| format!("src/m{f}.ts")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), lines(400, |i| format!("a{i}")), lines(400, |i| if i % 3 == 0 { format!("b{i}") } else { format!("a{i}") }))).collect();
    let repo = Fixture::new(&files);
    add_comments(&repo.path, &names, 300);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("ctrl-3");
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
    cx.press("ctrl-3");
    cx.simulate_input(query);
    cx.run_until_parked();
    assert_eq!(made(cx), before + query.len());
    assert!(cx.debug_bounds("comment-row-300").is_some() && cx.debug_bounds("comment-row-1").is_none());
}

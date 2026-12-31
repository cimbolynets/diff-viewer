//! The tabs, in windows with room for them and without.

use super::fits::sized;
use super::unseen::open_active;
use super::*;
use gpui::{Bounds, Modifiers, MouseButton, Pixels};
use std::time::Duration;

const BRANCHES: [&str; 6] = ["task/retry-sensors", "fix/low-power-mode", "release/1.5", "task/wind-rose-export", "chore/upgrade-toolchain", "main"];

/// A tab for each of [`BRANCHES`], the third shown, in a window as wide.
fn six(cx: &mut TestAppContext, width: f32) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let repo = Fixture::new(&[("a.ts", "old\n".into(), "new\n".into())]);
    for branch in &BRANCHES[..5] {
        git(&repo.path, &["branch", branch, "feature"]);
    }
    let of = |branch: &str| TabSpec { path: repo.path.clone(), branch: Some(branch.into()), ..TabSpec::default() };
    let (ws, cx) = open_active(cx, &repo.path);
    for branch in BRANCHES {
        ws.update_in(cx, |w, window, cx| w.background_tab(of(branch), window, cx));
    }
    ws.update_in(cx, |w, window, cx| w.close_tab(0, window, cx));
    // Each is read once it is shown.
    (0..6).rev().chain([2]).for_each(|i| show(&ws, cx, i));
    sized(cx, 13., width, 300.);
    (repo, ws, cx)
}

fn show(ws: &Entity<Workspace>, cx: &mut VisualTestContext, i: usize) {
    ws.update_in(cx, |w, window, cx| w.activate(i, window, cx));
    cx.run_until_parked();
}

fn at(cx: &mut VisualTestContext, name: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

fn tabs(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    (0..).map_while(|i| at(cx, &format!("tab-{i}"))).collect()
}

fn widths(cx: &mut VisualTestContext) -> Vec<f32> {
    tabs(cx).iter().map(|b| f32::from(b.size.width)).collect()
}

fn point_at(cx: &mut VisualTestContext, name: &str) {
    let at = at(cx, name).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn tabs_fold_where_there_is_no_room_for_their_names(cx: &mut TestAppContext) {
    let (_repo, _ws, cx) = six(cx, 1920.);
    let wide = widths(cx);
    assert!(wide.iter().all(|&w| w > 60.) && at(cx, "tab-letters").is_none(), "{wide:?}");
    // Narrower than with a button in each, but with names.
    sized(cx, 13., 1340., 300.);
    let narrow = widths(cx);
    assert!(narrow[0] < 168. && narrow[0] >= 80. && at(cx, "tab-letters").is_none(), "{narrow:?}");
    assert_eq!(narrow[2], wide[2], "the one shown keeps its name");
    let strip = at(cx, "tabs").unwrap();
    assert!(tabs(cx).iter().all(|t| t.left() >= strip.left() && t.right() <= strip.right()), "all are seen");
    sized(cx, 13., 1000., 300.);
    assert_eq!(widths(cx), [38., 38., wide[2], 38., 38., 38.]);
    let strip = at(cx, "tabs").unwrap();
    assert!(tabs(cx).iter().all(|t| t.left() >= strip.left() && t.right() <= strip.right()), "all are seen");
}

/// Whichever tab is shown, at any width: the ends that fade are beside it.
#[gpui::test]
fn the_tab_shown_is_whole_in_the_narrowest_window(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = six(cx, 800.);
    for (font, width) in [(13., 800.), (16., 800.), (11., 860.), (14., 960.)] {
        sized(cx, font, width, 300.);
        for i in [2, 5, 0, 4, 1, 3] {
            show(&ws, cx, i);
            let (strip, shown, new) = (at(cx, "tabs").unwrap(), tabs(cx)[i], at(cx, "new-tab").unwrap());
            let (scrolled, most) = ws.read_with(cx, |w, _| (-f32::from(w.strip.scroll.offset().x), f32::from(w.strip.scroll.max_offset().x)));
            let room = |hidden: f32| px(hidden.min(crate::soft_ends::FADE) - 0.5);
            assert!(shown.left() >= strip.left() + room(scrolled) && shown.right() <= strip.right() - room(most - scrolled), "{font} px, {width}, tab {i}: {shown:?} in {strip:?}, {scrolled} of {most}");
            assert!(new.left() >= strip.right() && new.right() < at(cx, "fetch").unwrap().left(), "{font} px, {width}: {new:?}");
        }
    }
}

/// A narrow tab has no room for its button, until the pointer is on it.
#[gpui::test]
fn a_narrow_tab_gets_its_button_under_the_pointer(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = six(cx, 1340.);
    let was = widths(cx);
    let buttons = |cx: &mut VisualTestContext| (0..6).filter(|i| at(cx, &format!("tab-close-{i}")).is_some()).collect::<Vec<_>>();
    assert_eq!(buttons(cx), [2]);
    point_at(cx, "tab-4");
    assert_eq!(buttons(cx), [2, 4]);
    let (tab, button) = (tabs(cx)[4], at(cx, "tab-close-4").unwrap());
    assert!(button.left() > tab.left() && button.right() < tab.right(), "{button:?} in {tab:?}");
    point_at(cx, "tab-1");
    assert_eq!(buttons(cx), [1, 2]);
    assert_eq!(widths(cx), was, "nothing moves");
    click(cx, "tab-close-1");
    assert_eq!(ws.read_with(cx, |w, _| (w.tabs.len(), w.active)), (5, 1));
}

/// The first click shows the tab, which moves what is under the pointer: another tab, a button or nothing
/// can be there by the second.
#[gpui::test]
fn a_double_click_keeps_the_tab_it_began_on(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = six(cx, 800.);
    let mut wrong = Vec::new();
    for width in [800., 1000.] {
        sized(cx, 13., width, 300.);
        for (shown, i) in (0..6).flat_map(|shown| (0..6).map(move |i| (shown, i))).filter(|(shown, i)| shown != i) {
            for part in [0.1, 0.5, 0.9] {
                show(&ws, cx, shown);
                ws.update(cx, |w, cx| w.tabs.iter().for_each(|t| t.update(cx, |r, _| r.temporary = true)));
                // As much of it as is seen.
                let seen = at(cx, &format!("tab-{i}")).unwrap().intersect(&at(cx, "tabs").unwrap());
                if seen.size.width < px(4.) {
                    continue;
                }
                let place = gpui::point(seen.left() + seen.size.width * part, seen.center().y);
                for click_count in 1..=2 {
                    cx.simulate_event(gpui::MouseDownEvent { position: place, button: MouseButton::Left, click_count, ..Default::default() });
                    cx.simulate_event(gpui::MouseUpEvent { position: place, button: MouseButton::Left, click_count, ..Default::default() });
                    cx.run_until_parked();
                }
                let (tabs, active, kept, switcher) = ws.read_with(cx, |w, cx| {
                    let kept = w.tabs.iter().enumerate().filter(|(_, t)| !t.read(cx).temporary).map(|(i, _)| i).collect::<Vec<_>>();
                    (w.tabs.len(), w.active, kept, w.switcher().is_some())
                });
                if (tabs, active, &kept, switcher) != (6, i, &vec![i], false) {
                    wrong.push((width, shown, i, part, tabs, active, kept, switcher));
                }
                assert_eq!(tabs, 6, "a tab was closed: {wrong:?}");
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Clicks that follow each other quickly on the button of one tab after the other close them all.
#[gpui::test]
fn quick_clicks_close_one_tab_after_the_other(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = six(cx, 1920.);
    show(&ws, cx, 0);
    for click_count in 1..=3 {
        let position = at(cx, "tab-close-0").unwrap().center();
        cx.simulate_event(gpui::MouseDownEvent { position, button: MouseButton::Left, click_count, ..Default::default() });
        cx.simulate_event(gpui::MouseUpEvent { position, button: MouseButton::Left, click_count, ..Default::default() });
        cx.run_until_parked();
    }
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 3);
}

/// What a tab leaves out is in its tooltip.
#[gpui::test]
fn a_tab_that_is_cut_says_its_name_under_the_pointer(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = six(cx, 1920.);
    let project = ws.read_with(cx, |w, cx| crate::tabs::project(w.tabs[1].read(cx)));
    let [name, kept] = ["", " · Double-click to keep"].map(|more| format!("tip: {project} · fix/low-power-mode{more}"));
    let tip = |cx: &mut VisualTestContext, tab: &str| {
        cx.simulate_mouse_move(gpui::point(px(5.), px(400.)), None, Modifiers::default());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        point_at(cx, tab);
        let said = |cx: &mut VisualTestContext, ms: u64| {
            cx.executor().advance_clock(Duration::from_millis(ms));
            cx.run_until_parked();
            [&name, &kept, "tip: Close tab"].map(|tip| at(cx, tip).is_some())
        };
        assert_eq!(said(cx, 250), [false; 3], "too soon");
        said(cx, 100)
    };
    assert_eq!(tip(cx, "tab-1"), [false; 3], "all of it is there");
    sized(cx, 13., 1000., 300.);
    assert_eq!(tip(cx, "tab-1"), [true, false, false]);
    ws.update(cx, |w, cx| w.tabs[1].update(cx, |r, cx| {
        r.temporary = true;
        cx.notify();
    }));
    ws.update(cx, |_, cx| cx.notify());
    assert_eq!(tip(cx, "tab-1"), [false, true, false]);
}

/// The button to fetch is an icon where the window is narrow, and says what it is doing all the same.
#[gpui::test]
fn in_a_narrow_window_fetch_is_an_icon(cx: &mut TestAppContext) {
    use crate::review::FetchState;
    let (repo, ws, cx) = six(cx, 900.);
    git(&repo.path, &["remote", "add", "origin", "."]);
    let review = active(&ws, cx);
    refresh(&review, cx);
    assert!(at(cx, "fetch-label").is_some());
    sized(cx, 13., 899., 300.);
    assert!(at(cx, "fetch-label").is_none());
    let was = at(cx, "fetch").unwrap();
    assert_eq!(was.size.width, was.size.height);
    let states = [FetchState::Running("origin".into()), FetchState::Failed("".into(), std::time::SystemTime::now()), FetchState::Idle];
    for state in states {
        let running = matches!(state, FetchState::Running(_));
        review.update(cx, |r, _| r.fetch = state);
        ws.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(250));
        cx.run_until_parked();
        assert_eq!((at(cx, "fetch").unwrap(), at(cx, "fetching").is_some()), (was, running));
    }
}

/// The colour under the letters of a folded tab, where it is painted and how much of it is seen.
fn marks(cx: &mut VisualTestContext) -> Vec<(f32, f32)> {
    let quads = cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window.painted_quads()
    });
    let mark = quads.iter().filter(|q| q.bounds.size.height == px(3.).scale(2.) && q.bounds.size.width == px(12.).scale(2.));
    let mut marks: Vec<_> = mark.map(|q| (q.bounds.intersect(&q.content_mask.bounds).left().0 / 2., q.background.as_solid().unwrap().a)).collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    marks
}

#[gpui::test]
fn tabs_fade_out_where_more_follow(cx: &mut TestAppContext) {
    let (_repo, ws, cx) = six(cx, 800.);
    let desktop = |s: &mut crate::persist::Settings| [true, false].into_iter().for_each(|light| *s.background_mut(light) = crate::backdrop::Background::Desktop);
    cx.update(|_, cx| crate::settings::update(cx, desktop));
    show(&ws, cx, 0);
    let strip = at(cx, "tabs").unwrap();
    let marks = marks(cx);
    let (whole, faint) = marks.split_at(marks.iter().position(|m| m.1 < 1.).unwrap());
    assert!(whole.len() >= 2 && whole.iter().all(|m| px(m.0) < strip.right() - px(crate::soft_ends::FADE)), "{marks:?}");
    assert!(faint.len() > 9 && faint.windows(2).all(|two| two[0].1 >= two[1].1) && faint[0].1 > 2. * faint.last().unwrap().1, "less and less to the right: {marks:?}");
    assert!(faint.iter().all(|m| px(m.0) >= strip.right() - px(crate::soft_ends::FADE + 1.)), "{marks:?} in {strip:?}");
}

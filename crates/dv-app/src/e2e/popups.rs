//! What opens under a control or over the window: one at a time, closed by its control or by a press
//! beside it.

use super::*;
use crate::ref_picker::PickSide;
use dv_core::compare::{Comparison, Loc, Preset};
use gpui::{Modifiers, Pixels, Point, point};

/// `feature`, whose `main` and itself are also on `origin`.
fn repo() -> Fixture {
    let repo = Fixture::new(&[("a.ts", lines(20, |i| format!("{i}")), lines(20, |i| format!("a {i}")))]);
    let up = repo.path.join(".git/up");
    git(&repo.path, &["clone", "-q", "--bare", ".", up.to_str().unwrap()]);
    git(&repo.path, &["remote", "add", "origin", up.to_str().unwrap()]);
    git(&repo.path, &["fetch", "-q", "origin"]);
    repo
}

/// All that is open.
fn opened(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    let review = active(ws, cx);
    let (switcher, keys) = ws.read_with(cx, |w, _| (w.switcher().is_some(), w.keys.is_some()));
    review.read_with(cx, |r, _| {
        let side = |side: PickSide| r.ref_picker.as_ref().is_some_and(|p| p.side == side);
        let all = [
            (side(PickSide::Base), "base"),
            (side(PickSide::Target), "target"),
            (r.compare_open, "options"),
            (r.filter_open, "filter"),
            (r.revision_picker.is_some(), "revisions"),
            (r.palette.is_some(), "palette"),
            (switcher, "switcher"),
            (keys, "keys"),
        ];
        all.into_iter().filter_map(|(open, name)| open.then_some(name)).collect()
    })
}

fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

const NONE: [&str; 0] = [];

#[gpui::test]
fn a_control_closes_what_it_opened(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    for (control, opens) in [("base-side", "base"), ("target-side", "target"), ("preset-custom", "base"), ("compare-options", "options"), ("filter-files", "filter"), ("new-tab", "switcher"), ("go-to-file", "palette")] {
        for _ in 0..2 {
            click(cx, control);
            assert_eq!(opened(&ws, cx), [opens], "{control} opens it");
            click(cx, control);
            assert_eq!(opened(&ws, cx), NONE, "{control} closes it");
        }
    }
}

#[gpui::test]
fn the_revisions_of_a_file_close_on_their_button(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    super::explorer::open_file(&ws, cx, "a.ts", super::explorer::version(Some("feature")));
    click(cx, "revision");
    assert_eq!(opened(&ws, cx), ["revisions"]);
    click(cx, "revision");
    assert_eq!(opened(&ws, cx), NONE);
}

#[gpui::test]
fn one_side_of_the_comparison_is_picked_right_after_the_other(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    click(cx, "base-side");
    click(cx, "target-side");
    assert_eq!(opened(&ws, cx), ["target"]);
    click(cx, "base-side");
    assert_eq!(opened(&ws, cx), ["base"]);
}

#[gpui::test]
fn a_press_beside_it_only_closes_it(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let split = ws.read_with(cx, |w, cx| w.state(cx).split);
    for control in ["base-side", "compare-options", "filter-files", "new-tab"] {
        click(cx, control);
        assert_eq!(opened(&ws, cx).len(), 1, "{control}");
        click(cx, if split { "view-unified" } else { "view-split" });
        assert_eq!(opened(&ws, cx), NONE, "{control}");
        assert_eq!(ws.read_with(cx, |w, cx| w.state(cx).split), split, "{control}: what is under it isn't clicked");
    }
}

type Opens = fn(&mut Review, &mut gpui::Window, &mut gpui::Context<Review>);

#[gpui::test]
fn one_is_open_at_a_time(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let open_all: [(&str, Opens); 4] = [
        ("base", |r, window, cx| r.open_ref_picker(PickSide::Base, window, cx)),
        ("options", |r, window, cx| r.toggle_compare(window, cx)),
        ("filter", |r, window, cx| r.open_filter(window, cx)),
        ("palette", |r, window, cx| r.open_palette(crate::palette::Mode::Files, window, cx)),
    ];
    for (first, open_first) in open_all {
        for (then, open_then) in open_all {
            if first != then {
                review.update(cx, |r, cx| r.close_overlays(cx));
                review.update_in(cx, open_first);
                cx.run_until_parked();
                review.update_in(cx, open_then);
                cx.run_until_parked();
                assert_eq!(opened(&ws, cx), [then], "{first}, then {then}");
            }
        }
    }
}

#[gpui::test]
fn all_of_a_refs_button_is_the_button(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::LocalBase), cx));
    refresh(&review, cx);
    for (side, name) in [("base-side", "base"), ("target-side", "target")] {
        let at = cx.debug_bounds(side).unwrap();
        // Beside the text at one end, and beyond LOCAL at the other.
        for x in [at.left() + px(4.), at.right() - px(4.)] {
            click_at(cx, point(x, at.center().y));
            assert_eq!(opened(&ws, cx), [name], "at {x:?} of {at:?}");
            click(cx, side);
        }
    }
    // LOCAL in it is a control of its own.
    let at = cx.debug_bounds("base-side").unwrap();
    click_at(cx, point(at.right() - px(30.), at.center().y));
    assert_eq!(opened(&ws, cx), NONE);
    assert_eq!(review.read_with(cx, |r, _| r.cmp.shown_locs(&r.subject.as_ref().unwrap().ref_context()).0), Loc::Remote);
}

/// With LOCAL and REMOTE in the refs' buttons, which take the most room then.
#[gpui::test]
fn the_comparison_bar_of_a_preset_stays_in_the_window(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::LocalBase), cx));
    refresh(&review, cx);
    for (font, window, side) in [(13., 1920., 320.), (13., 1440., 645.), (13., 960., 300.), (13., 960., 320.), (14., 960., 320.), (14., 960., 340.)] {
        cx.update(|_, cx| {
            crate::settings::update(cx, |s| s.ui_font_size = font);
            crate::ui::set_panels(cx, |p| p.side_w = side);
        });
        cx.simulate_resize(size(px(window), px(900.)));
        cx.run_until_parked();
        for control in ["presets", "base-side", "target-side", "swap", "compare-options"] {
            // The swap is among the options too: where there is no room it isn't in the bar.
            let Some(at) = cx.debug_bounds(control) else {
                assert_eq!((control, window), ("swap", 960.));
                continue;
            };
            assert!(at.right() <= px(window), "{font} px, {window}, {side}: {control} at {at:?}");
        }
    }
}

/// The longest word of the panel's tabs is whole beside a count, but in a narrow panel.
#[gpui::test]
fn the_panels_tabs_say_what_they_are(cx: &mut TestAppContext) {
    let repo = repo();
    for _ in 0..12 {
        let id = super::comments::leave(&repo, "a.ts", dv_core::comments::Side::New, (1, 1), "why?");
        super::comments::store(&repo).reply(id, Some("Claude"), "Because.").unwrap();
    }
    let (_ws, cx) = open(cx, &repo.path);
    // How wide the word is in the system's font, of its size: wider than in the one of tests.
    let word = 5.035;
    for (font, side) in [(13., crate::ui::SIDE_PANEL_W), (13., 300.), (14., 320.), (14., 645.), (16., 400.)] {
        cx.update(|_, cx| {
            crate::settings::update(cx, |s| s.ui_font_size = font);
            crate::ui::set_panels(cx, |p| p.side_w = side);
        });
        cx.simulate_resize(size(px(1920.), px(900.)));
        cx.run_until_parked();
        let [tab, says, count] = ["panel-comments", "panel-comments-label", "panel-comments-new"].map(|n| cx.debug_bounds(n).unwrap());
        // In the tab's outline, beside the count.
        let room = tab.size.width - px(2.) - (count.left() - says.right()) - count.size.width;
        assert!(room >= px(word * font), "{font} px, {side}: {room:?} of {:?}", px(word * font));
    }
}

#[gpui::test]
fn a_pop_up_keeps_the_keys_wherever_it_is_clicked(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "filter-files");
    click(cx, "kind-Code");
    cx.simulate_input("a.ts");
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| r.filter.text.clone()), "a.ts");
}

#[gpui::test]
fn a_mode_that_cant_be_chosen_isnt(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::Uncommitted), cx));
    refresh(&review, cx);
    let before = review.read_with(cx, |r, _| r.cmp);
    review.update_in(cx, |r, window, cx| r.toggle_compare(window, cx));
    cx.run_until_parked();
    for mode in ["mode-mb", "mode-direct"] {
        click(cx, mode);
        assert!(review.read_with(cx, |r, _| r.cmp == before), "{mode}");
    }
}

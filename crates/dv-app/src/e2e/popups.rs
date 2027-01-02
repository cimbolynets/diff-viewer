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
    git(&repo.path, &["remote", "set-head", "origin", "main"]);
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

/// Everything in the compare window that is clicked, and where it is.
fn compare_window(cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    let all = cx.debug_bounds("compare-window").expect("open");
    for control in ["compare-close", "compare-base", "compare-target", "base-local", "base-remote", "target-local", "target-remote", "swap-sides", "mode-mb", "mode-direct", "include-wip", "compare-fetch"] {
        let at = cx.debug_bounds(control).unwrap_or_else(|| panic!("no {control}"));
        assert!(at.left() >= all.left() && at.right() <= all.right() && at.bottom() <= all.bottom(), "{control} at {at:?} of {all:?}");
    }
    all
}

#[gpui::test]
fn the_compare_window_stays_where_it_opened(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for window in [1920., 960.] {
        cx.simulate_resize(size(px(window), px(900.)));
        review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::LocalBase), cx));
        refresh(&review, cx);
        click(cx, "compare-options");
        let was = compare_window(cx);
        assert!(was.left() >= px(0.) && was.right() <= px(window), "{was:?}");
        let clicks = ["preset-row-uncommitted", "preset-row-remotebase", "mode-direct", "base-local", "target-remote", "base-remote", "preset-row-localbase", "include-wip", "include-wip", "swap-sides"];
        for control in clicks {
            click(cx, control);
            refresh(&review, cx);
            assert_eq!(compare_window(cx), was, "after {control}");
        }
        click(cx, "compare-close");
        assert_eq!(opened(&ws, cx), NONE);
    }
}

#[gpui::test]
fn the_compare_window_sets_the_comparison(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    let set = |cx: &mut VisualTestContext, control: &str| {
        click(cx, control);
        refresh(&review, cx);
        review.read_with(cx, |r, _| (r.cmp.preset, r.cmp.merge_base, r.cmp.include_wip, r.cmp.range_label(&r.subject.as_ref().unwrap().ref_context())))
    };
    assert_eq!(set(cx, "preset-row-localbase"), (Preset::LocalBase, true, false, "main...feature".to_owned()));
    assert_eq!(set(cx, "base-remote").0, Preset::RemoteBase);
    assert_eq!(set(cx, "mode-direct"), (Preset::RemoteBase, false, false, "origin/main..feature".to_owned()));
    assert!(set(cx, "include-wip").2);
    assert!(!set(cx, "include-wip").2);
    assert_eq!(set(cx, "swap-sides").3, "feature..origin/main");
    let uncommitted = set(cx, "preset-row-uncommitted");
    assert_eq!(uncommitted.0, Preset::Uncommitted);
    assert_eq!(set(cx, "include-wip"), uncommitted, "its files are what it is about");
    // A tag has neither a local nor a remote branch.
    git(&repo.path, &["tag", "v1", "main"]);
    review.update(cx, |r, cx| r.set_explicit(dv_core::DiffSpec { base: "v1".into(), target: dv_core::Target::Rev("feature".into()), merge_base: true, context: 3 }, cx));
    refresh(&review, cx);
    for control in ["base-local", "target-remote", "include-wip"] {
        click(cx, control);
        assert!(review.read_with(cx, |r, _| r.explicit.is_some()), "{control}");
    }
    click(cx, "mode-direct");
    assert!(review.read_with(cx, |r, _| !r.explicit.as_ref().unwrap().merge_base));
    click(cx, "compare-fetch");
    review.read_with(cx, |r, _| assert_eq!(r.fetch_note(), "Fetched just now"));
}

/// In the smallest window the app has, and with large text.
#[gpui::test]
fn the_compare_window_scrolls_where_it_has_no_room(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = 16.));
    let window = size(px(800.), px(480.));
    cx.simulate_resize(window);
    click(cx, "compare-options");
    let seen = |cx: &mut VisualTestContext, name| {
        let at = cx.debug_bounds(name).unwrap();
        at.top() >= px(0.) && at.bottom() <= window.height
    };
    let all = cx.debug_bounds("compare-window").unwrap();
    assert!(all.top() >= px(0.) && all.bottom() <= window.height, "{all:?}");
    assert!(seen(cx, "compare-close") && seen(cx, "preset-row-uncommitted") && !seen(cx, "compare-fetch"));
    for _ in 0..8 {
        cx.simulate_event(gpui::ScrollEvent { position: all.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-60.))), ..Default::default() });
        cx.executor().advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
    }
    assert!(seen(cx, "compare-close") && seen(cx, "compare-fetch"));
}

/// A ref is typed in its button's place, with what there is listed beside it.
#[gpui::test]
fn refs_are_picked_in_the_compare_window(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["tag", "v1", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let (large, small) = (size(px(1440.), px(900.)), size(px(800.), px(480.)));
    for (font, window) in [(13., large), (13., small), (12., large), (14., large), (16., large), (17., large)] {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = font));
        cx.simulate_resize(window);
        review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::LocalBase), cx));
        refresh(&review, cx);
        click(cx, "compare-options");
        let was = cx.debug_bounds("compare-window").unwrap();
        for (button, side, typed) in [("compare-base", "base", "v1"), ("compare-target", "target", "main")] {
            let at = cx.debug_bounds(button).unwrap();
            click(cx, button);
            assert_eq!(opened(&ws, cx), [side, "options"]);
            assert_eq!(cx.debug_bounds("compare-window").unwrap(), was);
            let (field, list) = (cx.debug_bounds("ref-field").unwrap(), cx.debug_bounds("ref-picker").unwrap());
            assert_eq!(field, at, "{button} in {window:?}, {font} px");
            assert!(list.top() >= field.bottom() || list.bottom() <= field.top(), "{list:?} over {field:?}");
            assert!(list.top() >= px(0.) && list.bottom() <= window.height, "{list:?} in {window:?}");
            // The first escape is for the list, and so is a press beside it.
            cx.press("escape");
            assert_eq!(opened(&ws, cx), ["options"]);
            click(cx, button);
            click(cx, "compare-close");
            assert_eq!(opened(&ws, cx), ["options"]);
            click(cx, button);
            cx.simulate_input(typed);
            cx.press("enter");
            refresh(&review, cx);
            assert_eq!(opened(&ws, cx), ["options"]);
        }
        let spec = review.read_with(cx, |r, _| r.explicit.clone().unwrap());
        assert_eq!((spec.base.as_str(), &spec.target), ("v1", &dv_core::Target::Rev("main".into())));
        // From one side to the other by a press where the list leaves it free, and out of the window by its key.
        click(cx, "compare-target");
        let (base, list) = (cx.debug_bounds("compare-base").unwrap(), cx.debug_bounds("ref-picker").unwrap());
        if list.top() > base.bottom() {
            click(cx, "compare-base");
            assert_eq!(opened(&ws, cx), ["base", "options"]);
        }
        cx.press("cmd-l");
        assert_eq!(opened(&ws, cx), NONE);
    }
}

/// The bar's button for the same side is lit only by a list of its own.
#[gpui::test]
fn a_list_in_the_compare_window_leaves_the_bar_alone(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, cx) = open(cx, &repo.path);
    let drawn = |cx: &mut VisualTestContext, button: &'static str| -> Vec<String> {
        // Nothing is painted of what hasn't begun to fade in.
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let at = cx.debug_bounds(button).unwrap();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let at = at.scale(window.scale_factor());
            let near = |a: gpui::ScaledPixels, b: gpui::ScaledPixels| (a.0 - b.0).abs() <= 1.;
            let is_it = |q: &gpui::Bounds<gpui::ScaledPixels>| near(q.left(), at.left()) && near(q.right(), at.right()) && near(q.top(), at.top()) && near(q.bottom(), at.bottom());
            window.painted_quads().iter().filter(|q| is_it(&q.bounds)).map(|q| format!("{:?} {:?}", q.background, q.border_color)).collect()
        })
    };
    for (in_bar, in_window) in [("base-side", "compare-base"), ("target-side", "compare-target")] {
        click(cx, "compare-options");
        let unlit = drawn(cx, in_bar);
        assert!(!unlit.is_empty(), "{in_bar} is found");
        click(cx, in_window);
        assert!(cx.debug_bounds("ref-field").is_some());
        assert_eq!(drawn(cx, in_bar), unlit, "{in_bar}");
        cx.press("escape");
        cx.press("escape");
        click(cx, in_bar);
        assert_ne!(drawn(cx, in_bar), unlit, "{in_bar} with its own list");
        click(cx, in_bar);
    }
}

/// Also where branches have it in their names.
#[gpui::test]
fn head_is_typed_in_any_case(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["branch", "fix/header", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for (typed, is) in [("head", "HEAD"), ("Head~1", "HEAD~1"), ("HEAD", "HEAD"), ("header", "fix/header")] {
        review.update_in(cx, |r, window, cx| r.open_ref_picker(PickSide::Base, window, cx));
        cx.run_until_parked();
        cx.simulate_input(typed);
        cx.press("enter");
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| r.explicit.clone().unwrap().base), is, "{typed}");
    }
}

/// The tag goes with the branch it is about.
#[gpui::test]
fn the_compare_window_marks_the_detected_base(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["push", "-qu", "origin", "feature"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    let marked = |cx: &mut VisualTestContext, control: &str| {
        click(cx, control);
        refresh(&review, cx);
        ["compare-base-detected", "compare-target-detected"].map(|tag| cx.debug_bounds(tag).is_some())
    };
    for (control, want) in [
        ("preset-row-localbase", [true, false]),
        ("swap-sides", [false, true]),
        ("preset-row-remotebase", [true, false]),
        ("preset-row-upstream", [false, false]),
        ("preset-row-remotepr", [true, false]),
        ("preset-row-uncommitted", [false, false]),
    ] {
        assert_eq!(marked(cx, control), want, "{control}");
    }
}

#[gpui::test]
fn long_branches_fit_in_the_compare_window(cx: &mut TestAppContext) {
    let repo = repo();
    let branch = "fix/retry-failed-exports-and-report-progress-per-target-in-the-queue-of-the-workspace";
    git(&repo.path, &["checkout", "-qb", branch]);
    git(&repo.path, &["push", "-qu", "origin", branch]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for (font, window) in [(13., 1920.), (13., 960.), (16., 1920.), (16., 760.)] {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = font));
        cx.simulate_resize(size(px(window), px(900.)));
        refresh(&review, cx);
        click(cx, "compare-options");
        let all = compare_window(cx);
        assert!(all.left() >= px(0.) && all.right() <= px(window), "{font} px in {window}: {all:?}");
        // The switch beside a ref isn't pushed away by it.
        let [name, switch] = ["compare-target", "target-local"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(name.right() < switch.left() && name.size.width > px(150.), "{font} px in {window}: {name:?}");
        click(cx, "compare-close");
    }
}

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
    assert_eq!(review.read_with(cx, |r, _| r.cmp.shown_locs().0), Loc::Remote);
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
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("v1", "feature"), cx));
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

/// What each row of the compare window says, after `>` if it is what is compared, and `-` if it can't be picked.
fn preset_rows(review: &Entity<Review>, cx: &mut VisualTestContext) -> Vec<String> {
    use crate::compare_window::{Compares, PresetRow};
    let says = |PresetRow { preset, on, can, compares }| {
        let compares = match compares {
            Compares::Range(base, dots, target) => base + dots + &target,
            Compares::Words(words) => words,
        };
        format!("{}{}{}: {compares}", if on { ">" } else { "" }, if can { "" } else { "-" }, Preset::label(preset))
    };
    review.read_with(cx, |r, _| r.preset_rows().into_iter().map(says).collect())
}

#[gpui::test]
fn the_compare_window_says_what_was_picked_by_hand(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    let after = |cx: &mut VisualTestContext, control: &str| {
        click(cx, control);
        refresh(&review, cx);
        preset_rows(&review, cx)
    };
    let presets = ["Uncommitted: HEAD..working tree", "Local base: main...feature", ">Remote base: origin/main...feature", "Upstream: origin/feature..feature", "Remote PR: origin/main...origin/feature"];
    let rows = after(cx, "preset-row-remotebase");
    assert_eq!((&rows[..5], rows[5].as_str()), (&presets.map(str::to_owned)[..], "Custom: Any base and target"));
    // Its row leads to what there is to pick.
    click(cx, "preset-row-custom");
    assert_eq!(opened(&ws, cx), ["base", "options"]);
    cx.simulate_input("head~1");
    cx.press("enter");
    refresh(&review, cx);
    assert_eq!(opened(&ws, cx), ["options"]);
    let on = |rows: Vec<String>| rows.into_iter().filter(|r| r.starts_with('>')).collect::<Vec<_>>();
    assert_eq!(on(preset_rows(&review, cx)), [">Custom: HEAD~1...feature"]);
    assert_eq!(on(after(cx, "mode-direct")), [">Custom: HEAD~1..feature"]);
    // A preset's row says how it is compared now, and what the others would.
    assert_eq!(on(after(cx, "preset-row-localbase")), [">Local base: main...feature"]);
    assert_eq!(on(after(cx, "mode-direct")), [">Local base: main..feature"]);
    let swapped = after(cx, "swap-sides");
    assert_eq!(swapped[1..3], [">Local base: feature..main", "Remote base: origin/main...feature"]);
    after(cx, "swap-sides");
    assert_eq!(on(after(cx, "include-wip")), [">Local base: main..feature"], "the switch tells that");
    after(cx, "include-wip");
    assert_eq!(on(after(cx, "preset-row-uncommitted")), [">Uncommitted: HEAD..working tree"]);
    // Sides that no preset has are as good as picked.
    after(cx, "preset-row-localbase");
    assert_eq!(on(after(cx, "target-remote")), [">Custom: main...origin/feature"]);
    assert_eq!(on(after(cx, "target-local")), [">Local base: main...feature"]);
}

#[gpui::test]
fn a_preset_that_compares_the_base_branch_with_itself_is_off(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["checkout", "-q", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(
        preset_rows(&review, cx),
        ["Uncommitted: HEAD..working tree", "-Local base: main is the base branch", "Remote base: origin/main...main", "Upstream: origin/main..main", "-Remote PR: main is the base branch", ">Custom: main...feature"]
    );
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.preset_shown());
    // In the window, in the bar and by its key.
    for (preset, row, segment, key) in [(Preset::LocalBase, "preset-row-localbase", "preset-1", "alt-2"), (Preset::RemotePr, "preset-row-remotepr", "preset-4", "alt-5"), (Preset::RemoteBase, "preset-row-remotebase", "preset-2", "alt-3")] {
        let want = if preset == Preset::RemoteBase { preset } else { Preset::Upstream };
        let before = |cx: &mut VisualTestContext| {
            review.update(cx, |r, cx| r.pick_preset(Preset::Upstream, cx));
            refresh(&review, cx);
        };
        before(cx);
        click(cx, "compare-options");
        click(cx, row);
        assert_eq!(shown(cx), want, "{row}");
        click(cx, "compare-close");
        before(cx);
        click(cx, segment);
        assert_eq!(shown(cx), want, "{segment}");
        before(cx);
        cx.press(key);
        assert_eq!(shown(cx), want, "{key}");
    }
    // Nor do its sides lead there, in the window and in the bar.
    let compared = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.spec().unwrap().range());
    for (preset, controls) in [(Preset::RemoteBase, ["base-local", "target-remote"]), (Preset::Upstream, ["base-local", "target-remote"])] {
        for control in controls.into_iter().chain(["base-loc", "target-loc"]) {
            review.update(cx, |r, cx| r.pick_preset(preset, cx));
            refresh(&review, cx);
            let before = compared(cx);
            let in_bar = control.ends_with("loc");
            if !in_bar {
                click(cx, "compare-options");
            }
            click(cx, control);
            assert_eq!(compared(cx), before, "{control} of {preset:?}");
            if !in_bar {
                click(cx, "compare-close");
            }
        }
    }
    // The other way around there is something to see.
    review.update(cx, |r, cx| r.pick_preset(Preset::RemoteBase, cx));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.swap(cx));
    assert_eq!(compared(cx), "main...origin/main");
}

/// Whether uncommitted files are compared once `control` of the compare window is clicked.
fn has_uncommitted_after(review: &Entity<Review>, cx: &mut VisualTestContext, control: &str) -> bool {
    click(cx, control);
    refresh(review, cx);
    review.read_with(cx, |r, _| r.spec().unwrap().target == dv_core::Target::WorkingTree)
}

#[gpui::test]
fn uncommitted_files_are_compared_as_set_wherever_they_can_be(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    let after = |cx: &mut VisualTestContext, control: &str| has_uncommitted_after(&review, cx, control);
    assert!(!after(cx, "preset-row-localbase"));
    for on in [true, false] {
        assert_eq!(after(cx, "include-wip"), on);
        for control in ["mode-direct", "mode-mb", "base-remote", "base-local", "preset-row-upstream", "preset-row-remotebase", "preset-row-localbase"] {
            assert_eq!(after(cx, control), on, "{control}");
        }
        // These all have them, or can't have any: it can't be set there, and what was set is kept.
        for (control, has) in [("preset-row-uncommitted", true), ("preset-row-remotepr", false), ("target-remote", false)] {
            assert_eq!((after(cx, control), after(cx, "include-wip")), (has, has), "{control}");
            assert_eq!(after(cx, "preset-row-localbase"), on, "back from {control}");
        }
        after(cx, "target-remote");
        assert_eq!(after(cx, "target-local"), on);
        // Nor does swapping sides that can't have them.
        for control in ["preset-row-remotepr", "swap-sides", "base-local"] {
            assert!(!after(cx, control), "{control}");
        }
        review.read_with(cx, |r, _| assert_eq!((r.cmp.preset, r.cmp.swapped), (Preset::RemoteBase, true)));
        assert_eq!(after(cx, "swap-sides"), on);
    }
}

#[gpui::test]
fn uncommitted_files_are_set_for_refs_picked_by_hand_too(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    let after = |cx: &mut VisualTestContext, control: &str| has_uncommitted_after(&review, cx, control);
    let pick = |cx: &mut VisualTestContext, side: &str, rev: &str| {
        click(cx, side);
        cx.simulate_input(rev);
        cx.press("enter");
        refresh(&review, cx);
        preset_rows(&review, cx).pop().unwrap()
    };
    after(cx, "preset-row-localbase");
    assert!(after(cx, "include-wip"));
    assert_eq!(pick(cx, "compare-base", "HEAD~1"), ">Custom: HEAD~1...working tree");
    assert!(!after(cx, "include-wip"));
    assert_eq!(preset_rows(&review, cx).pop().unwrap(), ">Custom: HEAD~1...feature");
    assert!(!after(cx, "preset-row-localbase"), "left out by hand");
    for target in ["feature", "HEAD"] {
        assert_eq!(pick(cx, "compare-target", target), format!(">Custom: main...{target}"));
        assert!(after(cx, "include-wip"), "{target} is what is checked out here");
        assert!(after(cx, "preset-row-localbase"));
        assert!(!after(cx, "include-wip"));
    }
    // They aren't of another branch, and it can't be set there.
    assert!(after(cx, "include-wip"));
    pick(cx, "compare-target", "HEAD~1");
    assert!(!after(cx, "include-wip"));
    assert!(after(cx, "preset-row-localbase"));
}

#[gpui::test]
fn uncommitted_files_are_compared_as_set_once_the_app_is_started_again(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    // The app is quit on a preset that can't have them.
    for control in ["preset-row-localbase", "include-wip", "preset-row-remotepr"] {
        has_uncommitted_after(&review, cx, control);
    }
    click(cx, "compare-close");
    drop(review);
    let (ws, cx) = super::comments::restart(&repo, ws, cx);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    assert_eq!(preset_rows(&review, cx)[4], ">Remote PR: origin/main...origin/feature");
    assert!(has_uncommitted_after(&review, cx, "preset-row-localbase"));
    // And on refs picked by hand, as soon as they are set for those.
    assert!(!has_uncommitted_after(&review, cx, "include-wip"));
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", "feature"), cx));
    refresh(&review, cx);
    click(cx, "include-wip");
    click(cx, "compare-close");
    drop(review);
    let (ws, cx) = super::comments::restart(&repo, ws, cx);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    assert_eq!(preset_rows(&review, cx)[5], ">Custom: main...working tree");
    assert!(has_uncommitted_after(&review, cx, "preset-row-localbase"));
}

/// What is compared, as git writes it, and whether that is with uncommitted files where it can be set.
fn compared(review: &Entity<Review>, cx: &mut VisualTestContext) -> (String, Option<bool>) {
    refresh(review, cx);
    review.read_with(cx, |r, _| (r.spec().unwrap().range(), r.wip()))
}

const WITH_WIP: &str = "main...(working tree)";

/// They aren't those of what is checked out instead.
#[gpui::test]
fn uncommitted_files_are_of_the_target_that_was_picked(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for picked in ["feature", "heads/feature", "HEAD"] {
        let without = format!("main...{picked}");
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", picked), cx));
        assert_eq!(compared(&review, cx), (without.clone(), Some(false)));
        review.update(cx, |r, cx| r.toggle_wip(cx));
        assert_eq!(compared(&review, cx), (WITH_WIP.to_owned(), Some(true)), "{picked}");
        // Another branch, and none, as while one is rebased.
        for elsewhere in [["-b", "other"], ["--detach", "feature"]] {
            git(&repo.path, &["checkout", "-q", elsewhere[0], elsewhere[1]]);
            let there = if picked == "HEAD" { (WITH_WIP.to_owned(), Some(true)) } else { (without.clone(), None) };
            assert_eq!(compared(&review, cx), there, "{picked} with {elsewhere:?} checked out");
            git(&repo.path, &["checkout", "-q", "feature"]);
            assert_eq!(compared(&review, cx), (WITH_WIP.to_owned(), Some(true)), "{picked} back from {elsewhere:?}");
        }
        git(&repo.path, &["branch", "-q", "-D", "other"]);
        review.update(cx, |r, cx| r.toggle_wip(cx));
        assert_eq!(compared(&review, cx), (without, Some(false)));
    }
}

/// So is the target that a base was picked for, whatever is done to the two after that.
#[gpui::test]
fn uncommitted_files_are_of_the_branch_that_a_base_was_picked_for(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "compare-options");
    for control in ["preset-row-localbase", "include-wip", "compare-base"] {
        click(cx, control);
    }
    cx.simulate_input("HEAD~1");
    cx.press("enter");
    assert_eq!(compared(&review, cx), ("HEAD~1...(working tree)".to_owned(), Some(true)));
    click(cx, "mode-direct");
    git(&repo.path, &["checkout", "-q", "-b", "other"]);
    assert_eq!(compared(&review, cx), ("HEAD~1..feature".to_owned(), None));
    // It isn't the target once the two are swapped.
    click(cx, "swap-sides");
    git(&repo.path, &["checkout", "-q", "feature"]);
    assert_eq!(compared(&review, cx), ("feature..HEAD~1".to_owned(), None));
}

#[gpui::test]
fn a_recent_comparison_is_of_the_branch_that_was_picked(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    for (picked, without) in [("feature", "main...feature"), ("HEAD", "origin/main...feature")] {
        let review = active(&ws, cx);
        ws.update(cx, |w, _| w.recents.clear());
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", picked), cx));
        refresh(&review, cx);
        review.update(cx, |r, cx| r.toggle_wip(cx));
        refresh(&review, cx);
        let recent = ws.read_with(cx, |w, _| w.recents[0].clone());
        // Its uncommitted files are to be had only where it is checked out.
        for (args, compared_then) in [(vec!["-b", "other"], without), (vec!["feature"], WITH_WIP)] {
            git(&repo.path, &[&["checkout", "-q"], &args[..]].concat());
            ws.update(cx, |w, cx| w.refresh_repos(cx));
            cx.run_until_parked();
            ws.update_in(cx, |w, window, cx| w.open(w.spec_of(&recent), None, true, true, window, cx));
            cx.run_until_parked();
            assert_eq!(compared(&active(&ws, cx), cx).0, compared_then, "{picked} with {args:?}");
        }
        git(&repo.path, &["branch", "-q", "-D", "other"]);
    }
}

/// However one comes to them again, they are set as the switch shows them then.
#[gpui::test]
fn refs_shown_again_with_uncommitted_files_set_them_for_what_is_picked_next(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", "feature"), cx));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.toggle_wip(cx));
    refresh(&review, cx);
    let (look, spec) = review.read_with(cx, |r, _| (r.look().unwrap(), TabSpec { path: repo.path.clone(), explicit: r.explicit.clone(), ..TabSpec::default() }));
    for way in ["back", "asked for", "in a tab of its own"] {
        review.update(cx, |r, cx| r.toggle_wip(cx));
        assert_eq!(compared(&review, cx).1, Some(false), "{way}");
        match way {
            "back" => review.update(cx, |r, cx| r.look_again(look.clone(), cx)),
            "asked for" => review.update(cx, |r, cx| r.apply(&spec, cx)),
            _ => {
                ws.update_in(cx, |w, window, cx| w.background_tab(spec.clone(), window, cx));
                ws.update_in(cx, |w, window, cx| w.activate(w.tabs.len() - 1, window, cx));
            }
        }
        cx.run_until_parked();
        let review = active(&ws, cx);
        assert_eq!(compared(&review, cx), (WITH_WIP.to_owned(), Some(true)), "{way}");
        review.update(cx, |r, cx| r.pick_preset(Preset::Upstream, cx));
        assert_eq!(compared(&review, cx), ("origin/feature..(working tree)".to_owned(), Some(true)), "{way}");
    }
}

/// The app is quit while the branch isn't checked out, and started when it is again.
fn starts_with_uncommitted_files(picked: Option<&str>, cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| match picked {
        Some(target) => r.set_explicit(DiffSpec::merge_base("main", target), cx),
        None => r.pick_preset(Preset::LocalBase, cx),
    });
    refresh(&review, cx);
    review.update(cx, |r, cx| r.toggle_wip(cx));
    assert_eq!(compared(&review, cx), (WITH_WIP.to_owned(), Some(true)));
    git(&repo.path, &["checkout", "-q", "--detach"]);
    assert_eq!(compared(&review, cx).1, None);
    drop(review);
    let state = super::comments::quit(&repo, &ws, cx);
    drop(ws);
    git(&repo.path, &["checkout", "-q", "feature"]);
    let (ws, cx) = super::comments::start_again(state, cx);
    let review = active(&ws, cx);
    assert_eq!(compared(&review, cx), (WITH_WIP.to_owned(), Some(true)), "{picked:?}");
}

#[gpui::test]
fn uncommitted_files_are_compared_once_their_branch_is_back(cx: &mut TestAppContext) {
    starts_with_uncommitted_files(None, cx);
}

#[gpui::test]
fn uncommitted_files_are_compared_once_the_branch_that_was_picked_is_back(cx: &mut TestAppContext) {
    starts_with_uncommitted_files(Some("feature"), cx);
}

#[gpui::test]
fn the_branch_here_has_its_uncommitted_files_by_any_of_its_names(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["tag", "feature", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for (target, can) in [("refs/heads/feature", true), ("heads/feature", true), ("HEAD", true), ("refs/tags/feature", false), ("main", false), ("origin/feature", false)] {
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", target), cx));
        refresh(&review, cx);
        assert_eq!(review.read_with(cx, |r, _| r.wip()), can.then_some(false), "{target}");
    }
}

/// As told from the command line, and by what was read before.
#[gpui::test]
fn a_comparison_asked_for_sets_uncommitted_files_where_it_can_have_them(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("a.ts"), "changed\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let ask = |cx: &mut VisualTestContext, preset, include_wip| {
        let comparison = Some(Comparison { include_wip, ..Comparison::new(preset) });
        review.update(cx, |r, cx| r.apply(&TabSpec { comparison, ..TabSpec::default() }, cx));
        refresh(&review, cx);
        review.update(cx, |r, cx| r.pick_preset(Preset::Upstream, cx));
        refresh(&review, cx);
        review.read_with(cx, |r, _| r.cmp.include_wip)
    };
    assert!(ask(cx, Preset::LocalBase, true));
    assert!(ask(cx, Preset::RemotePr, false), "it says nothing of them");
    assert!(!ask(cx, Preset::LocalBase, false));
    // Of a tab that isn't read yet, too.
    for (wanted, preset, asked, then) in [(true, Preset::LocalBase, false, false), (false, Preset::LocalBase, true, true), (true, Preset::RemotePr, false, true)] {
        let spec = TabSpec { path: repo.path.clone(), wip: wanted, ..TabSpec::default() };
        let tab = ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
        let comparison = Some(Comparison { include_wip: asked, ..Comparison::new(preset) });
        tab.update(cx, |r, cx| r.apply(&TabSpec { comparison, ..TabSpec::default() }, cx));
        ws.update_in(cx, |w, window, cx| w.activate(w.tabs.len() - 1, window, cx));
        cx.run_until_parked();
        tab.update(cx, |r, cx| r.pick_preset(Preset::Upstream, cx));
        refresh(&tab, cx);
        assert_eq!(tab.read_with(cx, |r, _| r.cmp.include_wip), then, "{preset:?} {asked}, {wanted} before");
        ws.update_in(cx, |w, window, cx| w.close_tab(w.active, window, cx));
    }
    let review = active(&ws, cx);
    // A file that is nowhere, looked for in the default comparison: with them, as set.
    assert!(ask(cx, Preset::LocalBase, true));
    review.update(cx, |r, cx| r.show_file_anywhere("nowhere.ts".into(), None, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!((r.cmp.preset, r.cmp.include_wip), (Preset::RemoteBase, true));
        assert!(r.notice.is_some() && r.pending_target.is_none(), "not found");
    });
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

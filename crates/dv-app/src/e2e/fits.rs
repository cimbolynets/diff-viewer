//! Nothing is cut off at the interface font sizes and window widths people use.

use super::*;

/// Sets the interface font, the window's width and the width of the Files/Commits panel.
fn sized(cx: &mut VisualTestContext, font: f32, window: f32, side: f32) {
    cx.update(|_, cx| {
        crate::settings::update(cx, |s| s.ui_font_size = font);
        crate::ui::set_panels(cx, |p| p.side_w = side);
    });
    cx.simulate_resize(size(px(window), px(900.)));
    cx.run_until_parked();
}

#[track_caller]
fn right_of(cx: &mut VisualTestContext, name: &'static str) -> f32 {
    f32::from(cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).right())
}

#[gpui::test]
fn the_search_results_row_fits_its_panel(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update_in(cx, |r, window, cx| r.set_query_text("const", window, cx));
    cx.run_until_parked();
    for (font, side) in [(13., 300.), (14., 300.), (16., 300.), (14., 200.)] {
        sized(cx, font, 1440., side);
        let (button, panel) = (right_of(cx, "next-match"), right_of(cx, "side-panel"));
        assert!(button <= panel, "{font} px, {side} wide: the button ends at {button}, the panel at {panel}");
    }
}

#[gpui::test]
fn the_files_of_a_commit_show_their_counts(cx: &mut TestAppContext) {
    let name = "src/a-file-with-quite-a-long-name-for-the-panel.service.spec.ts";
    let repo = Fixture::new(&[(name, lines(40, |i| format!("a {i}")), lines(40, |i| format!("b {i}")))]);
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).update(cx, |r, cx| {
        r.set_panel(crate::commits_view::Panel::Commits, cx);
        r.select(crate::commits_view::Selection::Commit(0), cx);
    });
    cx.run_until_parked();
    // The rows: all changes, the commit, then its file.
    for (font, side) in [(13., 300.), (14., 300.), (16., 300.), (14., 200.)] {
        sized(cx, font, 1440., side);
        let (counts, panel) = (right_of(cx, "commit-file-counts-2"), right_of(cx, "side-panel"));
        assert!(counts <= panel, "{font} px, {side} wide: the counts end at {counts}, the panel at {panel}");
    }
}

#[gpui::test]
fn the_comparison_bar_fits_half_a_screen(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    for (font, window) in [(13., 1440.), (14., 1280.), (14., 960.), (13., 800.)] {
        sized(cx, font, window, 300.);
        let button = right_of(cx, "compare-options");
        assert!(button <= window, "{font} px: the options end at {button} of {window}");
    }
}

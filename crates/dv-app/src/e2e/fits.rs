//! Nothing is cut off at the interface font sizes and window widths people use.

use super::*;
use gpui::{Modifiers, MouseButton, MouseDownEvent};

/// Sets the interface font, the window's width and the width of the Files/Commits panel.
pub(super) fn sized(cx: &mut VisualTestContext, font: f32, window: f32, side: f32) {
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

/// What fills the window follows its round corners, inside the frame's border; at the edges of the
/// screen, and where the system draws the frame, they are square.
#[gpui::test]
fn what_fills_the_window_has_its_corners(cx: &mut TestAppContext) {
    use gpui::{Decorations, Tiling};
    let repo = search_repo();
    let (_, cx) = open(cx, &repo.path);
    cx.update(|_, cx| gpui_component::Theme::global_mut(cx).window_radius = px(12.));
    let at_left = Tiling { top: true, bottom: true, left: true, right: false };
    for (decorations, round) in [
        (Decorations::Server, [0.; 4]),
        (Decorations::Client { tiling: Tiling::default() }, [11.; 4]),
        (Decorations::Client { tiling: Tiling { right: true, ..Tiling::default() } }, [11., 0., 0., 11.]),
        (Decorations::Client { tiling: at_left }, [0.; 4]),
        (Decorations::Client { tiling: Tiling::tiled() }, [0.; 4]),
    ] {
        let window = cx.update(|window, _| window.window_handle());
        cx.simulate_window_decorations_change(window, decorations);
        let c = cx.update(|window, cx| crate::glass::window_corners(window, cx));
        assert_eq!([c.top_left, c.top_right, c.bottom_right, c.bottom_left], round.map(px), "{decorations:?}");
    }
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

/// The button for a commit's files is in one column with those above and below it in an opened commit,
/// and inside its row in the list.
#[gpui::test]
fn the_button_for_a_commits_files_is_in_line_with_what_is_around_it(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_, cx) = open(cx, &repo.path);
    cx.press("ctrl-2");
    cx.run_until_parked();
    for (font, side) in [(13., 300.), (14., 320.), (14., 645.)] {
        sized(cx, font, 1440., side);
        assert_eq!(right_of(cx, "browse-row-1"), right_of(cx, "commit-row-1") - 10., "the list, {font} px, {side} wide");
        click(cx, "commit-row-1");
        assert_eq!(right_of(cx, "browse-commit"), right_of(cx, "filter-files"), "a commit, {font} px, {side} wide");
        click(cx, "commit-back");
    }
}

#[gpui::test]
fn the_files_of_a_commit_show_their_counts(cx: &mut TestAppContext) {
    let name = "src/a-file-with-quite-a-long-name-for-the-panel.service.spec.ts";
    let repo = Fixture::new(&[(name, lines(40, |i| format!("a {i}")), lines(40, |i| format!("b {i}")))]);
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).update(cx, |r, cx| {
        r.set_panel(crate::commits_view::Panel::Commits, cx);
        r.select(nth(r, 0), cx);
    });
    cx.run_until_parked();
    // The rows: the folder, then its file.
    for (font, side) in [(13., 300.), (14., 300.), (16., 300.), (14., 200.)] {
        sized(cx, font, 1440., side);
        let (counts, panel) = (right_of(cx, "tree-counts-1"), right_of(cx, "side-panel"));
        assert!(counts <= panel, "{font} px, {side} wide: the counts end at {counts}, the panel at {panel}");
        // And what tells which commit it is, over them.
        let [bar, back, prev, next, subject] = ["commit-bar", "commit-back", "commit-prev", "commit-next", "commit-subject"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(bar.left() < back.left() && back.right() < prev.left() && next.right() < bar.right(), "{font} px, {side} wide: {back:?} {prev:?} {next:?} {bar:?}");
        assert!(back.bottom() < subject.top() && subject.bottom() < bar.bottom(), "{font} px, {side} wide: {subject:?} {bar:?}");
    }
}

#[gpui::test]
fn the_filter_menu_fits_its_panel(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "filter-files");
    for (font, side) in [(13., 300.), (14., 300.), (16., 300.), (14., 200.)] {
        sized(cx, font, 1440., side);
        let [menu, kind, funnel, panel] = ["filter-menu", "kind-Code", "filter-files", "side-panel"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(panel.left() <= menu.left() && menu.right() <= panel.right(), "{font} px, {side} wide: {menu:?} {panel:?}");
        assert!(menu.left() < kind.left() && kind.right() < menu.right(), "{font} px, {side} wide: {kind:?} {menu:?}");
        assert!(funnel.right() <= panel.right() && funnel.bottom() <= menu.top(), "{font} px, {side} wide: {funnel:?} {menu:?}");
    }
}

#[gpui::test]
fn what_is_on_a_comments_card_fits_in_it(cx: &mut TestAppContext) {
    let name = "src/a-file-with-quite-a-long-name-for-the-panel.service.spec.ts";
    let repo = Fixture::new(&[(name, lines(40, |i| format!("a {i}")), lines(40, |i| format!("b {i}")))]);
    let git = dv_core::Repo::new(&repo.path);
    let store = dv_core::comments::Store::open(&repo.path.join(".git/dv-state"), &git).unwrap();
    let commit = dv_core::repo::resolve(&git, "feature").unwrap().unwrap();
    let content = git.read_file(Some("feature"), name).unwrap().unwrap();
    for text in ["short", "A comment that takes more than the two rows it has in the list, however wide the panel is: it goes on, and on, and then on."] {
        let side = dv_core::comments::Side::New;
        let new = dv_core::comments::NewThread { branch: "feature", commit: &commit, uncommitted: false, path: name, side, start: 10, end: 14, text, content: &content };
        let id = store.add(&new).unwrap().id;
        for _ in 0..2 {
            store.reply(id, Some("Claude"), "An answer that is longer than the one row it has").unwrap();
        }
    }
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "panel-comments");
    for (font, side) in [(11., 300.), (13., 300.), (14., 300.), (16., 300.), (14., 200.), (14., 420.)] {
        sized(cx, font, 1440., side);
        let panel = cx.debug_bounds("side-panel").unwrap();
        for (card, reply, time) in [("comment-row-1", "comment-row-more-1", "comment-row-time-1"), ("comment-row-2", "comment-row-more-2", "comment-row-time-2")] {
            let [card, reply, time] = [card, reply, time].map(|n| cx.debug_bounds(n).unwrap());
            assert!(panel.left() < card.left() && card.right() < panel.right(), "{font} px, {side} wide: {card:?} {panel:?}");
            let [field, order] = ["comment-search", "comment-order"].map(|n| cx.debug_bounds(n).unwrap());
            assert_eq!((card.left(), card.right()), (field.left(), order.right()), "in line with the search field and its button");
            assert!(time.right() < card.right() && reply.right() < card.right(), "{font} px, {side} wide: {time:?} {reply:?} {card:?}");
            assert!(reply.bottom() < card.bottom() - px(4.), "{font} px, {side} wide: {reply:?} {card:?}");
        }
        for (card, number, last) in [("comment-row-1", "comment-row-number-1", "comment-row-message-1-3"), ("comment-row-2", "comment-row-number-2", "comment-row-message-2-3")] {
            let [card, number, last] = [card, number, last].map(|n| cx.debug_bounds(n).unwrap());
            assert!(number.left() > card.left() && number.top() > card.top(), "{font} px, {side} wide: {number:?} {card:?}");
            assert!(last.bottom() < card.bottom() - px(4.), "{font} px, {side} wide: {last:?} {card:?}");
        }
        let [one, two] = ["comment-row-1", "comment-row-2"].map(|n| cx.debug_bounds(n).unwrap().size.height);
        assert!(two > one, "two rows of text are higher than one");
        // With all its messages listed.
        click(cx, "comment-row-more-2");
        let [card, text, reply, more] = ["comment-row-2", "comment-row-message-2-1", "comment-row-message-2-3", "comment-row-more-2"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(text.bottom() <= more.top() && more.bottom() <= reply.top() && reply.bottom() < card.bottom() - px(4.), "{font} px, {side} wide: {text:?} {reply:?} {card:?}");
        assert!(reply.left() > card.left() && reply.right() < card.right() && more.right() < card.right(), "{font} px, {side} wide: {reply:?} {more:?} {card:?}");
        click(cx, "comment-row-more-2");
    }
}

/// Asked whether to delete a comment, the lines it is on are read still, beside the button.
#[gpui::test]
fn the_question_to_delete_a_comment_fits_its_card(cx: &mut TestAppContext) {
    let name = "src/a-file-with-quite-a-long-name-for-the-panel.service.spec.ts";
    let repo = Fixture::new(&[(name, lines(140, |i| format!("a {i}")), lines(140, |i| format!("b {i}")))]);
    let id = super::comments::leave(&repo, name, dv_core::comments::Side::New, (104, 120), "why?");
    super::comments::store(&repo).reply(id, Some("Claude"), "It is used.").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    click(cx, "panel-comments");
    for (preset, card) in [(dv_core::compare::Preset::LocalBase, "comment-row-1"), (dv_core::compare::Preset::Uncommitted, "comment-opened-1")] {
        review.update(cx, |r, cx| r.pick_preset(preset, cx));
        cx.run_until_parked();
        if card == "comment-opened-1" {
            click(cx, "comment-row-1");
        }
        for (font, side) in [(13., 250.), (14., 250.), (14., 270.), (14., 300.), (13., 320.), (14., 330.), (13., 360.), (14., 645.)] {
            sized(cx, font, 1440., side);
            review.update_in(cx, |r, window, cx| r.ask_to_delete(id, window, cx));
            cx.run_until_parked();
            let [card, lines, asks] = [card, "comment-lines-1", "comment-delete-now-1"].map(|n| cx.debug_bounds(n).unwrap_or_else(|| panic!("{n}: {font} px, {side} wide")));
            assert!(card.left() < lines.left() && (lines.right() <= asks.left() || side < 270.) && asks.right() < card.right(), "{font} px, {side} wide: {lines:?} {asks:?} {card:?}");
        }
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
    // Too narrow beside both panels for a line: the refs and the swap under the presets, all in view.
    sized(cx, 14., 960., 300.);
    let [panel, presets, swap, options] = ["side-panel", "presets", "swap", "compare-options"].map(|n| cx.debug_bounds(n).unwrap());
    assert!(presets.left() > panel.right() && options.top() < presets.bottom() && swap.top() >= presets.bottom(), "{presets:?} {swap:?} {options:?}");
    assert!(swap.right() <= px(960.) && options.right() <= px(960.), "{swap:?} {options:?}");
}

#[gpui::test]
fn the_diff_is_as_far_from_the_bar_in_one_line_and_in_two(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for (window, lowest) in [(1920., "presets"), (960., "swap")] {
        sized(cx, 14., window, 300.);
        let bar = cx.debug_bounds(lowest).unwrap();
        let gap = review.read_with(cx, |r, _| r.diff_scroll.bounds().top()) + px(crate::diff_pane::CARD_GAP) - bar.bottom();
        assert!((gap - px(16.)).abs() <= px(1.), "{window} wide: {gap}");
    }
}

/// Nor does it get to the round corner under it, at the end of the list; dragged there, it is at its end.
#[gpui::test]
fn a_scrollbar_stays_inside_its_panel(cx: &mut TestAppContext) {
    let files: Vec<_> = (0..90).map(|i| (format!("f{i}.ts"), "1\n".to_owned(), "2\n".to_owned())).collect();
    let repo = Fixture::new(&files.iter().map(|(p, a, b)| (&p[..], a.clone(), b.clone())).collect::<Vec<_>>());
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    sized(cx, 14., 1440., 300.);
    let from = cx.debug_bounds("side-scrollbar-thumb").unwrap().center();
    let to = from + gpui::point(px(0.), px(2000.));
    cx.simulate_mouse_move(from, None, Modifiers::default());
    cx.simulate_event(MouseDownEvent { position: from, click_count: 1, button: MouseButton::Left, ..Default::default() });
    for at in [from + gpui::point(px(0.), px(20.)), to, to] {
        cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default());
    }
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(-r.side_scroll.offset().y, r.side_scroll.max_offset().y));
    let [thumb, panel] = ["side-scrollbar-thumb", "side-panel"].map(|n| cx.debug_bounds(n).unwrap());
    assert!(thumb.bottom() <= panel.bottom() - px(crate::glass::SURFACE_RADIUS), "{thumb:?} in {panel:?}");
}

/// What shows that a panel's edge can be dragged is along the straight part of it, though all of the edge
/// can be.
#[gpui::test]
fn the_strip_on_a_panels_edge_leaves_its_round_corners(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    sized(cx, 14., 1440., 300.);
    let round = px(crate::glass::SURFACE_RADIUS);
    for (panel, edge, strip) in [("workspace-panel", "resize-sidebar", "resize-sidebar-strip"), ("side-panel", "resize-side-panel", "resize-side-panel-strip")] {
        let [panel, edge, strip] = [panel, edge, strip].map(|n| cx.debug_bounds(n).unwrap_or_else(|| panic!("no {n}")));
        assert!(strip.top() >= panel.top() + round && strip.bottom() <= panel.bottom() - round, "{strip:?} on {panel:?}");
        assert!(edge.top() <= panel.top() + px(1.) && edge.bottom() >= panel.bottom() - px(1.), "{edge:?} of {panel:?}");
    }
}

/// Over the code, they leave the comparison's bar its room, and the end of the last file in view.
#[gpui::test]
fn the_buttons_that_fold_all_files_are_over_the_diffs_corner(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for (font, window, side) in [(13., 1920., 320.), (13., 1440., 645.), (14., 960., 300.), (14., 960., 420.), (13., 800., 300.)] {
        sized(cx, font, window, side);
        let at = format!("{font} px, {window}, {side} wide");
        let [fold, unfold] = ["collapse-all", "expand-all"].map(|n| cx.debug_bounds(n).unwrap());
        let (area, end) = review.update(cx, |r, cx| {
            r.set_scroll_y(r.max_scroll());
            cx.notify();
            (r.diff_scroll.bounds(), r.shown.layout.total() - r.max_scroll())
        });
        let card = area.right() - px(crate::diff_pane::CARD_INSET);
        assert!(area.left() < fold.left() && fold.right() <= unfold.left() && unfold.right() < card, "{at}: {fold:?} {unfold:?} {area:?}");
        assert!(area.center().y < fold.top() && unfold.bottom() < area.bottom() - px(crate::diff_pane::HBAR_H), "{at}: {unfold:?} {area:?}");
        // Scrolled to the end, all of the last file is over them.
        assert!(area.top() + px(end) < fold.top(), "{at}: the last file ends at {end} of {area:?}, they are at {fold:?}");
    }
    click(cx, "collapse-all");
    review.read_with(cx, |r, _| assert_eq!(r.shown.doc.as_ref().unwrap().folded_count(), r.shown.doc.as_ref().unwrap().diff.files.len()));
    click(cx, "expand-all");
    review.read_with(cx, |r, _| assert_eq!(r.shown.doc.as_ref().unwrap().folded_count(), 0));
    // A file's own tab has nothing to fold.
    review.update(cx, |r, cx| r.open_file(0, None, cx));
    cx.run_until_parked();
    assert!(active(&ws, cx).read_with(cx, |r, _| r.file.is_some()) && cx.debug_bounds("collapse-all").is_none());
}

#[gpui::test]
fn both_rows_of_a_tab_fit_in_it(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    for font in [11., 13., 14., 16.] {
        sized(cx, font, 1440., 300.);
        let [tab, project, name] = ["tab-0", "tab-project", "tab-name"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(tab.top() < project.top() && project.bottom() <= name.top() && name.bottom() < tab.bottom(), "{font} px: {tab:?} {project:?} {name:?}");
        assert!(tab.top() > px(0.) && tab.bottom() < px(crate::theme::TITLE_BAR_H), "{font} px: {tab:?}");
    }
}

#[gpui::test]
fn with_many_tabs_the_active_one_and_the_button_stay_in_view(cx: &mut TestAppContext) {
    let mut names: Vec<String> = (0..13).map(|i| format!("src/file-{i}.ts")).collect();
    names.push("src/the-last-file-with-quite-a-long-name-for-a-tab.ts".into());
    let files: Vec<_> = names.iter().map(|n| (n.as_str(), "old\n".to_owned(), "new\n".to_owned())).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    sized(cx, 14., 960., 300.);
    let in_view = |cx: &mut VisualTestContext, tab: &'static str, window: f32| {
        let [tab, tabs, button] = [tab, "tabs", "new-tab"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(tabs.left() <= tab.left() && tab.right() <= tabs.right(), "{tab:?} in {tabs:?}");
        assert!(tabs.right() < button.left() && button.right() < px(window), "{tabs:?} {button:?}");
        assert!(button.size.width > px(20.), "{button:?}");
    };
    for i in 0..14 {
        diff.update(cx, |r, cx| r.open_file(i, None, cx));
        cx.run_until_parked();
        ws.update(cx, |w, cx| w.keep_tab(w.active, cx));
    }
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 15);
    for (i, tab) in [(14, "tab-14"), (0, "tab-0"), (9, "tab-9")] {
        ws.update_in(cx, |w, window, cx| w.activate(i, window, cx));
        cx.run_until_parked();
        in_view(cx, tab, 960.);
    }
    // Still so in a narrower window.
    sized(cx, 14., 880., 300.);
    in_view(cx, "tab-9", 880.);
    // And when something else in the bar takes more room.
    ws.update_in(cx, |w, window, cx| w.activate(14, window, cx));
    sized(cx, 11., 880., 300.);
    in_view(cx, "tab-14", 880.);
    sized(cx, 16., 880., 300.);
    in_view(cx, "tab-14", 880.);
    // Until the tabs are scrolled by hand.
    let at = cx.debug_bounds("tabs").unwrap().center();
    cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(4000.))), ..Default::default() });
    cx.run_until_parked();
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let [tab, tabs] = ["tab-0", "tabs"].map(|n| cx.debug_bounds(n).unwrap());
    assert!(tabs.left() <= tab.left() && tab.left() < tabs.right(), "{tab:?} in {tabs:?}");
    // Each opened beside the diff, so the last one is the first. Short names stay whole; a long
    // one gives way, but not all of it.
    let widths = |cx: &mut VisualTestContext| ["tab-9", "tab-1"].map(|n| f32::from(cx.debug_bounds(n).unwrap().size.width));
    sized(cx, 14., 4000., 300.);
    let [whole, longest] = widths(cx);
    // How wide the window is then depends on the font.
    let [short, long] = (2000..4000).rev().step_by(20).map(|w| {
        sized(cx, 14., w as f32, 300.);
        widths(cx)
    }).find(|w| w[1] < longest).unwrap();
    assert!((short - whole).abs() <= 1., "{short} of {whole}");
    assert!(long >= 168. && long < longest, "{long} of {longest}");
}

#[gpui::test]
fn both_panels_keep_their_controls_at_minimum_width(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| {
        p.sidebar_open = true;
        p.sidebar_w = 100.;
    }));
    for font in [11., 13., 14., 16.] {
        sized(cx, font, 800., 100.);
        let [workspace, label, side] = ["workspace-panel", "workspace-label", "side-panel"].map(|id| cx.debug_bounds(id).unwrap());
        assert!(workspace.size.width >= px(200.) && label.right() <= workspace.right());
        assert!(workspace.right() <= side.left() && side.size.width >= px(240.) && side.right() < px(600.));
        for (tab, text) in [("panel-files", "panel-files-label"), ("panel-commits", "panel-commits-label"), ("panel-comments", "panel-comments-label")] {
            let [tab, text] = [tab, text].map(|id| cx.debug_bounds(id).unwrap());
            assert!(tab.left() <= text.left() && text.right() <= tab.right(), "{font}: {text:?} in {tab:?}");
        }
    }
}

#[gpui::test]
fn large_numbers_fit_in_the_line_over_the_tree(cx: &mut TestAppContext) {
    // Some left out, so that the line says the most: one file with many lines, and many files.
    let mut files = vec![("src/a.rs".to_owned(), lines(2_000, |i| format!("old {i}")), lines(12_345, |i| format!("new {i}")))];
    files.extend((0..1_100).map(|i| (format!("src/m{}/f{i}.rs", i % 7), "a\n".to_owned(), "b\n".to_owned())));
    files.push(("src/b.test.ts".to_owned(), "a\n".to_owned(), "b\n".to_owned()));
    let files: Vec<_> = files.iter().map(|(n, a, b)| (n.as_str(), a.clone(), b.clone())).collect();
    let repo = Fixture::new(&files);
    let (_ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![crate::file_mark::Kind::Test]));
    cx.run_until_parked();
    for (font, side) in [(11., 300.), (13., 300.), (14., 300.), (16., 300.), (14., 250.), (14., 420.)] {
        sized(cx, font, 1440., side);
        let [funnel, field, panel, totals, row] = ["filter-files", "search-field", "side-panel", "totals", "tree-row-0"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(funnel.size.width == px(crate::ui::CONTROL_H) && funnel.right() < panel.right(), "{font} px, {side} wide: {funnel:?} {panel:?}");
        assert!(field.size.width > px(120.) && field.right() < funnel.left(), "{font} px, {side} wide: {field:?} {funnel:?}");
        let said = cx.debug_bounds("totals-said").unwrap();
        assert!(totals.bottom() <= row.top() && said.right() <= row.right() - px(8.), "{font} px, {side} wide: {said:?} {row:?}");
    }
}

#[gpui::test]
fn the_head_of_the_panel_is_even(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    for (font, side) in [(11., 250.), (13., 320.), (14., 320.), (14., 645.), (16., 645.)] {
        sized(cx, font, 1920., side);
        let says = format!("{font} px, {side} wide");
        let [tabs, field, filter, line, row] = ["panel-tabs", "search-field", "filter-files", "totals", "tree-row-0"].map(|n| cx.debug_bounds(n).unwrap());
        // One left edge and one right edge, from the tabs down to the rows.
        assert_eq!((tabs.left(), tabs.right()), (row.left(), row.right()), "{says}");
        assert_eq!((field.left(), filter.right()), (row.left(), row.right()), "{says}");
        assert!(field.right() < filter.left() && field.center().y == filter.center().y, "{says}: {field:?} {filter:?}");
        assert!(line.left() > row.left() && line.right() <= row.right(), "{says}: {line:?} {row:?}");
        // As far from one to the next, all the way.
        assert_eq!([field.top() - tabs.bottom(), line.top() - field.bottom()], [px(8.); 2], "{says}");
        assert!(row.top() > line.bottom() && row.top() - line.bottom() <= px(8.), "{says}: {line:?} {row:?}");
        let [files, commits, comments] = ["panel-files", "panel-commits", "panel-comments"].map(|n| cx.debug_bounds(n).unwrap().size.width);
        assert!((files - commits).abs() < px(1.) && (commits - comments).abs() < px(1.), "{says}: {files:?} {commits:?} {comments:?}");
    }
}

#[gpui::test]
fn each_list_of_the_panel_has_one_line_over_it(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    sized(cx, 14., 1440., 320.);
    let at = |cx: &mut VisualTestContext, names: [&'static str; 4]| names.map(|n| cx.debug_bounds(n));
    let [field, filter, totals, first] = at(cx, ["search-field", "filter-files", "totals", "tree-row-0"]);
    click(cx, "panel-commits");
    let commits = at(cx, ["search-field", "filter-files", "commits-summary", "commit-row-0"]);
    assert_eq!([commits[0], commits[1]], [field, filter]);
    assert!(cx.debug_bounds("totals").is_none(), "the files aren't listed here");
    assert_eq!(commits[2].unwrap().top(), totals.unwrap().top());
    assert_eq!(commits[3].unwrap().top(), first.unwrap().top());
    // What is found has a line of its own.
    click(cx, "panel-files");
    review.update_in(cx, |r, window, cx| r.set_query_text("const", window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("next-match").is_some() && cx.debug_bounds("totals").is_none());
    assert_eq!(at(cx, ["search-field", "filter-files", "panel-tabs", "panel-files"])[..2], [field, filter]);
}

#[gpui::test]
fn counts_end_in_line_with_and_without_removed_lines(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.rs", "a\n".into(), "a\nb\n".into()), ("b.rs", "a\n".into(), "b\n".into())]);
    let (_ws, cx) = open(cx, &repo.path);
    let [added, both] = ["tree-counts-0", "tree-counts-1"].map(|n| cx.debug_bounds(n).unwrap());
    assert_eq!(added.right(), both.right());
    let mono = gpui::font(crate::theme::mono_font());
    let width = cx.update(|window, _| crate::ui::text_width("+1", mono, crate::theme::tx(crate::theme::SMALL), window));
    assert!((added.size.width - width).abs() < px(1.), "nothing after the number: {added:?}, {width:?}");
}

#[gpui::test]
fn the_totals_end_in_line_with_the_counts_under_them(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    for (font, side) in [(11., 250.), (13., 312.), (14., 320.), (16., 645.)] {
        sized(cx, font, 1920., side);
        let (totals, counts) = (right_of(cx, "totals-said"), right_of(cx, "tree-counts-1"));
        assert!((totals - counts).abs() < 0.5, "{font} px, {side} wide: the totals end at {totals}, the counts at {counts}");
    }
}

#[gpui::test]
fn no_preset_is_cut_off_where_a_line_of_their_own_has_room(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    presets_fit(cx, 1240);
}

/// How many files aren't committed takes room too.
#[gpui::test]
fn the_number_of_uncommitted_files_cuts_no_preset_off(cx: &mut TestAppContext) {
    let repo = search_repo();
    for i in 0..12 {
        std::fs::write(repo.path.join(format!("new{i}.ts")), "x\n").unwrap();
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    assert_eq!(review.read_with(cx, |r, _| r.dirty), 12);
    presets_fit(cx, 1240);
}

/// Beside both panels, in windows `from` wide, where the presets have room in a line of their own.
fn presets_fit(cx: &mut VisualTestContext, from: usize) {
    let presets = ["preset-0", "preset-1", "preset-2", "preset-3", "preset-4", "preset-custom"];
    for font in [13., 14.] {
        for window in (from..=1920).step_by(8) {
            sized(cx, font, window as f32, 300.);
            let track = cx.debug_bounds("presets").unwrap();
            for preset in presets {
                let at = cx.debug_bounds(preset).unwrap();
                assert!(track.left() <= at.left() && at.right() <= track.right(), "{font} px, {window} wide: {preset} {at:?} cut off in {track:?}");
            }
        }
    }
}

#[gpui::test]
fn the_preset_in_use_is_in_view_in_a_narrow_window(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let in_view = |cx: &mut VisualTestContext, preset: &'static str| {
        let [preset, presets] = [preset, "presets"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(presets.left() <= preset.left() && preset.right() <= presets.right(), "{preset:?} in {presets:?}");
    };
    sized(cx, 14., 760., 300.);
    review.update(cx, |r, cx| r.set_explicit(dv_core::DiffSpec::direct("HEAD~1", "HEAD"), cx));
    cx.run_until_parked();
    in_view(cx, "preset-custom");
    review.update(cx, |r, cx| r.pick_preset(dv_core::compare::Preset::Uncommitted, cx));
    cx.run_until_parked();
    in_view(cx, "preset-0");
    // And when the window is made narrower.
    sized(cx, 14., 1440., 300.);
    review.update(cx, |r, cx| r.set_explicit(dv_core::DiffSpec::direct("HEAD~1", "HEAD"), cx));
    cx.run_until_parked();
    sized(cx, 14., 760., 300.);
    in_view(cx, "preset-custom");
}

#[gpui::test]
fn a_header_too_narrow_for_the_path_shows_the_files_name(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("packages/some-long-folder/src/node/server/bundled.ts", "a\n".into(), "b\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let bounds = |cx: &mut VisualTestContext| {
        let shown = cx.debug_bounds("header-path-0").unwrap();
        (shown, review.read_with(cx, |r, _| r.header_text.borrow().iter().find(|h| h.painted.get()).unwrap().layout.bounds()))
    };
    sized(cx, 14., 1440., 300.);
    let (shown, text) = bounds(cx);
    assert!(shown.left() == text.left() && text.right() <= shown.right() + px(1.), "{text:?} in {shown:?}");
    sized(cx, 14., 860., 300.);
    let (shown, text) = bounds(cx);
    assert!(text.size.width > shown.size.width && (text.right() - shown.right()).abs() < px(1.), "{text:?} in {shown:?}");
}

/// The Comments tab keeps its counter of comments with new answers in it, of two digits too; a
/// card too narrow for a new answer's time keeps its tag.
#[gpui::test]
fn the_marks_of_new_answers_fit_where_they_are(cx: &mut TestAppContext) {
    let name = "src/a.ts";
    let repo = Fixture::new(&[(name, lines(40, |i| format!("a {i}")), lines(40, |i| format!("b {i}")))]);
    let git = dv_core::Repo::new(&repo.path);
    let store = dv_core::comments::Store::open(&repo.path.join(".git/dv-state"), &git).unwrap();
    let commit = dv_core::repo::resolve(&git, "feature").unwrap().unwrap();
    let content = git.read_file(Some("feature"), name).unwrap().unwrap();
    for line in 1..=12 {
        let side = dv_core::comments::Side::New;
        let new = dv_core::comments::NewThread { branch: "feature", commit: &commit, uncommitted: false, path: name, side, start: line * 3, end: line * 3, text: "why?", content: &content };
        let id = store.add(&new).unwrap().id;
        store.reply(id, Some("Claude"), "An answer").unwrap();
    }
    let (ws, cx) = open(cx, &repo.path);
    for font in [11., 13., 14., 16.] {
        let mut whole = None;
        for side in [645., 400., 340., 320., 100.] {
            sized(cx, font, 1440., side);
            let [tab, label, counter] = ["panel-comments", "panel-comments-label", "panel-comments-new"].map(|n| cx.debug_bounds(n).unwrap());
            assert!(tab.left() <= label.left() && label.right() <= counter.left() && counter.right() <= tab.right(), "{font} px, {side} wide: {label:?} {counter:?} in {tab:?}");
            // Where people have it, the words are whole; narrower, they give way.
            let whole = *whole.get_or_insert(label.size.width);
            let room = match font as u32 { 11 | 13 => 320., 14 => 340., _ => 400. };
            if side >= room {
                assert_eq!(label.size.width, whole, "{font} px, {side} wide");
            }
        }
    }
    let review = active(&ws, cx);
    for window in [560., 700.] {
        sized(cx, 13., window, 320.);
        scroll_to(&review, cx, |r| r.card_top(crate::comments::CardId::Thread(1)).unwrap().0 - r.head_h() - 4.);
        let [message, tag] = ["message-1-2", "unseen-1-2"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(message.left() < tag.left() && tag.right() < message.right(), "{window} wide: {tag:?} in {message:?}");
    }
}

/// A comment resolved with an answer not seen yet, on a line changed since: its folded card has both
/// tags.
fn resolved_on_a_line_changed() -> (Fixture, u32) {
    let repo = super::comments::repo();
    let id = super::comments::leave(&repo, "src/a.ts", dv_core::comments::Side::New, (22, 22), "why?");
    let a = repo.path.join("src/a.ts");
    std::fs::write(&a, std::fs::read_to_string(&a).unwrap().replace("new3\n", "new3 = fixed\n")).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "fix"]);
    super::comments::store(&repo).resolve(id, Some("Claude"), Some("Fixed.")).unwrap();
    (repo, id)
}

/// A folded card as narrow as cards get keeps the tag of its new answers and its chevron in it.
#[gpui::test]
fn a_folded_card_at_its_narrowest_keeps_its_marks_in_it(cx: &mut TestAppContext) {
    let (repo, id) = resolved_on_a_line_changed();
    let (ws, cx) = open(cx, &repo.path);
    ws.update(cx, |w, cx| w.set_split(true, cx));
    // The sidebar hidden, the side panel as wide as it gets in a window half a screen wide, and in
    // one made narrower since: the card as narrow as cards get.
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.sidebar_open = false));
    for (window, side) in [(960., 645.), (960., 630.), (820., 630.), (960., 320.), (1440., 645.)] {
        sized(cx, 13., window, side);
        let [card, tag, chevron] = [format!("comment-{id}"), format!("folded-unseen-{id}"), format!("folded-chevron-{id}")].map(|n| cx.debug_bounds(Box::leak(n.into_boxed_str())).unwrap());
        // What became of its lines, between them, if it has room.
        let end = match cx.debug_bounds(Box::leak(format!("folded-tag-{id}").into_boxed_str())) {
            Some(pill) => {
                assert!(tag.right() < pill.left(), "{window}, {side}: {tag:?} {pill:?}");
                pill.right()
            }
            None => tag.right(),
        };
        assert!(card.left() < tag.left() && end < chevron.left() && chevron.right() < card.right(), "{window}, {side}: {tag:?} {chevron:?} in {card:?}");
    }
    assert!(cx.debug_bounds(Box::leak(format!("folded-tag-{id}").into_boxed_str())).is_some(), "where it has room");
}

/// A folded file's header counts its comments with new answers where its path keeps room beside
/// the counter; in a narrow diff the path keeps it.
#[gpui::test]
fn a_folded_files_header_counts_new_answers_where_its_path_keeps_room(cx: &mut TestAppContext) {
    let (repo, _) = resolved_on_a_line_changed();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = review.read_with(cx, |r, _| file_index(r, "src/a.ts"));
    review.update(cx, |r, cx| r.toggle_fold(a, cx));
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.sidebar_open = false));
    for split in [false, true] {
        ws.update(cx, |w, cx| w.set_split(split, cx));
        for (window, side, counted) in [(960., 340., true), (960., 645., false), (1440., 645., true)] {
            sized(cx, 13., window, side);
            let get = |cx: &mut VisualTestContext, n: String| cx.debug_bounds(Box::leak(n.into_boxed_str()));
            let [path, viewed] = [format!("header-path-{a}"), format!("viewed-{a}")].map(|n| get(cx, n).unwrap());
            let counter = get(cx, format!("header-comments-{a}-new"));
            assert_eq!(counter.is_some(), counted, "{split} {window}, {side}");
            if let Some(counter) = counter {
                assert!(path.right() <= counter.left() && counter.right() < viewed.left(), "{split} {window}, {side}: {counter:?}");
            }
            let area = review.read_with(cx, |r, _| r.diff_scroll.bounds());
            assert!(viewed.right() < area.right(), "{split} {window}, {side}: {viewed:?} in {area:?}");
            assert!(path.size.width > px(30.), "{split} {window}, {side}: {path:?}");
        }
    }
}

/// Of a branch that isn't checked out, the preset has no number: the files are another branch's.
#[gpui::test]
fn another_branchs_uncommitted_files_are_not_counted(cx: &mut TestAppContext) {
    let repo = search_repo();
    std::fs::write(repo.path.join("new.ts"), "x\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    assert!(cx.debug_bounds("preset-uncommitted-count").is_some());
    git(&repo.path, &["checkout", "-q", "main"]);
    let spec = TabSpec { path: repo.path.clone(), branch: Some("feature".into()), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, true, window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("preset-uncommitted-count").is_none());
}

/// Three tabs of files with long names beside the diff's, in a window too narrow for all of them, of a
/// repository with a remote.
fn tabs_with_a_remote(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let names = [1, 2, 3].map(|i| format!("src/file-{i}-with-quite-a-long-name-for-a-tab.ts"));
    let repo = Fixture::new(&names.each_ref().map(|n| (&n[..], "old\n".to_owned(), "new\n".to_owned())));
    git(&repo.path, &["remote", "add", "origin", "."]);
    git(&repo.path, &["fetch", "-q", "origin"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    for i in 0..3 {
        diff.update(cx, |r, cx| r.open_file(i, None, cx));
        cx.run_until_parked();
        ws.update(cx, |w, cx| w.keep_tab(w.active, cx));
    }
    (repo, ws, cx)
}

fn title_bar(cx: &mut VisualTestContext) -> Vec<Option<gpui::Bounds<gpui::Pixels>>> {
    ["tab-0", "tab-1", "tab-2", "tab-3", "new-tab", "fetch-room", "layout-scroll"].map(|n| cx.debug_bounds(n)).to_vec()
}

/// Its repository is read then.
#[gpui::test]
fn nothing_in_the_title_bar_moves_as_a_tab_is_first_opened(cx: &mut TestAppContext) {
    let (repo, ws, cx) = tabs_with_a_remote(cx);
    let (ws, cx) = super::comments::restart(&repo, ws, cx);
    sized(cx, 14., 1300., 300.);
    let was = title_bar(cx);
    assert!(was.iter().all(Option::is_some), "{was:?}");
    let held = hold("info");
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    assert_eq!(title_bar(cx), was, "until it is read");
    held.send(()).unwrap();
    cx.run_until_parked();
    assert_eq!(title_bar(cx), was);
}

/// Whatever the button to fetch says, and where there is nothing to fetch from. It is as wide as what it
/// says, at the end of its room.
#[gpui::test]
fn nothing_in_the_title_bar_moves_whatever_the_fetch_button_says(cx: &mut TestAppContext) {
    use crate::review::FetchState;
    use std::time::{Duration, SystemTime};
    let (repo, ws, cx) = tabs_with_a_remote(cx);
    let review = active(&ws, cx);
    for font in [11., 14., 16.] {
        sized(cx, font, 1300., 300.);
        let was = title_bar(cx);
        assert!(was.iter().all(Option::is_some), "{was:?}");
        let ages = [Some(0), Some(59 * 60), Some(23 * 3600), Some(29 * 86_400), Some(400 * 86_400), None].map(|age| (FetchState::Idle, age));
        let others = [FetchState::Running, FetchState::Failed("".into(), SystemTime::now())].map(|f| (f, None));
        for (state, age) in ages.into_iter().chain(others) {
            review.update(cx, |r, cx| {
                r.fetch = state;
                r.fetch_times.clear();
                r.fetch_times.extend(age.map(|s| ("origin".to_owned(), SystemTime::now() - Duration::from_secs(s))));
                cx.notify();
            });
            ws.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            assert_eq!(title_bar(cx), was, "{font} px, {age:?}");
            let [room, button, label] = ["fetch-room", "fetch", "fetch-label"].map(|n| cx.debug_bounds(n).unwrap());
            let ends = cx.debug_bounds("fetch-note").map_or(label.right(), |note| {
                assert!(note.left() >= label.right() + px(5.), "{font} px, {age:?}: {label:?} {note:?}");
                note.right()
            });
            // The room at its ends and the edges, and before what it says the icon and a gap.
            let around = [label.left() - button.left() - px(14. + 6.), button.right() - ends];
            assert!(around.iter().all(|&w| (w - px(13.)).abs() < px(1.)), "{font} px, {age:?}: {around:?}");
            assert!(button.left() >= room.left() && button.right() == room.right(), "{font} px, {age:?}: {button:?} in {room:?}");
        }
        review.update(cx, |r, _| r.fetch = FetchState::Idle);
    }
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    let (review, was) = (active(&ws, cx), title_bar(cx));
    git(&repo.path, &["remote", "remove", "origin"]);
    refresh(&review, cx);
    assert!(review.read_with(cx, |r, _| r.info.as_ref().unwrap().remote.is_none()));
    assert_eq!(title_bar(cx), was, "without a remote");
}

/// The app in a window whose frame it draws itself, with a shadow around it.
struct Framed(Entity<Workspace>);

impl gpui::Render for Framed {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::ParentElement;
        gpui_component::window_border().shadow_size(px(20.)).child(self.0.clone())
    }
}

#[gpui::test]
fn in_a_frame_of_its_own_the_app_keeps_to_what_is_inside(cx: &mut TestAppContext) {
    use gpui::{AppContext, Decorations};
    let repo = search_repo();
    open(cx, &repo.path);
    let spec = TabSpec { path: repo.path.clone(), ..TabSpec::default() };
    let (_, cx) = cx.add_window_view(|window, cx| Framed(cx.new(|cx| Workspace::new(State::default(), Some(spec), window, cx))));
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(window, Decorations::Client { tiling: Default::default() });
    sized(cx, 13., 1440., 320.);
    let inside = cx.update(|window, _| crate::ui::inside(window));
    assert_eq!(cx.debug_bounds("workspace").unwrap(), inside);
    assert_eq!((inside.origin, inside.size), (gpui::point(px(21.), px(21.)), size(px(1398.), px(858.))));
    // The panels' edges stay where they are under the pointer.
    for (edge, panel) in [("resize-sidebar", "workspace-panel"), ("resize-side-panel", "side-panel")] {
        let from = cx.debug_bounds(edge).unwrap().center();
        let was = cx.debug_bounds(panel).unwrap().right();
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        for by in [10., 40.] {
            cx.simulate_mouse_move(from + gpui::point(px(by), px(0.)), MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        }
        cx.simulate_mouse_up(from + gpui::point(px(40.), px(0.)), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let moved = f32::from(cx.debug_bounds(panel).unwrap().right() - was);
        assert!((moved - 40.).abs() <= 4., "{panel} by {moved}");
    }
}

#[gpui::test]
fn a_frame_of_its_own_resizes_from_every_edge(cx: &mut TestAppContext) {
    use gpui::{AppContext, Decorations, ResizeEdge, Tiling};
    let repo = search_repo();
    open(cx, &repo.path);
    let spec = TabSpec { path: repo.path.clone(), ..TabSpec::default() };
    let (framed, cx) = cx.add_window_view(|window, cx| Framed(cx.new(|cx| Workspace::new(State::default(), Some(spec), window, cx))));
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(window, Decorations::Client { tiling: Default::default() });
    sized(cx, 13., 1440., 320.);
    let inside = cx.update(|window, _| crate::ui::inside(window));
    let (left, top, right, bottom) = (f32::from(inside.left()), f32::from(inside.top()), f32::from(inside.right()), f32::from(inside.bottom()));
    let (x, y) = ((left + right) / 2., (top + bottom) / 2.);
    let edges = [
        (left, top, ResizeEdge::TopLeft),
        (x, top, ResizeEdge::Top),
        (right, top, ResizeEdge::TopRight),
        (right, y, ResizeEdge::Right),
        (right, bottom, ResizeEdge::BottomRight),
        (x, bottom, ResizeEdge::Bottom),
        (left, bottom, ResizeEdge::BottomLeft),
        (left, y, ResizeEdge::Left),
    ];
    let pressed = |cx: &mut VisualTestContext, x: f32, y: f32| {
        let before = cx.window_drags(window).len();
        cx.simulate_mouse_down(gpui::point(px(x), px(y)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(gpui::point(px(x), px(y)), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        cx.window_drags(window).split_off(before)
    };
    // On both sides of the line, also with something open over the whole window.
    for settings in [false, true] {
        for (x, y, edge) in edges {
            for by in [-3., 0., 2.] {
                let (dx, dy) = (if x == left { by } else if x == right { -by } else { 0. }, if y == top { by } else if y == bottom { -by } else { 0. });
                assert_eq!(pressed(cx, x + dx, y + dy), [Some(edge)], "{edge:?}, {by} inside, settings: {settings}");
            }
        }
        if !settings {
            cx.dispatch_action(crate::actions::OpenSettings);
            cx.run_until_parked();
        } else {
            assert!(framed.read_with(cx, |f, cx| f.0.read(cx).settings().is_some()), "a press on the edge closes nothing");
        }
    }
    cx.dispatch_action(crate::actions::OpenSettings);
    cx.run_until_parked();
    // The title bar between them moves it.
    assert_eq!(pressed(cx, x, top + 6.), [None]);
    // An edge that lies at the screen's doesn't resize.
    cx.simulate_window_decorations_change(window, Decorations::Client { tiling: Tiling { top: true, left: true, bottom: true, right: false } });
    sized(cx, 13., 1440., 320.);
    let inside = cx.update(|window, _| crate::ui::inside(window));
    assert_eq!(pressed(cx, f32::from(inside.center().x), f32::from(inside.top()) + 1.), [None]);
    assert_eq!(pressed(cx, f32::from(inside.right()) - 1., f32::from(inside.top()) + 1.), [Some(ResizeEdge::Right)]);
}

/// The rectangles of `color`, from which row of the screen's pixels to which, from the top down.
fn spans(color: impl Into<gpui::Background>, cx: &mut VisualTestContext) -> Vec<(f32, f32)> {
    let color = color.into();
    let quads = cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window.painted_quads()
    });
    let mut spans: Vec<(f32, f32)> = quads.iter().filter(|q| q.background == color).map(|q| (q.bounds.top().0, q.bounds.bottom().0)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    spans
}

/// The diff is there, no longer fading in.
fn faded_in(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

/// A row is as high as its font makes it, which at some scales of the screen is no whole number of its
/// pixels.
#[gpui::test]
fn rows_touch_at_every_scale_of_the_screen(cx: &mut TestAppContext) {
    let text = |what: &str| lines(80, |i| format!("{what} {i}"));
    let read = lines(40, |i| format!("- point {i}"));
    let names: Vec<String> = (0..12).map(|i| format!("src/n{i:02}.ts")).collect();
    let mut files = vec![("a.ts", "old\n".to_owned(), text("new")), ("b.md", "Old\n".to_owned(), read)];
    files.extend(names.iter().map(|n| (n.as_str(), "a\n".to_owned(), "b\n".to_owned())));
    let repo = Fixture::new(&files);
    for i in 0..12 {
        std::fs::write(repo.path.join("src/n00.ts"), format!("c{i}\n")).unwrap();
        git(&repo.path, &["commit", "-q", "-am", &format!("change {i}")]);
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let handle = cx.update(|window, _| window.window_handle());
    faded_in(cx);
    let mut apart = Vec::new();
    for scale in [2., 1., 1.25, 1.5, 1.75] {
        cx.simulate_window_scale_factor_change(handle, scale);
        for size in [12., 13., 14., 15., 16.] {
            cx.update(|_, cx| crate::settings::update(cx, |s| (s.code_font_size, s.ui_font_size, s.markdown_preview) = (size, size, true)));
            cx.run_until_parked();
            for (panel, row) in [(crate::commits_view::Panel::Files, "tree-row"), (crate::commits_view::Panel::Commits, "commit-row")] {
                review.update(cx, |r, cx| r.set_panel(panel, cx));
                cx.run_until_parked();
                let rows: Vec<_> = (1..9).map(|i| cx.debug_bounds(format!("{row}-{i}").leak()).unwrap_or_else(|| panic!("{row}-{i}"))).collect();
                let open = rows.windows(2).filter(|w| w[1].top() - w[0].bottom() > px(0.1)).count();
                if open > 0 {
                    apart.push(format!("{row}, {size} px at {scale}: {open} of {}", rows.len()));
                }
            }
            for split in [false, true] {
                if review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().split_file(0)) != split {
                    cx.dispatch_action(crate::actions::ToggleSplit);
                    cx.run_until_parked();
                }
                for (path, y) in [("a.ts", 0.), ("a.ts", 107.3), ("b.md", 0.), ("b.md", 61.7)] {
                    scroll_to(&review, cx, |r| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file_index(r, path)] as usize) + y);
                    let color = crate::theme::line_colors(dv_core::model::LineKind::Added).bg.unwrap();
                    let rows = spans(crate::theme::ca(color), cx);
                    let (open, of) = (rows.windows(2).filter(|w| w[1].0 > w[0].1).count(), rows.len());
                    if of < 10 || open > 0 {
                        apart.push(format!("{path} from {y}, split {split}, {size} px at {scale}: {open} of {of}"));
                    }
                }
            }
        }
    }
    assert!(apart.is_empty(), "{} are apart:\n{}", apart.len(), apart.join("\n"));
}

/// They are translucent: where two overlapped there would be a darker line.
#[gpui::test]
fn marks_of_the_overview_dont_overlap(cx: &mut TestAppContext) {
    let new = lines(300, |i| if i % 40 < 25 { format!("new {i}") } else { format!("old {i}") });
    let repo = Fixture::new(&[("a.ts", lines(300, |i| format!("old {i}")), new.clone()), ("b.ts", "old\n".into(), new)]);
    let (_ws, cx) = open(cx, &repo.path);
    let handle = cx.update(|window, _| window.window_handle());
    faded_in(cx);
    for scale in [2., 1., 1.25, 1.5, 1.75] {
        cx.simulate_window_scale_factor_change(handle, scale);
        for height in [871., 900., 933.] {
            cx.simulate_resize(size(px(1440.), px(height)));
            cx.run_until_parked();
            for color in [crate::theme::RULER_ADD, crate::theme::RULER_DEL] {
                let marks = spans(crate::theme::ca(color), cx);
                let over = marks.windows(2).filter(|w| w[1].0 < w[0].1).count();
                assert!(marks.len() > 3 && over == 0, "{over} of {} overlap, {height} px high at {scale}", marks.len());
            }
        }
    }
}

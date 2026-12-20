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
        store.reply(id, Some("Claude"), "An answer that is longer than the one row it has").unwrap();
    }
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "panel-comments");
    for (font, side) in [(11., 300.), (13., 300.), (14., 300.), (16., 300.), (14., 200.), (14., 420.)] {
        sized(cx, font, 1440., side);
        let panel = cx.debug_bounds("side-panel").unwrap();
        for (card, reply, time) in [("comment-row-1", "comment-row-more-1", "comment-row-time-1"), ("comment-row-2", "comment-row-more-2", "comment-row-time-2")] {
            let [card, reply, time] = [card, reply, time].map(|n| cx.debug_bounds(n).unwrap());
            assert!(panel.left() < card.left() && card.right() < panel.right(), "{font} px, {side} wide: {card:?} {panel:?}");
            let field = cx.debug_bounds("comment-search").unwrap();
            assert_eq!((card.left(), card.right()), (field.left(), field.right()), "in line with the search field");
            assert!(time.right() < card.right() && reply.right() < card.right(), "{font} px, {side} wide: {time:?} {reply:?} {card:?}");
            assert!(reply.bottom() < card.bottom() - px(4.), "{font} px, {side} wide: {reply:?} {card:?}");
        }
        let [one, two] = ["comment-row-1", "comment-row-2"].map(|n| cx.debug_bounds(n).unwrap().size.height);
        assert!(two > one, "two rows of text are higher than one");
        // With all its messages listed.
        click(cx, "comment-row-more-2");
        let [card, text, reply, more] = ["comment-row-2", "comment-row-message-2-1", "comment-row-message-2-2", "comment-row-more-2"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(text.bottom() <= reply.top() && reply.bottom() < card.bottom() - px(4.), "{font} px, {side} wide: {text:?} {reply:?} {card:?}");
        assert!(reply.left() > card.left() && reply.right() < card.right() && more.right() <= reply.right(), "{font} px, {side} wide: {reply:?} {more:?} {card:?}");
        click(cx, "comment-row-more-2");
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
    sized(cx, 14., 880., 300.);
    let [short, long] = widths(cx);
    sized(cx, 14., 4000., 300.);
    let [whole, longest] = widths(cx);
    assert!((short - whole).abs() <= 1., "{short} of {whole}");
    assert!(long >= 160. && long < longest, "{long} of {longest}");
}

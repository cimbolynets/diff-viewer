//! The files of a version beside a file's tab.

use super::*;
use crate::file_tab::{FileRef, Version};
use crate::review::ReviewEvent;

/// Changed: `src/app/main.ts` and, deleted, `src/gone.ts`. The others are as they were.
fn project() -> Fixture {
    let same = |text: &str| (text.to_owned(), text.to_owned());
    let of = |path: &'static str, (a, b): (String, String)| (path, a, b);
    let mut files = vec![
        of("README.md", same("# hi\n")),
        of("src/app/main.ts", ("main();\n".into(), "main(1);\n".into())),
        of("src/app/other.ts", same("export const other = 1\n")),
        of("src/gone.ts", ("gone\n".into(), String::new())),
        of("src/lib/deep/util.ts", same("export const util = 1\n")),
    ];
    let many: Vec<String> = (0..80).map(|i| format!("docs/page{i:02}.md")).collect();
    files.extend(many.iter().map(|p| (p.as_str(), "page\n".to_owned(), "page\n".to_owned())));
    let repo = Fixture::new(&files);
    git(&repo.path, &["rm", "-q", "-f", "src/gone.ts"]);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "change"]);
    repo
}

pub(super) fn version(rev: Option<&str>) -> Version {
    Version { rev: rev.map(str::to_owned), label: rev.unwrap_or("working tree").to_owned(), base: false, made_from: None }
}

/// Opens a whole file from the tab shown.
pub(super) fn open_file(ws: &Entity<Workspace>, cx: &mut VisualTestContext, path: &str, version: Version) -> Entity<Review> {
    let file = FileRef { path: path.into(), version };
    active(ws, cx).update(cx, |_, cx| cx.emit(ReviewEvent::OpenFile { file, line: None, keep: false, preview: None }));
    cx.run_until_parked();
    active(ws, cx)
}

pub(super) fn bounds(cx: &mut VisualTestContext, name: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

/// Which of `paths` (a folder's ends in `/`) are listed.
pub(super) fn listed<'a>(cx: &mut VisualTestContext, paths: &[&'a str]) -> Vec<&'a str> {
    paths.iter().copied().filter(|p| bounds(cx, &format!("explorer:{p}")).is_some()).collect()
}

const ALL: [&str; 9] =
    ["docs/", "src/", "src/app/", "src/app/main.ts", "src/app/other.ts", "src/gone.ts", "src/lib/deep/", "src/lib/deep/util.ts", "README.md"];

#[gpui::test]
fn a_file_is_shown_among_the_files_of_its_version(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let [panel, field, filter, tabs, row] = ["side-panel", "search-field", "filter-files", "panel-tabs", "tree-row-0"].map(|n| bounds(cx, n).unwrap());
    open_file(&ws, cx, "src/app/other.ts", version(Some("feature")));
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "src/app/", "src/app/main.ts", "src/app/other.ts", "src/lib/deep/", "README.md"]);
    // Nothing moves: each part of the panel is where its like was beside the diff.
    assert_eq!(["side-panel", "search-field", "explorer-fold"].map(|n| bounds(cx, n).unwrap()), [panel, field, filter]);
    assert_eq!(bounds(cx, "explorer-head").unwrap().center().y, tabs.center().y);
    let first = bounds(cx, "explorer:docs/").unwrap();
    assert_eq!((first.origin, first.size), (row.origin, row.size));
    // As it was before the change.
    open_file(&ws, cx, "src/app/other.ts", version(Some("main")));
    assert_eq!(listed(cx, &["src/gone.ts", "src/app/other.ts"]), ["src/gone.ts", "src/app/other.ts"]);
}

#[gpui::test]
fn a_file_clicked_takes_the_tab_and_the_tree_stays(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/app/other.ts", version(Some("feature")));
    click(cx, "explorer:src/lib/deep/");
    let rows = |cx: &mut VisualTestContext| ALL.map(|p| bounds(cx, &format!("explorer:{p}")));
    let before = rows(cx);
    assert!(before[7].is_some(), "the folder opened");
    click(cx, "explorer:src/app/main.ts");
    let main = active(&ws, cx);
    main.read_with(cx, |r, _| assert_eq!(r.file.as_ref().unwrap().path, "src/app/main.ts"));
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 2, "in the temporary tab");
    assert_eq!(rows(cx), before);
    // The file shown does nothing.
    click(cx, "explorer:src/app/main.ts");
    assert_eq!(active(&ws, cx), main);
    // Back to the one before, in the same tree.
    cx.press("cmd-[");
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(r.file.as_ref().unwrap().path, "src/app/other.ts"));
    assert_eq!(rows(cx), before);
    click(cx, "explorer-fold");
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "README.md"]);
}

#[gpui::test]
fn the_tree_scrolls_to_a_file_out_of_view_and_only_then(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let y = |r: &Entity<Review>, cx: &mut VisualTestContext| r.read_with(cx, |r, _| f32::from(-r.side_scroll.offset().y));
    let first = open_file(&ws, cx, "docs/page70.md", version(Some("feature")));
    let at = y(&first, cx);
    assert!(at > 0.);
    let (row, panel) = (bounds(cx, "explorer:docs/page70.md").unwrap(), bounds(cx, "side-panel").unwrap());
    assert!(row.top() > panel.top() && row.bottom() < panel.bottom(), "{row:?} {panel:?}");
    click(cx, "explorer:docs/page72.md");
    let next = active(&ws, cx);
    assert_ne!(next, first);
    assert_eq!(y(&next, cx), at);
    let above = open_file(&ws, cx, "docs/page05.md", version(Some("feature")));
    assert!(bounds(cx, "explorer:docs/page05.md").is_some());
    assert!(y(&above, cx) < at);
}

/// The tree beside a file is drawn to its ends from its first frame, wherever in it the file is
/// ([`crate::vlist::is_filled`] looks at each frame).
#[gpui::test]
fn the_tree_is_filled_wherever_the_file_is(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..120).map(|i| format!("file_{i:03}.txt")).collect();
    let files: Vec<(&str, String, String)> = names.iter().map(|n| (n.as_str(), "a\n".into(), "b\n".into())).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for n in [119, 60, 0, 118] {
        review.update(cx, |r, cx| r.open_file(n, None, cx));
        cx.run_until_parked();
        let rows = |cx: &mut VisualTestContext, i: usize| cx.debug_bounds(Box::leak(format!("explorer:file_{i:03}.txt").into_boxed_str()));
        let list = active(&ws, cx).read_with(cx, |r, _| r.side_scroll.bounds());
        assert!(rows(cx, n).is_some_and(|b| b.top() >= list.top() && b.bottom() <= list.bottom()), "file {n} is in view");
        cx.press("cmd-w");
        cx.run_until_parked();
        assert_eq!(active(&ws, cx), review);
    }
}

#[gpui::test]
fn the_working_trees_files_are_listed_as_they_are_now(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let file = open_file(&ws, cx, "src/app/main.ts", version(None));
    assert_eq!(listed(cx, &["src/app/main.ts", "src/app/new.ts"]), ["src/app/main.ts"]);
    std::fs::write(repo.path.join("src/app/new.ts"), "new\n").unwrap();
    refresh(&file, cx);
    assert_eq!(listed(cx, &["src/app/main.ts", "src/app/new.ts"]), ["src/app/main.ts", "src/app/new.ts"]);
    // A commit's are its own.
    open_file(&ws, cx, "src/app/main.ts", version(Some("feature")));
    assert_eq!(listed(cx, &["src/app/new.ts"]), [""; 0]);
}

#[gpui::test]
fn what_is_found_takes_the_place_of_the_files_until_it_is_cleared(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let file = open_file(&ws, cx, "src/app/other.ts", version(Some("feature")));
    file.update_in(cx, |r, window, cx| r.search_repository_for(Some("const util".into()), window, cx));
    cx.executor().advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    assert!(bounds(cx, "found-0").is_some() && listed(cx, &ALL).is_empty());
    click(cx, "found-0");
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(r.file.as_ref().unwrap().path, "src/lib/deep/util.ts"));
    assert!(bounds(cx, "found-0").is_some(), "the list goes along");
    click(cx, "clear-search");
    assert!(bounds(cx, "found-0").is_none());
    assert_eq!(listed(cx, &["src/lib/deep/util.ts", "src/app/other.ts"]), ["src/lib/deep/util.ts", "src/app/other.ts"]);
}

#[gpui::test]
fn the_panel_keys_work_beside_a_file(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let file = open_file(&ws, cx, "src/app/other.ts", version(Some("feature")));
    cx.press("cmd-b");
    cx.run_until_parked();
    assert!(bounds(cx, "side-panel").is_none());
    cx.press("ctrl-1");
    cx.run_until_parked();
    assert_eq!(listed(cx, &["src/app/other.ts"]), ["src/app/other.ts"]);
    // The commits and the comments are the diff's.
    for (key, panel) in [("ctrl-2", crate::commits_view::Panel::Commits), ("ctrl-3", crate::commits_view::Panel::Comments)] {
        let at = ws.read_with(cx, |w, _| w.tabs.iter().position(|t| *t == file).unwrap());
        click(cx, &format!("tab-{at}"));
        assert_eq!(active(&ws, cx), file);
        cx.press(key);
        cx.run_until_parked();
        assert_eq!(active(&ws, cx), diff);
        diff.read_with(cx, |r, _| assert_eq!(r.panel, panel));
    }
}

// ---- no file chosen yet ------------------------------------------------------------------

/// The path and the version of the file shown: an empty path while none is chosen.
pub(super) fn shown(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, String) {
    active(ws, cx).read_with(cx, |r, _| r.file.as_ref().map(|f| (f.path.clone(), f.version.label.clone())).expect("a file's tab"))
}

pub(super) fn tabs(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    ws.read_with(cx, |w, _| w.tabs.len())
}

pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.press(keys);
    cx.run_until_parked();
}

/// Picks item `n` (from 1) of the menu of what is drawn as `name`.
pub(super) fn pick(cx: &mut VisualTestContext, name: &str, n: usize) {
    let at = bounds(cx, name).unwrap_or_else(|| panic!("no {name}")).center();
    let button = gpui::MouseButton::Right;
    cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
    cx.simulate_event(gpui::MouseDownEvent { position: at, click_count: 1, button, ..Default::default() });
    cx.simulate_event(gpui::MouseUpEvent { position: at, click_count: 1, button, ..Default::default() });
    cx.run_until_parked();
    keys(cx, &"down ".repeat(n));
    keys(cx, "enter");
}

#[gpui::test]
fn going_from_file_to_file_shows_no_empty_tab(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/app/other.ts", version(Some("feature")));
    // The next one is slow to read.
    let held = hold("file");
    super::click(cx, "explorer:src/app/main.ts");
    // Meanwhile the one before is shown as it was, not a tab that is loading.
    assert!(bounds(cx, "loading").is_none());
    assert_eq!(drawn(&ws, cx), "src/app/other.ts");
    // Which is laid out at the width it will have.
    assert!(active(&ws, cx).read_with(cx, |r, _| r.area_w) > 0.);
    // Keys are for the one that comes.
    keys(cx, "cmd-p");
    assert!(active(&ws, cx).read_with(cx, |r, _| r.palette.is_some()));
    keys(cx, "escape");
    // A click on what is shown meanwhile doesn't keep them.
    let before = ws.read_with(cx, |w, cx| w.drawn_tab(cx)).unwrap();
    super::click(cx, "file-card");
    assert!(cx.update(|window, cx| before.read(cx).diff_focus.is_focused(window)));
    release(held, cx);
    assert_eq!(drawn(&ws, cx), "src/app/main.ts");
    let tab = active(&ws, cx);
    assert!(cx.update(|window, cx| tab.read(cx).diff_focus.is_focused(window)));
    // It comes in one piece: neither it nor the panel beside it fades in.
    assert!(!active(&ws, cx).read_with(cx, |r, _| r.doc_came.fading() || r.repo_came.fading()));
}

/// The file of the tab drawn.
fn drawn(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let tab = ws.read_with(cx, |w, cx| w.drawn_tab(cx)).expect("a tab drawn");
    tab.read_with(cx, |r, _| r.file.as_ref().map(|f| f.path.clone()).unwrap_or_default())
}

#[gpui::test]
fn the_files_of_what_is_shown_are_browsed_with_none_open(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let none = ("".to_owned(), "feature".to_owned());
    keys(cx, "cmd-shift-e");
    let tab = active(&ws, cx);
    assert_eq!((shown(&ws, cx), tabs(&ws, cx)), (none.clone(), 2));
    tab.read_with(cx, |r, _| assert!(r.temporary && r.shown.doc.is_none()));
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "README.md"], "every folder is closed");
    let empty = bounds(cx, "no-file").expect("the viewer is there");
    // A file takes the tab, where the viewer was.
    click(cx, "explorer:README.md");
    assert_eq!((shown(&ws, cx).0.as_str(), tabs(&ws, cx)), ("README.md", 2));
    assert!(bounds(cx, "no-file").is_none());
    assert_eq!(bounds(cx, "file-card"), Some(empty));
    keys(cx, "cmd-[");
    assert_eq!(shown(&ws, cx), none);
    keys(cx, "cmd-[");
    assert_eq!(active(&ws, cx), diff);
    keys(cx, "cmd-] cmd-]");
    assert_eq!(shown(&ws, cx).0, "README.md");
    // The diff is still what it was opened from: its marks are in the tree.
    assert_eq!(active(&ws, cx).read_with(cx, |r, cx| r.diff_of(cx)), Some(diff));
}

#[gpui::test]
fn one_tab_browses_a_version(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    keys(cx, "cmd-shift-e");
    let tab = active(&ws, cx);
    click(cx, "explorer:src/");
    click(cx, "tab-0");
    keys(cx, "cmd-shift-e");
    assert_eq!((active(&ws, cx), tabs(&ws, cx)), (tab.clone(), 2));
    assert!(bounds(cx, "explorer:src/app/").is_some(), "as it was left");
    // Kept, the files open beside it.
    ws.update(cx, |w, cx| w.keep_tab(1, cx));
    click(cx, "explorer:README.md");
    assert_eq!((shown(&ws, cx).0.as_str(), tabs(&ws, cx)), ("README.md", 3));
    assert!(ws.read_with(cx, |w, _| w.tabs.contains(&tab)));
}

#[gpui::test]
fn a_commits_files_are_browsed_as_it_has_them(cx: &mut TestAppContext) {
    let repo = project();
    git(&repo.path, &["rm", "-q", "src/lib/deep/util.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "no util"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    keys(cx, "cmd-shift-e");
    // A folder with only a folder in it is listed with that.
    assert_eq!(listed(cx, &ALL), ["docs/", "src/app/", "README.md"]);
    // Of the opened commit: the older one, under the newer.
    click(cx, "tab-0");
    keys(cx, "ctrl-2");
    click(cx, "commit-row-2");
    let sha = diff.read_with(cx, |r, _| commit_list(r).list[0].sha.to_string());
    keys(cx, "cmd-shift-e");
    assert_eq!(shown(&ws, cx), ("".to_owned(), sha[..7].to_owned()));
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "README.md"]);
    // Of one in the list, whichever is open.
    click(cx, "tab-0");
    click(cx, "commit-back");
    pick(cx, "commit-row-1", 1);
    let sha = diff.read_with(cx, |r, _| commit_list(r).list[1].sha.to_string());
    assert_eq!(shown(&ws, cx), ("".to_owned(), sha[..7].to_owned()));
}

#[gpui::test]
fn a_versions_files_are_browsed_from_its_row_or_its_head(cx: &mut TestAppContext) {
    let repo = project();
    git(&repo.path, &["rm", "-q", "src/lib/deep/util.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "no util"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let sha = |i: usize, cx: &mut VisualTestContext| diff.read_with(cx, |r, _| commit_list(r).list[i].sha[..7].to_owned());
    keys(cx, "ctrl-2");
    // All changes, the one shown: the target's files.
    click(cx, "browse-row-0");
    assert_eq!(shown(&ws, cx), ("".to_owned(), "feature".to_owned()));
    // Another one's own, which isn't shown for that.
    click(cx, "tab-0");
    click(cx, "browse-row-2");
    assert_eq!(shown(&ws, cx), ("".to_owned(), sha(0, cx)));
    assert!(diff.read_with(cx, |r, _| r.selection == crate::commits_view::Selection::All));
    // An open commit's, from its head.
    click(cx, "tab-0");
    click(cx, "commit-row-1");
    click(cx, "browse-commit");
    assert_eq!(shown(&ws, cx), ("".to_owned(), sha(1, cx)));
}

#[gpui::test]
fn beside_a_file_its_place_in_the_tree_is_shown(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let file = open_file(&ws, cx, "docs/page70.md", version(Some("feature")));
    let seen = |cx: &mut VisualTestContext| {
        let (row, panel) = (bounds(cx, "explorer:docs/page70.md"), bounds(cx, "side-panel"));
        row.zip(panel).is_some_and(|(r, p)| r.top() > p.top() && r.bottom() < p.bottom())
    };
    file.update(cx, |r, cx| {
        r.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!seen(cx));
    keys(cx, "cmd-shift-e");
    assert!(seen(cx));
    // Also in a closed folder, with the panel closed.
    click(cx, "explorer-fold");
    keys(cx, "cmd-b");
    keys(cx, "cmd-shift-e");
    assert!(seen(cx));
    assert_eq!((active(&ws, cx), tabs(&ws, cx)), (file, 2));
}

#[gpui::test]
fn with_no_file_the_keys_find_one_and_the_others_do_nothing(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    keys(cx, "cmd-shift-e");
    let tab = active(&ws, cx);
    for key in ["cmd-f", "ctrl-g", "cmd-a", "cmd-c", "alt-cmd-c", "cmd-e", "cmd-g", "d", "r", "n", "j", "c", "f", "m", "down", "end", "space", "escape"] {
        keys(cx, key);
        let open = tab.read_with(cx, |r, _| (r.palette.is_some(), r.find.is_some(), r.notice.clone()));
        assert_eq!(open, (false, false, None), "{key}");
    }
    assert_eq!((active(&ws, cx), shown(&ws, cx).0.as_str()), (tab.clone(), ""));
    // What is about a file isn't among the commands.
    let commands = |cx: &mut VisualTestContext| tab.read_with(cx, |r, cx| r.palette.as_ref().unwrap().read(cx).listed_commands());
    keys(cx, "cmd-shift-p");
    assert!(commands(cx).contains(&"Go to file") && !commands(cx).contains(&"Go to line") && !commands(cx).contains(&"Find in file"));
    keys(cx, "escape");
    keys(cx, "cmd-p");
    cx.simulate_input("other");
    keys(cx, "enter");
    assert_eq!((shown(&ws, cx).0.as_str(), tabs(&ws, cx)), ("src/app/other.ts", 2));
    // And what is found in the files.
    keys(cx, "cmd-[");
    keys(cx, "cmd-shift-f");
    cx.simulate_input("const util");
    cx.executor().advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    click(cx, "found-0");
    assert_eq!((shown(&ws, cx).0.as_str(), tabs(&ws, cx)), ("src/lib/deep/util.ts", 2));
}

#[gpui::test]
fn a_tab_with_no_file_is_there_after_a_restart(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    keys(cx, "cmd-shift-e");
    let state = ws.read_with(cx, |w, cx| w.state(cx));
    let state = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new(state, None, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx), ("".to_owned(), "feature".to_owned()));
    assert!(bounds(cx, "no-file").is_some());
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "README.md"]);
}

#[gpui::test]
fn files_of_a_version_that_is_gone(cx: &mut TestAppContext) {
    let repo = project();
    git(&repo.path, &["branch", "short-lived", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "", version(Some("short-lived")));
    assert!(bounds(cx, "no-file").is_some());
    git(&repo.path, &["branch", "-q", "-D", "short-lived"]);
    refresh(&tab, cx);
    assert!(bounds(cx, "no-file").is_none());
    tab.read_with(cx, |r, _| assert!(matches!(&r.state, crate::review::LoadState::Failed(e) if e.contains("short-lived"))));
    git(&repo.path, &["branch", "short-lived", "main"]);
    tab.update(cx, |r, cx| r.retry(cx));
    cx.run_until_parked();
    assert!(bounds(cx, "no-file").is_some() && bounds(cx, "explorer:README.md").is_some());
}

#[gpui::test]
fn branches_and_worktrees_are_browsed_from_the_sidebar(cx: &mut TestAppContext) {
    let repo = project();
    std::fs::write(repo.path.join("new.txt"), "new\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.sidebar_open = true));
    cx.run_until_parked();
    let at = |label: &str, ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let features = ws.read_with(cx, |w, _| w.repos[0].features(0));
        format!("feature-0-{}", features.iter().position(|f| f.label() == label).unwrap())
    };
    // Checked out: what is on disk.
    let row = at("feature", &ws, cx);
    pick(cx, &row, 2);
    assert_eq!((shown(&ws, cx), tabs(&ws, cx)), (("".to_owned(), "working tree".to_owned()), 2));
    assert!(bounds(cx, "explorer:new.txt").is_some());
    let row = at("main", &ws, cx);
    pick(cx, &row, 2);
    assert_eq!((shown(&ws, cx), tabs(&ws, cx)), (("".to_owned(), "main".to_owned()), 2));
    assert!(bounds(cx, "explorer:new.txt").is_none());
    click(cx, "explorer:src/");
    assert!(bounds(cx, "explorer:src/gone.ts").is_some());
    // The comparison, in a tab of its own.
    pick(cx, &row, 1);
    assert_eq!(tabs(&ws, cx), 3);
    active(&ws, cx).read_with(cx, |r, _| assert!(r.file.is_none() && r.branch.as_ref() == "main"));
}

/// Started again, the app has the folders beside a file open that were, also those closed since, which
/// the file isn't in; a file gone to from there in another version has those it is in open, as ever.
#[gpui::test]
fn the_folders_beside_a_file_are_as_they_were_when_the_app_is_started_again(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/app/other.ts", version(Some("feature")));
    super::click(cx, "explorer:src/lib/deep/");
    let there = ["docs/", "src/", "src/app/", "src/app/main.ts", "src/app/other.ts", "src/lib/deep/", "src/lib/deep/util.ts", "README.md"];
    assert_eq!(listed(cx, &ALL), there);
    let saved = |repo: &Fixture| crate::persist::State::load(&repo.path.join(".git/dv-state/workspace.json"));
    assert!(saved(&repo).tabs.iter().any(|t| t.folders.listed.contains("src/lib/deep")), "at once");
    let (ws, cx) = super::comments::restart(&repo, ws, cx);
    assert_eq!(listed(cx, &ALL), there);
    super::click(cx, "explorer:src/lib/deep/");
    let (ws, cx) = super::comments::restart(&repo, ws, cx);
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "src/app/", "src/app/main.ts", "src/app/other.ts", "src/lib/deep/", "README.md"]);
    super::click(cx, "explorer:src/lib/deep/");
    open_file(&ws, cx, "README.md", version(Some("main")));
    assert_eq!(listed(cx, &ALL), ["docs/", "src/", "README.md"]);
}

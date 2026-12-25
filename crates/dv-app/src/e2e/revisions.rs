//! A file's tab through the revisions of the comparison it is of.

use super::explorer::{bounds, keys, listed, open_file, pick, shown, tabs, version};
use super::*;
use crate::file_tab::{FileRef, Version};
use crate::review::LoadState;

fn write(repo: &Path, name: &str, text: &str) {
    let p = repo.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn commit(repo: &Path, subject: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", subject]);
}

fn sha(repo: &Path, rev: &str) -> String {
    let out = Command::new("git").arg("-C").arg(repo).args(["rev-parse", rev]).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// `src/app.ts`, 200 lines of which line 120 says `change`.
fn app(change: &str) -> String {
    lines(200, |i| if i == 120 { format!("change('{change}');") } else { format!("line({i});") })
}

/// On `feature`, after `main`:
/// - "App one" changes `src/app.ts`;
/// - "Docs" changes `README.md`;
/// - "Rename" makes `src/new.ts` of `src/old.ts`;
/// - "App two" changes `src/app.ts` again, and adds `src/added.ts`;
/// - "More docs" changes `README.md`.
fn project() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    git(&path, &["init", "-q"]);
    write(&path, "README.md", "# hi\n");
    write(&path, "src/app.ts", &app("base"));
    write(&path, "src/old.ts", &lines(9, |i| format!("old({i});")));
    write(&path, "src/lib/util.ts", "util();\n");
    for i in 0..60 {
        write(&path, &format!("docs/page{i:02}.md"), "page\n");
    }
    commit(&path, "Base");
    git(&path, &["checkout", "-q", "-b", "feature"]);
    write(&path, "src/app.ts", &app("one"));
    commit(&path, "App one");
    write(&path, "README.md", "# hi\n\none\n");
    commit(&path, "Docs");
    git(&path, &["mv", "src/old.ts", "src/new.ts"]);
    commit(&path, "Rename");
    write(&path, "src/app.ts", &app("two"));
    write(&path, "src/added.ts", "added();\n");
    commit(&path, "App two");
    write(&path, "README.md", "# hi\n\ntwo\n");
    commit(&path, "More docs");
    Fixture { _dir: dir, path }
}

/// What `src/app.ts` says on line 120.
fn change(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let text = active(ws, cx).read_with(cx, |r, _| contents(r));
    text.lines().nth(119).unwrap_or_default().trim_start_matches("change('").trim_end_matches("');").to_owned()
}

fn chip(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    active(ws, cx).update(cx, |r, cx| r.revision_chip_says(cx))
}

fn rows(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    active(ws, cx).read_with(cx, |r, cx| r.listed_revisions(cx))
}

/// Whether there is one to step to, older and newer.
fn steps(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, bool) {
    active(ws, cx).read_with(cx, |r, cx| r.placed(cx).map_or((false, false), |p| (p.steps[0].is_some(), p.steps[1].is_some())))
}

#[gpui::test]
fn a_file_is_stepped_through_its_versions_in_the_comparison(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    let one = &sha(&repo.path, "feature~4")[..7];
    assert_eq!((chip(&ws, cx), change(&ws, cx), steps(&ws, cx)), ("Target feature".into(), "two".into(), (true, false)));
    // "App two" is what it is in feature, and the commits after that didn't change it.
    keys(cx, "alt-down");
    assert_eq!((chip(&ws, cx), change(&ws, cx), steps(&ws, cx)), (format!("{one} App one"), "one".into(), (true, true)));
    click(cx, "revision-older");
    assert_eq!((chip(&ws, cx), change(&ws, cx), steps(&ws, cx)), ("Base main".into(), "base".into(), (false, true)));
    keys(cx, "alt-down");
    assert_eq!(chip(&ws, cx), "Base main");
    click(cx, "revision-newer");
    keys(cx, "alt-up alt-up");
    assert_eq!((chip(&ws, cx), change(&ws, cx)), ("Target feature".into(), "two".into()));
    // All in the one tab, and the way back is to where it was opened.
    assert_eq!((active(&ws, cx), tabs(&ws, cx)), (tab.clone(), 2));
    keys(cx, "alt-down");
    keys(cx, "cmd-[");
    assert!(active(&ws, cx).read_with(cx, |r, _| r.file.is_none()));
    keys(cx, "cmd-]");
    assert_eq!((active(&ws, cx), change(&ws, cx)), (tab, "one".into()), "as it was left");
}

#[gpui::test]
fn what_is_shown_is_of_its_revision_until_the_next_one_is_read(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    let rev = |cx: &mut VisualTestContext| tab.read_with(cx, |r, _| r.version(false).and_then(|v| v.rev));
    let reading = hold("file");
    keys(cx, "alt-down");
    // A lookup in what is shown is of what is shown.
    assert_eq!((change(&ws, cx), rev(cx).as_deref()), ("two".into(), Some("feature")));
    release(reading, cx);
    assert_eq!(change(&ws, cx), "one");
    assert_ne!(rev(cx).as_deref(), Some("feature"));
}

#[gpui::test]
fn the_reader_and_the_tree_stay_where_they_are(cx: &mut TestAppContext) {
    let repo = project();
    write(&repo.path, "a-first.md", "first\n");
    commit(&repo.path, "A file over the others");
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    click(cx, "explorer:docs/");
    tab.update(cx, |r, cx| {
        r.side_scroll.set_offset(gpui::point(px(0.), px(-900.)));
        cx.notify();
    });
    cx.run_until_parked();
    let at = |cx: &mut VisualTestContext| {
        let line = tab.read_with(cx, |r, _| r.shown.layout.top(row_of(r, "src/app.ts", 120)) - r.scroll_y());
        (line, bounds(cx, "explorer:src/app.ts"))
    };
    scroll_to(&tab, cx, |r| r.shown.layout.top(row_of(r, "src/app.ts", 110)));
    let before = at(cx);
    assert!(before.1.is_some());
    for key in ["alt-down", "alt-down", "alt-up", "alt-up"] {
        keys(cx, key);
        assert_eq!(at(cx), before, "{key}: {}", chip(&ws, cx));
    }
    // Also when its row is out of view: the tree isn't moved to it.
    tab.update(cx, |r, cx| {
        r.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    keys(cx, "alt-down");
    assert_eq!(tab.read_with(cx, |r, _| r.side_scroll.offset().y), px(0.));
    assert!(bounds(cx, "explorer:docs/page03.md").is_some());
    // A folder that was closed stays closed.
    click(cx, "explorer-fold");
    keys(cx, "alt-up");
    assert_eq!(listed(cx, &["docs/", "src/", "src/app.ts"]), ["docs/", "src/"]);
}

#[gpui::test]
fn a_renamed_file_is_followed(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/new.ts", version(Some("feature")));
    scroll_to(&tab, cx, |_| 0.);
    keys(cx, "alt-down");
    assert_eq!((shown(&ws, cx), steps(&ws, cx)), (("src/old.ts".into(), "main".into()), (false, true)));
    assert_eq!(listed(cx, &["src/old.ts", "src/new.ts"]), ["src/old.ts"]);
    keys(cx, "alt-up");
    assert_eq!(shown(&ws, cx), ("src/new.ts".into(), "feature".into()));
    // Through the pop-up too, whichever commit is picked.
    keys(cx, "cmd-l");
    cx.simulate_input("docs");
    // More docs, then Docs.
    keys(cx, "down enter");
    assert_eq!((shown(&ws, cx).0, chip(&ws, cx)), ("src/old.ts".into(), format!("{} Docs", &sha(&repo.path, "feature~3")[..7])));
}

#[gpui::test]
fn a_revision_is_picked_from_the_list(cx: &mut TestAppContext) {
    let repo = project();
    git(&repo.path, &["branch", "other", "feature~4"]);
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    click(cx, "revision");
    // The newest first.
    let all = ["More docs", "● App two", "Rename", "Docs", "● App one", "Base main"];
    assert_eq!(rows(&ws, cx), [&["working tree", "> Target feature"], &all[..]].concat());
    // The one shown is selected, and is the one to go from.
    keys(cx, "down down enter");
    let four = &sha(&repo.path, "feature~1")[..7];
    assert_eq!((chip(&ws, cx), change(&ws, cx), rows(&ws, cx).len()), (format!("{four} App two"), "two".into(), 0));
    keys(cx, "cmd-l");
    assert_eq!(rows(&ws, cx)[3], "> ● App two");
    // Steps go on with it open.
    keys(cx, "alt-down");
    assert_eq!((chip(&ws, cx).ends_with("App one"), rows(&ws, cx)[6].as_str()), (true, "> ● App one"));
    keys(cx, "escape");
    assert_eq!((rows(&ws, cx).len(), chip(&ws, cx).ends_with("App one")), (0, true));
    // The keys are the file's again.
    keys(cx, "alt-down");
    assert_eq!(chip(&ws, cx), "Base main");
    // What is picked is gone to: the way back is to what was shown.
    click(cx, "revision");
    click(cx, "revision-1");
    assert_eq!(chip(&ws, cx), "Target feature");
    keys(cx, "cmd-[");
    assert_eq!((chip(&ws, cx), change(&ws, cx)), ("Base main".into(), "base".into()));
    keys(cx, "cmd-]");
    assert_eq!((chip(&ws, cx), change(&ws, cx)), ("Target feature".into(), "two".into()));
    assert_eq!(tabs(&ws, cx), 2);
}

#[gpui::test]
fn a_revision_is_found_by_what_is_typed(cx: &mut TestAppContext) {
    let repo = project();
    git(&repo.path, &["branch", "other", "main"]);
    git(&repo.path, &["tag", "v1.0.0", "feature~4"]);
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    let typed = |text: &str, cx: &mut VisualTestContext| {
        keys(cx, "cmd-l");
        assert!(!rows(&ws, cx).is_empty());
        cx.simulate_input(text);
        cx.run_until_parked();
        rows(&ws, cx)
    };
    assert_eq!(typed("app one", cx), ["> ● App one"]);
    keys(cx, "escape");
    let two = sha(&repo.path, "feature~1");
    assert_eq!(typed(&two[..6], cx), ["> ● App two"]);
    keys(cx, "escape");
    assert_eq!(typed("base", cx), ["> Base main", "Use base"]);
    keys(cx, "escape");
    // The ends aren't there twice.
    assert_eq!(typed("main", cx), ["> Base main"]);
    keys(cx, "escape");
    // A branch that isn't of the comparison.
    assert_eq!(typed("other", cx), ["> other"]);
    keys(cx, "enter");
    assert_eq!((shown(&ws, cx), change(&ws, cx), steps(&ws, cx)), (("src/app.ts".into(), "other".into()), "base".into(), (false, true)));
    // A tag on one of the commits: where that is.
    assert_eq!(typed("v1", cx), ["> v1.0.0", "Use v1"]);
    keys(cx, "enter");
    assert_eq!((chip(&ws, cx), steps(&ws, cx)), ("v1.0.0 App one".into(), (true, true)));
    // Any other, if there is one.
    assert_eq!(typed("feature~2", cx), ["> Use feature~2"]);
    keys(cx, "enter");
    assert_eq!((shown(&ws, cx).1, chip(&ws, cx)), ("feature~2".into(), "feature~2 Rename".into()));
    assert_eq!(typed("nowhere", cx), ["> Use nowhere"]);
    keys(cx, "enter");
    assert_eq!((rows(&ws, cx), shown(&ws, cx).1), (vec!["> Use nowhere".to_owned()], "feature~2".into()), "still open");
}

#[gpui::test]
fn a_revision_checked_for_what_was_typed_before_isnt_shown(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    keys(cx, "cmd-l");
    cx.simulate_input("feature~2");
    cx.run_until_parked();
    let checking = hold("revision");
    keys(cx, "enter");
    cx.simulate_input("x");
    cx.run_until_parked();
    release(checking, cx);
    assert_eq!(shown(&ws, cx).1, "feature");
    assert!(!rows(&ws, cx).is_empty(), "still open");
}

#[gpui::test]
fn a_revision_without_the_file(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/added.ts", version(Some("feature")));
    let card = bounds(cx, "file-card").unwrap();
    assert_eq!(steps(&ws, cx), (false, false), "it has one version");
    keys(cx, "cmd-l");
    keys(cx, "home down enter");
    keys(cx, "cmd-l");
    cx.simulate_input("base");
    keys(cx, "enter");
    assert_eq!((shown(&ws, cx), steps(&ws, cx)), (("src/added.ts".into(), "main".into()), (false, true)));
    tab.read_with(cx, |r, _| assert!(r.shown.doc.is_none() && matches!(r.state, LoadState::Ready)));
    // Where the file was, nothing moved.
    assert_eq!(bounds(cx, "no-lines"), Some(card));
    assert_eq!(listed(cx, &["src/app.ts", "src/added.ts"]), ["src/app.ts"]);
    keys(cx, "alt-up");
    assert_eq!((shown(&ws, cx).1, bounds(cx, "no-lines")), ("feature".into(), None));
    tab.read_with(cx, |r, _| assert_eq!(contents(r), "added();\n"));
    // It isn't faded in, nor the tree beside it, as a tab's first file is.
    assert!(!tab.read_with(cx, |r, _| r.doc_came.fading()));
    assert_eq!(bounds(cx, "file-card"), Some(card));
}

#[gpui::test]
fn all_the_files_are_stepped_through_every_commit(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    keys(cx, "cmd-shift-e");
    click(cx, "explorer:src/");
    assert_eq!((chip(&ws, cx), steps(&ws, cx)), ("Target feature".into(), (true, false)));
    let files = ["src/added.ts", "src/app.ts", "src/new.ts", "src/old.ts"];
    let mut seen = Vec::new();
    while steps(&ws, cx).0 {
        keys(cx, "alt-down");
        let says = chip(&ws, cx);
        seen.push((says.split_once(' ').unwrap().1.to_owned(), listed(cx, &files)));
    }
    let of = |s: &str, files: &[&'static str]| (s.to_owned(), files.to_vec());
    let (old, new) = (["src/app.ts", "src/old.ts"], ["src/app.ts", "src/new.ts"]);
    assert_eq!(seen, [of("App two", &files[..3]), of("Rename", &new), of("Docs", &old), of("App one", &old), of("main", &old)]);
    // Those that a commit changed are marked as that did it.
    keys(cx, "alt-up");
    let marks = |cx: &mut VisualTestContext| active(&ws, cx).read_with(cx, |r, _| r.explorer.as_ref().unwrap().marked());
    assert_eq!(marks(cx), ["src/app.ts"]);
    keys(cx, "alt-up alt-up");
    assert_eq!(marks(cx), ["src/new.ts"]);
    // A file opened from there is of that commit.
    click(cx, "explorer:src/new.ts");
    assert_eq!((shown(&ws, cx).0, chip(&ws, cx).ends_with("Rename")), ("src/new.ts".into(), true));
    assert_eq!(tabs(&ws, cx), 2);
}

#[gpui::test]
fn a_files_card_has_its_head_level_with_the_panel_which_stays_where_it_is(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    // A comparison's bar is over its files, beside the panel, level with the panel's head.
    let [panel, presets] = ["side-panel", "presets"].map(|n| bounds(cx, n).unwrap());
    assert!(presets.left() > panel.right() && (presets.top() - panel.top()).abs() < px(12.), "{presets:?} {panel:?}");
    open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    // The panel stays; the file's card is level with it, with the path in its head.
    let [beside, card, head] = ["side-panel", "file-card", "file-head"].map(|n| bounds(cx, n).unwrap());
    assert_eq!((beside, card.top()), (panel, panel.top()));
    assert!(head.top() - card.top() <= px(1.) && head.left() > card.left() && head.right() < card.right(), "{head:?} {card:?}");
    assert!(bounds(cx, "presets").is_none());
}

#[gpui::test]
fn a_files_tab_has_no_comparison_layout_to_change(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let looks = |cx: &mut VisualTestContext| ws.read_with(cx, |w, _| (w.split, w.one_file));
    let was = looks(cx);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    // The pairs stay where they are, dimmed; neither they nor their key change anything.
    for pair in ["layout-scroll", "layout-file", "view-unified", "view-split"] {
        assert!(bounds(cx, pair).is_some(), "{pair}");
        click(cx, pair);
    }
    keys(cx, "s");
    assert_eq!(looks(cx), was);
    let commands = |cx: &mut VisualTestContext| tab.read_with(cx, |r, cx| r.palette.as_ref().unwrap().read(cx).listed_commands());
    keys(cx, "cmd-shift-p");
    assert!(!commands(cx).iter().any(|c| c.starts_with("Layout") || c.ends_with(" view")), "{:?}", commands(cx));
    keys(cx, "escape");
    // In the comparison's tab they do.
    keys(cx, "cmd-1");
    click(cx, "view-split");
    click(cx, "layout-file");
    assert_eq!(looks(cx), (true, true));
    keys(cx, "s");
    assert_eq!(looks(cx), (false, true));
}

#[gpui::test]
fn the_revision_is_in_the_files_head_while_the_files_arent_beside_it(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    let (panel, at) = (bounds(cx, "side-panel").unwrap(), bounds(cx, "revision").unwrap());
    assert!(panel.contains(&at.center()));
    keys(cx, "cmd-b");
    // In the head of the file's card, up to the newer as listed.
    let [head, chip_at, newer, older] = ["file-head", "revision", "revision-newer", "revision-older"].map(|n| bounds(cx, n).unwrap());
    assert!(head.contains(&chip_at.center()) && head.contains(&older.center()), "{chip_at:?} {head:?}");
    assert!(chip_at.right() < newer.left() && newer.right() < older.left(), "{chip_at:?} {newer:?} {older:?}");
    // The steps stay under the pointer, however long what the chip says is.
    click(cx, "revision-older");
    assert_eq!((chip(&ws, cx).ends_with("App one"), bounds(cx, "revision-newer"), bounds(cx, "revision-older")), (true, Some(newer), Some(older)));
    keys(cx, "cmd-l");
    let list = bounds(cx, "revisions").unwrap();
    assert!(list.top() >= chip_at.bottom() && list.right() <= px(1440.), "{list:?}");
    keys(cx, "up enter");
    assert!(chip(&ws, cx).ends_with("Docs"));
    // Beside a list of what was found elsewhere too.
    keys(cx, "cmd-b");
    assert!(panel.contains(&bounds(cx, "revision").unwrap().center()));
    click(cx, "tab-0");
    active(&ws, cx).update_in(cx, |r, window, cx| r.search_repository_for(Some("util()".into()), window, cx));
    cx.executor().advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    click(cx, "found-0");
    assert_ne!(active(&ws, cx), tab);
    assert_eq!(shown(&ws, cx).0, "src/lib/util.ts");
    assert!(bounds(cx, "file-head").unwrap().contains(&bounds(cx, "revision").unwrap().center()));
}

#[gpui::test]
fn the_tab_keeps_its_comparison(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("feature~3", "feature~1"));
    open_file(&ws, cx, "src/app.ts", version(Some("feature~1")));
    let all = ["working tree", "> Target feature~1", "● App two", "Rename", "Base feature~3"];
    keys(cx, "cmd-l");
    assert_eq!(rows(&ws, cx), all);
    keys(cx, "escape alt-down");
    assert_eq!((chip(&ws, cx), change(&ws, cx)), ("Base feature~3".into(), "one".into()));
    let state = ws.read_with(cx, |w, cx| w.state(cx));
    let state = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new(state, None, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert_eq!((chip(&ws, cx), change(&ws, cx), steps(&ws, cx)), ("Base feature~3".into(), "one".into(), (false, true)));
    keys(cx, "alt-up cmd-l");
    assert_eq!(rows(&ws, cx), all);
}

#[gpui::test]
fn a_branch_from_the_sidebar_goes_through_its_commits(cx: &mut TestAppContext) {
    let repo = project();
    git(&repo.path, &["checkout", "-q", "main"]);
    write(&repo.path, "src/app.ts", &app("later"));
    commit(&repo.path, "Later on main");
    git(&repo.path, &["checkout", "-q", "feature"]);
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::ui::set_panels(cx, |p| p.sidebar_open = true));
    cx.run_until_parked();
    let features = ws.read_with(cx, |w, _| w.repos[0].features(0));
    let at = |label: &str| format!("feature-0-{}", features.iter().position(|f| f.label() == label).unwrap());
    // Nothing to compare the base branch with: its own commits.
    pick(cx, &at("main"), 2);
    assert_eq!(chip(&ws, cx), "main");
    keys(cx, "cmd-l");
    assert_eq!(rows(&ws, cx), ["> main", "Later on main", "Base"]);
    keys(cx, "escape alt-down");
    assert_eq!(chip(&ws, cx), format!("{} Base", &sha(&repo.path, "main~1")[..7]));
    // What is on disk comes after the commits of the branch checked out.
    pick(cx, &at("feature"), 2);
    assert_eq!((chip(&ws, cx), steps(&ws, cx)), ("working tree".into(), (true, false)));
    keys(cx, "alt-down");
    assert_eq!((chip(&ws, cx), steps(&ws, cx)), ("Target feature".into(), (true, false)));
}

#[gpui::test]
fn a_file_of_a_commit_is_among_the_others(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    keys(cx, "ctrl-2");
    // Under the newest, More docs.
    click(cx, "commit-row-2");
    let two = sha(&repo.path, "feature~1");
    diff.update(cx, |r, cx| r.open_file(file_index(r, "src/app.ts"), None, cx));
    cx.run_until_parked();
    assert_eq!((chip(&ws, cx), steps(&ws, cx)), (format!("{} App two", &two[..7]), (true, false)));
    // As it was before that commit: in the one before it.
    let before = Version::of(format!("{two}^"), &format!("{}^", &two[..7]), true);
    open_file(&ws, cx, "src/app.ts", before);
    assert_eq!((chip(&ws, cx), change(&ws, cx)), (format!("{} Rename", &sha(&repo.path, "feature~2")[..7]), "one".into()));
    keys(cx, "alt-up");
    assert_eq!((chip(&ws, cx), change(&ws, cx)), ("Target feature".into(), "two".into()));
}

/// While another revision of it is read, what is looked up in the text shown is in the commit it
/// was read from: its branch may have moved on.
#[gpui::test]
fn lookups_in_a_file_turning_to_another_revision_are_in_the_text_shown(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    let read = sha(&repo.path, "feature");
    write(&repo.path, "src/app.ts", &app("three"));
    commit(&repo.path, "App three");
    let held = hold("file");
    tab.update(cx, |r, cx| r.turn_to(FileRef { path: "src/app.ts".into(), version: version(Some("main")) }, cx));
    cx.run_until_parked();
    assert_eq!(tab.read_with(cx, |r, _| r.read_rev(&r.version(false).unwrap())), Some(read));
    release(held, cx);
    assert_eq!(tab.read_with(cx, |r, _| r.read_rev(&r.version(false).unwrap())), Some(sha(&repo.path, "main")));
}

/// The same for a file's revision.
#[gpui::test]
fn an_answer_for_a_revision_confirmed_before_doesnt_pick_it_typed_again(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    let before = tab.read_with(cx, |r, _| r.file.clone());
    tab.update_in(cx, |r, window, cx| r.toggle_revisions(window, cx));
    cx.run_until_parked();
    let first = hold("revision");
    cx.simulate_input("HEAD~1");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let second = hold("revision");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("HEAD~2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // Typed again, not confirmed.
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("HEAD~1");
    release(first, cx);
    release(second, cx);
    tab.read_with(cx, |r, _| assert_eq!((r.revision_picker.is_some(), r.file.clone()), (true, before)));
}

#[gpui::test]
fn new_commits_are_listed_when_the_repository_is_read_again(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    keys(cx, "alt-down cmd-l");
    write(&repo.path, "src/app.ts", &app("three"));
    commit(&repo.path, "App three");
    refresh(&tab, cx);
    // Also while they are listed; what is shown stays.
    assert_eq!(rows(&ws, cx), ["working tree", "Target feature", "● App three", "More docs", "● App two", "Rename", "Docs", "> ● App one", "Base main"]);
    assert_eq!(change(&ws, cx), "one");
    keys(cx, "escape alt-up alt-up");
    assert_eq!((chip(&ws, cx), change(&ws, cx)), ("Target feature".into(), "three".into()));
}

#[gpui::test]
fn steps_dont_wait_for_the_file(cx: &mut TestAppContext) {
    let repo = project();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "src/app.ts", version(Some("feature")));
    // Before anything that they start is done.
    tab.update(cx, |r, cx| {
        r.step_revision(false, cx);
        r.step_revision(false, cx);
        assert_eq!(r.revision_chip_says(cx), "Base main");
        r.step_revision(true, cx);
    });
    cx.run_until_parked();
    assert_eq!((chip(&ws, cx).ends_with("App one"), change(&ws, cx)), (true, "one".into()));
    // Nor for the commits: until they are read there is none to step to.
    let held = hold("revisions");
    let other = FileRef { path: "src/app.ts".into(), version: version(Some("main")) };
    let spec = TabSpec { path: repo.path.clone(), file: Some(other), explicit: Some(DiffSpec::merge_base("feature~4", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, false, window, cx)));
    cx.run_until_parked();
    assert_eq!((chip(&ws, cx), steps(&ws, cx)), ("main".into(), (false, false)));
    keys(cx, "alt-down cmd-l");
    assert!(bounds(cx, "revisions").is_some() && rows(&ws, cx).is_empty());
    release(held, cx);
    // Before all of them, it isn't one of them.
    assert_eq!(steps(&ws, cx), (false, false));
    assert_eq!(rows(&ws, cx), ["working tree", "> Target feature", "More docs", "● App two", "Rename", "Docs", "Base feature~4"]);
}

/// A side without a branch of its name on the remote stays the local one.
#[gpui::test]
fn a_side_that_isnt_on_the_remote_doesnt_change_to_it(cx: &mut TestAppContext) {
    let repo = search_repo();
    git(&repo.path, &["remote", "add", "origin", "/nowhere"]);
    git(&repo.path, &["update-ref", "refs/remotes/origin/main", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let spec = TabSpec { path: repo.path.clone(), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, true, window, cx));
    cx.run_until_parked();
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.cmp.preset, r.cmp.swapped, r.shown.doc.is_some(), matches!(r.state, crate::review::LoadState::Ready)));
    use dv_core::compare::Preset;
    let toggle = |cx: &mut VisualTestContext, base: bool| {
        review.update(cx, |r, cx| r.toggle_loc(base, cx));
        cx.run_until_parked();
    };
    let before = shown(cx);
    assert_eq!(before, (Preset::RemoteBase, false, true, true));
    toggle(cx, false);
    assert_eq!(shown(cx), before, "never pushed");
    toggle(cx, true);
    assert_eq!(shown(cx), (Preset::LocalBase, false, true, true));
    toggle(cx, true);
    assert_eq!(shown(cx), before);
    // The other way around, the branch is the base.
    review.update(cx, |r, cx| r.swap(cx));
    cx.run_until_parked();
    let swapped = shown(cx);
    assert!(swapped.1);
    toggle(cx, true);
    assert_eq!(shown(cx), swapped);
    toggle(cx, false);
    assert_eq!(shown(cx), (Preset::LocalBase, true, true, true));
    // Once pushed, it does.
    git(&repo.path, &["update-ref", "refs/remotes/origin/feature", "feature"]);
    refresh(&review, cx);
    toggle(cx, true);
    review.read_with(cx, |r, _| assert_eq!(r.shown.source.as_ref().and_then(|s| Some(s.spec.as_ref()?.base.as_str())), Some("origin/feature")));
}

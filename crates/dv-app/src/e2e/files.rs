//! Whole files in tabs of their own, and what opens files outside the app.

use super::*;
use crate::file_tab::FileRef;
use crate::review::{LoadState, ReviewEvent};
use gpui::MouseButton;

const MONEY: &str = "export interface Money {\n  amount: number;\n}\n\nexport const zero = { amount: 0 };\n";

/// `pricing.ts` is changed at its end only; `money.ts` isn't changed; `legacy.ts` is deleted.
fn shop() -> Fixture {
    let pricing = |tail: &str| format!("// prices\n{}{tail}", lines(80, |i| format!("// note {i}")));
    let repo = Fixture::new(&[
        ("src/money.ts", MONEY.into(), MONEY.into()),
        ("src/pricing.ts", pricing("old();\n"), pricing("total();\n")),
        ("src/refund.ts", "export {};\n".into(), "export const refund = 1;\n".into()),
        ("src/legacy.ts", "export const a = 1;\nexport const b = 2;\n".into(), String::new()),
    ]);
    git(&repo.path, &["rm", "-q", "-f", "src/legacy.ts"]);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "change"]);
    repo
}

/// The tabs, files by name, and which is shown.
fn tabs(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<String>, usize) {
    ws.read_with(cx, |w, cx| {
        let name = |r: &Review| r.file.as_ref().map_or("diff".to_owned(), |f| f.name().to_owned());
        (w.tabs.iter().map(|t| name(t.read(cx))).collect(), w.active)
    })
}

/// The shown tab's lines.
fn text(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    active(ws, cx).read_with(cx, |r, _| {
        let d = &r.shown.doc.as_ref().expect("read").diff;
        d.lines.iter().map(|l| d.line_text(l).to_owned()).collect()
    })
}

fn go_to(cx: &mut VisualTestContext, query: &str) {
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input(query);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn open_path(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str, line: Option<u32>) {
    review.update(cx, |r, cx| {
        let f = file_index(r, path);
        r.open_file(f, line, cx)
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_deleted_file_opens_from_the_palette_as_it_was(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "a\n".into(), "b\n".into()), ("legacy.ts", "legacy\n".into(), "legacy\n".into())]);
    git(&repo.path, &["rm", "-q", "legacy.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "no legacy"]);
    let (ws, cx) = open(cx, &repo.path);
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("legacy");
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "legacy.ts".into()], 1));
    assert_eq!(text(&ws, cx), ["legacy"]);
}

/// Listed while it wasn't changed, deleted since and read again: it opens as it was, not as the
/// working tree's, which has no such file.
#[gpui::test]
fn a_file_deleted_while_the_palette_lists_it_opens_as_it_was(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "a\n".into(), "b\n".into()), ("old.ts", "kept\n".into(), "kept\n".into())]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("old");
    cx.run_until_parked();
    std::fs::remove_file(repo.path.join("old.ts")).unwrap();
    refresh(&active(&ws, cx), cx);
    assert!(active(&ws, cx).read_with(cx, |r, _| r.palette.is_some()), "the palette is open");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "old.ts".into()], 1));
    assert_eq!(text(&ws, cx), ["kept"]);
}

/// Lines shown while the palette is open are added to the diff in place: it doesn't hold it.
#[gpui::test]
fn lines_shown_while_the_palette_is_open_dont_copy_the_diff(cx: &mut TestAppContext) {
    let text = |a: &str, b: &str| lines(30, |i| match i {
        5 => a.to_owned(),
        25 => b.to_owned(),
        _ => format!("line {i}"),
    });
    let repo = Fixture::new(&[("a.ts", text("old", "old"), text("new", "new"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let diff = |cx: &mut gpui::VisualTestContext| review.read_with(cx, |r, _| {
        let d = &r.shown.doc.as_ref().unwrap().diff;
        (std::sync::Arc::as_ptr(d) as usize, d.lines.len())
    });
    let (at, before) = diff(cx);
    cx.simulate_keystrokes("cmd-p");
    cx.run_until_parked();
    review.update(cx, |r, cx| r.expand(file_index(r, "a.ts"), 1, true, cx));
    cx.run_until_parked();
    assert!(review.read_with(cx, |r, _| r.palette.is_some()), "the palette is open");
    let (now, after) = diff(cx);
    assert!(after > before, "lines were shown");
    assert_eq!(now, at, "the same diff, not a copy");
}

#[gpui::test]
fn the_headers_icon_opens_the_whole_file_where_it_was_read(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let file = diff.read_with(cx, |r, _| file_index(r, "src/pricing.ts"));
    diff.update(cx, |r, cx| r.go_to_file(file, cx));
    cx.run_until_parked();
    let y = diff.read_with(cx, |r, _| r.scroll_y());
    click(cx, &format!("open-{file}"));
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "pricing.ts".into()], 1));
    let all = text(&ws, cx);
    assert_eq!((all.len(), all[0].as_str(), all[81].as_str()), (82, "// prices", "total();"));
    active(&ws, cx).read_with(cx, |r, _| {
        assert!(r.scroll_y() > 0., "not at the top: the change is near the end");
        let last = r.shown.doc.as_ref().unwrap().line_row(81).unwrap() as usize;
        assert!(on_screen(r, last));
    });
    // Again from the diff: the same tab. Closing it returns there.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    diff.read_with(cx, |r, _| assert_eq!(r.scroll_y(), y));
    click(cx, &format!("open-{file}"));
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "pricing.ts".into()], 1));
    cx.simulate_keystrokes("cmd-w");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into()], 0));
}

#[gpui::test]
fn a_file_opens_next_to_its_diff_and_closes_onto_it(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let other = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::direct("main", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.background_tab(other, window, cx)));
    let diff = active(&ws, cx);
    open_path(&diff, cx, "src/refund.ts", None);
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "refund.ts".into(), "diff".into()], 1));
    cx.simulate_keystrokes("cmd-w");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "diff".into()], 0));
}

#[gpui::test]
fn a_deleted_file_opens_as_it_was(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    open_path(&diff, cx, "src/legacy.ts", None);
    assert_eq!(text(&ws, cx), ["export const a = 1;", "export const b = 2;"]);
    active(&ws, cx).read_with(cx, |r, _| {
        let v = &r.file.as_ref().unwrap().version;
        assert_eq!((v.label.as_str(), v.base), ("main", true));
    });
}

#[gpui::test]
fn go_to_file_lists_every_file_of_the_version(cx: &mut TestAppContext) {
    let repo = shop();
    // Not in the version that is shown.
    std::fs::write(repo.path.join("src/money-notes.ts"), "").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    go_to(cx, "money");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "money.ts".into()], 1));
    assert_eq!(text(&ws, cx), MONEY.lines().collect::<Vec<_>>());
    // From there, another, changed or not.
    go_to(cx, "refund");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "refund.ts".into()], 1), "in place of the first");
    // A changed one, from the diff: its place there.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    go_to(cx, "refund");
    assert_eq!(tabs(&ws, cx).1, 0);
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/refund.ts"))));
    // An unchanged one that is open already.
    go_to(cx, "money");
    let money = active(&ws, cx);
    ws.update_in(cx, |w, window, cx| {
        w.keep_tab(1, cx);
        w.activate(0, window, cx);
    });
    go_to(cx, "money");
    assert_eq!(active(&ws, cx), money);
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "money.ts".into()], 1));
}

#[gpui::test]
fn go_to_file_shows_what_kind_each_file_is(cx: &mut TestAppContext) {
    let repo = shop();
    let (_ws, cx) = open(cx, &repo.path);
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("s");
    cx.run_until_parked();
    // As in the tree: a changed file and another, each with its glyph before its name.
    let [changed, other] = ["palette-glyph:src/refund.ts", "palette-glyph:src/money.ts"].map(|n| cx.debug_bounds(n));
    assert!(changed.is_some() && other.is_some(), "{changed:?} {other:?}");
}

#[gpui::test]
fn find_and_copy_work_in_a_file_and_a_comparisons_keys_do_nothing(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    go_to(cx, "money");
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("amount");
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| {
        assert_eq!(r.find.as_ref().unwrap().result.matches.len(), MONEY.matches("amount").count());
        assert_eq!(current_text(r).as_deref(), Some("  amount: number;"));
    });
    cx.simulate_keystrokes("escape cmd-a");
    review.read_with(cx, |r, _| assert_eq!(r.selection_text().as_deref().map(str::trim_end), Some(MONEY.trim_end())));
    cx.simulate_keystrokes("j k cmd-l cmd-shift-f");
    review.read_with(cx, |r, _| assert!(!r.compare_open && r.file.is_some()));
}

/// A click puts the selection at the character that is drawn there, in both view modes.
#[gpui::test]
fn a_double_click_takes_the_word_under_the_pointer(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    go_to(cx, "money");
    for split in [false, true] {
        ws.update(cx, |w, cx| w.set_split(split, cx));
        cx.run_until_parked();
        let review = active(&ws, cx);
        // The `n` of `number` in `  amount: number;`.
        let p = review.read_with(cx, |r, _| {
            let row = r.shown.doc.as_ref().unwrap().line_row(1).unwrap() as usize;
            let (m, o) = (crate::theme::metrics(), r.diff_scroll.bounds().origin);
            o + gpui::point(px(m.gutter_w + m.sign_w + 10.5 * m.char_w), px(r.shown.layout.top(row) - r.scroll_y() + 5.))
        });
        for click_count in [1, 2] {
            cx.simulate_event(gpui::MouseDownEvent { position: p, click_count, button: MouseButton::Left, ..Default::default() });
            cx.simulate_event(gpui::MouseUpEvent { position: p, click_count, button: MouseButton::Left, ..Default::default() });
        }
        review.read_with(cx, |r, _| assert_eq!(r.selection_text().as_deref(), Some("number"), "split: {split}"));
    }
}

#[gpui::test]
fn a_file_of_the_working_tree_follows_the_disk(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    go_to(cx, "money");
    come_back(cx, || std::fs::write(repo.path.join("src/money.ts"), format!("// moved\n{MONEY}")).unwrap());
    assert_eq!(text(&ws, cx)[0], "// moved");
}

#[gpui::test]
fn a_file_tab_is_there_after_a_restart(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    go_to(cx, "money");
    let state = ws.read_with(cx, |w, cx| w.state(cx));
    let state: State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    let (again, cx) = cx.add_window_view(|window, cx| Workspace::new(state, None, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert_eq!(tabs(&again, cx), (vec!["diff".into(), "money.ts".into()], 1));
    assert_eq!(text(&again, cx).len(), MONEY.lines().count());
}

#[gpui::test]
fn a_comparison_opened_from_a_file_gets_its_own_tab(cx: &mut TestAppContext) {
    let repo = shop();
    let (ws, cx) = open(cx, &repo.path);
    go_to(cx, "money");
    let spec = TabSpec { path: repo.path.clone(), branch: Some("main".into()), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, false, true, window, cx)));
    cx.run_until_parked();
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "money.ts".into(), "diff".into()], 2));
}

#[gpui::test]
fn a_file_that_cant_be_shown_says_why(cx: &mut TestAppContext) {
    let repo = shop();
    std::fs::write(repo.path.join("logo.bin"), [1, 0, 2]).unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    let version = review.read_with(cx, |r, _| r.version(false)).unwrap();
    let open = |path: &str, cx: &mut VisualTestContext| {
        let file = FileRef { path: path.into(), version: version.clone() };
        review.update(cx, |_, cx| cx.emit(ReviewEvent::OpenFile { file, line: Some(1), keep: false, preview: None }));
        cx.run_until_parked();
    };
    open("logo.bin", cx);
    active(&ws, cx).read_with(cx, |r, _| assert!(matches!(&r.state, LoadState::Failed(e) if e == "Binary file")));
    // Nothing is wrong with one that isn't there.
    open("src/gone.ts", cx);
    active(&ws, cx).read_with(cx, |r, _| assert!(r.shown.doc.is_none() && matches!(r.state, LoadState::Ready)));
    assert!(cx.debug_bounds("no-lines").is_some());
}

#[gpui::test]
fn a_file_that_wasnt_there_is_read_again(cx: &mut TestAppContext) {
    let repo = shop();
    std::fs::write(repo.path.join("src/new.ts"), "hello\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let diff = active(&ws, cx);
    std::fs::remove_file(repo.path.join("src/new.ts")).unwrap();
    open_path(&diff, cx, "src/new.ts", None);
    let tab = active(&ws, cx);
    tab.read_with(cx, |r, _| assert!(r.file.is_some() && r.shown.doc.is_none()));
    std::fs::write(repo.path.join("src/new.ts"), "there again\n").unwrap();
    refresh(&tab, cx);
    assert_eq!(text(&ws, cx), ["there again"]);
}

#[gpui::test]
fn a_deleted_file_opens_where_it_was_read(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", lines(500, |i| format!("line {i}")), String::new())]);
    git(&repo.path, &["rm", "-q", "-f", "a.ts"]);
    git(&repo.path, &["commit", "-q", "--amend", "--no-edit"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    diff.update(cx, |r, cx| r.toggle_fold(0, cx));
    cx.run_until_parked();
    scroll_to(&diff, cx, |r| r.shown.layout.top(260));
    open_path(&diff, cx, "a.ts", None);
    active(&ws, cx).read_with(cx, |r, _| {
        let line = r.shown.doc.as_ref().unwrap().line_row(258).unwrap() as usize;
        assert!(on_screen(r, line), "line 259, at {}", r.top_row());
    });
}

#[gpui::test]
fn a_line_outside_the_hunks_is_shown_when_asked_for(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[(
        "a.ts",
        lines(500, |i| format!("line {i}")),
        lines(500, |i| if i == 5 || i == 400 { format!("changed {i}") } else { format!("line {i}") }),
    )]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Between the hunks, after the last one, and one the file doesn't have.
    for line in [200, 480] {
        review.update(cx, |r, cx| r.show_file("a.ts".into(), Some(line), cx));
        cx.run_until_parked();
        review.update(cx, |r, _| r.settle_scroll());
        review.read_with(cx, |r, _| {
            let doc = r.shown.doc.as_ref().unwrap();
            let want = format!("line {line}");
            let row = (0..doc.rows.len()).find(|&i| doc.row_text(&doc.rows[i]) == want).expect("it is shown");
            assert!(on_screen(r, row));
        });
    }
    review.update(cx, |r, cx| r.show_file("a.ts".into(), Some(9000), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(0)));
    review.update(cx, |r, cx| r.show_file("src/other.ts".into(), None, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.notice.as_ref().is_some_and(|n| n.contains("other.ts")), "{:?}", r.notice));
}

/// git doesn't record where the checkout of a separate git directory is.
#[gpui::test]
fn a_repository_is_listed_once_whichever_worktree_it_was_opened_in(cx: &mut TestAppContext) {
    let repo = search_repo();
    let dir = repo.path.join(".git/elsewhere");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "--separate-git-dir", "sep.git", "home"]);
    let home = dir.join("home");
    std::fs::write(home.join("a"), "a\n").unwrap();
    git(&home, &["add", "-A"]);
    git(&home, &["commit", "-q", "-m", "a"]);
    git(&home, &["worktree", "add", "-q", "-b", "feat", "../linked"]);
    std::fs::write(dir.join("linked/a"), "b\n").unwrap();
    git(&dir.join("linked"), &["commit", "-q", "-am", "b"]);
    let (ws, cx) = open(cx, &repo.path);
    for path in [dir.join("linked"), home] {
        let spec = crate::persist::TabSpec { path, ..Default::default() };
        ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
        cx.run_until_parked();
    }
    ws.read_with(cx, |w, _| {
        assert_eq!((w.tabs.len(), w.repos.len()), (3, 2));
        let keys: Vec<_> = w.repos[1].features(1).into_iter().map(|f| f.key).collect();
        assert!(!keys.is_empty());
        for tab in &w.tabs[1..] {
            let key = tab.read_with(cx, |r, _| r.feature_key().unwrap());
            assert!(keys.contains(&key), "{key:?} is in {keys:?}");
        }
    });
}

/// Hidden since it was listed (the settings read again, say): ⌘↵ opens it all the same.
#[gpui::test]
fn a_file_hidden_while_the_palette_lists_it_opens_whole(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("a.ts");
    cx.run_until_parked();
    cx.update(|_, cx| crate::settings::update(cx, |s| s.hidden_files = vec![crate::file_mark::Kind::Code]));
    cx.run_until_parked();
    assert!(active(&ws, cx).read_with(cx, |r, _| r.palette.is_some() && r.shown.doc.as_ref().unwrap().order.is_empty()));
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let opened = active(&ws, cx).read_with(cx, |r, _| (r.file.as_ref().map(|f| f.path.clone()), r.shown.doc.is_some()));
    assert_eq!(opened, (Some("a.ts".to_owned()), true));
}

/// A commit's text still shown while the working tree's diff loads: the editor isn't offered
/// for it, as it isn't for the commit itself.
#[gpui::test]
fn the_editor_isnt_offered_for_a_commit_still_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    let offered = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.editor_path(file_index(r, "a.ts")).is_some());
    assert!(!offered(cx));
    let held = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("main", false), cx));
    cx.run_until_parked();
    assert!(!offered(cx), "for the commit still shown");
    release(held, cx);
    assert!(offered(cx), "for the working tree's");
}

/// A file's tab turning from another revision to the working tree: the editor is offered once
/// the working tree's text is shown, not for the revision's still shown.
#[gpui::test]
fn the_editor_isnt_offered_for_a_revision_still_shown_as_a_file_turns(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "feature~1"));
    active(&ws, cx).update(cx, |r, cx| r.open_whole(file_index(r, "a.ts"), None, true, cx));
    cx.run_until_parked();
    let tab = active(&ws, cx);
    let offered = |cx: &mut VisualTestContext| tab.read_with(cx, |r, _| r.editor_path(0).is_some());
    assert!(!offered(cx));
    let mut file = tab.read_with(cx, |r, _| r.file.clone().unwrap());
    (file.version.rev, file.version.label) = (None, "working tree".into());
    let held = hold("file");
    tab.update(cx, |r, cx| r.turn_to(file, cx));
    cx.run_until_parked();
    assert!(!offered(cx), "for the revision still shown");
    release(held, cx);
    assert!(offered(cx), "for the working tree's");
}

/// `path:line`, as compilers and agents write it, goes to that line: of a changed file in the diff,
/// of another in its own tab.
#[gpui::test]
fn a_line_after_the_path_is_gone_to_from_the_palette(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[
        ("src/a.ts", lines(200, |i| format!("a{i}")), lines(200, |i| if i == 150 { "new".into() } else { format!("a{i}") })),
        ("src/same.ts", lines(200, |i| format!("s{i}")), lines(200, |i| format!("s{i}"))),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let landed = |r: &Review, path: &str, no: u32| {
        let doc = r.shown.doc.as_ref().unwrap();
        let row = doc.line_numbered(file_index(r, path), false, no).and_then(|l| doc.line_row(l)).unwrap_or_else(|| panic!("{path}:{no} isn't shown"));
        assert!(on_screen(r, row as usize), "{path}:{no}");
    };
    let root = repo.path.canonicalize().unwrap();
    for (query, no) in [("a.ts:150", 150), ("src/a.ts:20:7", 20), (&*format!("{}/src/a.ts:180-190", root.display()), 180)] {
        go_to(cx, query);
        diff.read_with(cx, |r, _| landed(r, "src/a.ts", no));
        assert_eq!(tabs(&ws, cx).1, 0);
    }
    // Being typed, the line isn't looked for in the names.
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("a.ts:");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    diff.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(0)));
    go_to(cx, "same.ts:120");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "same.ts".into()], 1));
    active(&ws, cx).read_with(cx, |r, _| landed(r, "src/same.ts", 120));
    // In a tab of its own.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("src/a.ts:90");
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!(r.file.as_ref().unwrap().name(), "a.ts");
        landed(r, "src/a.ts", 90)
    });
}

/// A file's whole path is that file, also one that didn't change, before changed ones like it.
#[gpui::test]
fn a_whole_path_is_that_file_in_the_palette(cx: &mut TestAppContext) {
    let same = || lines(120, |i| format!("s{i}"));
    let changed = || (same(), lines(120, |i| if i == 3 { "new".into() } else { format!("s{i}") }));
    let names: Vec<String> = (0..30).map(|i| format!("packages/p{i}/src/index.ts")).collect();
    let mut files: Vec<(&str, String, String)> = names.iter().map(|n| { let (a, b) = changed(); (n.as_str(), a, b) }).collect();
    files.push(("src/index.ts", same(), same()));
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let root = repo.path.canonicalize().unwrap();
    for query in ["src/index.ts:100".to_owned(), format!("{}/src/index.ts:100", root.display())] {
        ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
        cx.simulate_keystrokes("cmd-p");
        cx.simulate_input(&query);
        cx.run_until_parked();
        assert!(cx.debug_bounds("palette-selected").is_some(), "in view");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        active(&ws, cx).read_with(cx, |r, _| {
            assert_eq!(r.file.as_ref().map(|f| f.path.as_str()), Some("src/index.ts"), "{query}");
            assert!(on_screen(r, row_of(r, "src/index.ts", 100)));
        });
    }
    // Once the reader went on to another, that one stays selected as the files are listed.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    let held = hold("palette-files");
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("src/index.ts");
    cx.simulate_keystrokes("down");
    release(held, cx);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert!(r.file.is_none(), "one of the changed ones"));
}

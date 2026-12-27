//! The app started again: each tab is where it was read.

use super::comments::{leave, quit, restart, start_again};
use super::explorer::{bounds, open_file, version};
use super::*;
use crate::commits_view::{CommitsState, Selection};
use dv_core::comments::Side;
use std::collections::HashSet;
use std::time::Duration;

fn seen_in(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Seen {
    active(ws, cx).read_with(cx, |r, _| seen(r))
}

/// Where the row of the tree called `label` is in the panel.
fn row_in_tree(r: &Review, label: &str) -> Option<i32> {
    let ix = r.shown.tree_rows.iter().position(|t| t.label == label)?;
    Some((r.shown.tree_layout.top(ix) + f32::from(r.tree_scroll.offset().y)).round() as i32)
}

fn scroll_tree(review: &Entity<Review>, cx: &mut VisualTestContext, y: f32) {
    review.update(cx, |r, cx| {
        r.list_scroll().set_offset(gpui::point(px(0.), px(-y)));
        cx.notify();
    });
    cx.run_until_parked();
}

/// `n` files in `src`, each with a changed line among 60.
fn many(n: usize) -> Fixture {
    let text = |f: usize, to: &str| lines(60, |i| if i == 30 { format!("let f{f}_{i} = {to};") } else { format!("let f{f}_{i} = {i};") });
    let files: Vec<(String, String, String)> = (10..10 + n).map(|f| (format!("src/part{}/f{f}.ts", f / 10), text(f, "1"), text(f, "2"))).collect();
    Fixture::new(&files.iter().map(|(p, a, b)| (p.as_str(), a.clone(), b.clone())).collect::<Vec<_>>())
}

#[gpui::test]
fn a_diff_is_where_it_was_read_in_every_layout(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (mut ws, mut cx) = open(cx, &repo.path);
    for (split, one_file) in [(false, false), (true, false), (true, true), (false, true)] {
        ws.update(cx, |w, cx| {
            w.set_split(split, cx);
            w.set_one_file(one_file, cx);
        });
        let review = active(&ws, cx);
        review.update(cx, |r, cx| r.go_to_file(file_index(r, "src/b.ts"), cx));
        cx.run_until_parked();
        scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 50)) - 77.);
        let was = seen_in(&ws, cx);
        assert!(was[0].1 <= 0 && was.iter().any(|(text, _)| text.contains("const b50")), "{was:?}");
        drop(review);
        (ws, cx) = restart(&repo, ws, cx);
        assert_eq!(seen_in(&ws, cx), was, "split: {split}, one file: {one_file}");
    }
}

/// One not shown since the app started keeps its place for the next start.
#[gpui::test]
fn every_tab_is_where_it_was_read(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    scroll_to(&active(&ws, cx), cx, |r| r.shown.layout.top(row_of(r, "src/c.ts", 40)) - 50.);
    let diff = seen_in(&ws, cx);
    let file = open_file(&ws, cx, "src/b.ts", version(Some("feature")));
    scroll_to(&file, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 70)) - 33.);
    let whole = seen_in(&ws, cx);
    assert!(whole[0].1 <= 0 && diff[0].1 <= 0);
    drop(file);
    let (ws, cx) = restart(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), whole);
    let (ws, cx) = restart(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), whole);
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    assert_eq!(seen_in(&ws, cx), diff);
}

/// [`restart`], the marks read only after the diff is shown.
fn restart_marks_late<'a>(repo: &Fixture, ws: Entity<Workspace>, cx: &'a mut VisualTestContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let held = hold("marks");
    let (ws, cx) = restart(repo, ws, cx);
    assert!(active(&ws, cx).read_with(cx, |r, _| r.shown.views.is_empty()));
    release(held, cx);
    (ws, cx)
}

/// Files marked viewed are folded only once their marks are read.
#[gpui::test]
fn a_diff_with_viewed_files_is_where_it_was_read(cx: &mut TestAppContext) {
    let repo = many(40);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let view = |cx: &mut VisualTestContext, review: &Entity<Review>, files: std::ops::Range<usize>| {
        review.update(cx, |r, cx| {
            let files: Vec<usize> = files.map(|f| file_index(r, &format!("src/part{}/f{f}.ts", f / 10))).collect();
            r.mark_viewed(&files, true, cx)
        });
        cx.run_until_parked();
    };
    view(cx, &review, 10..30);
    // At a line, under headers of folded files.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/part3/f30.ts", 30)) - 400.);
    let was = seen_in(&ws, cx);
    assert!(was.iter().any(|(text, _)| text.starts_with("src/part2/f29.ts")), "{was:?}");
    drop(review);
    let (ws, cx) = restart_marks_late(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), was);
    // With no line in view.
    let review = active(&ws, cx);
    view(cx, &review, 30..50);
    scroll_to(&review, cx, |r| r.max_scroll() / 2.);
    let was = seen_in(&ws, cx);
    assert!(was[0].1 < 0 || was[0].0 != "src/part1/f10.ts: ", "{was:?}");
    drop(review);
    let (ws, cx) = restart_marks_late(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), was);
}

#[gpui::test]
fn a_commit_is_where_it_was_read(cx: &mut TestAppContext) {
    let repo = search_repo();
    std::fs::write(repo.path.join("src/d.ts"), lines(200, |i| format!("d{i}"))).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        let CommitsState::Ready(c) = &r.commits else { panic!("commits") };
        let second = c.list.iter().position(|c| c.subject == "second").unwrap();
        r.select(nth(r, second), cx)
    });
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/d.ts", 120)) - 60.);
    let was = seen_in(&ws, cx);
    drop(review);
    let (ws, cx) = restart(&repo, ws, cx);
    assert!(matches!(active(&ws, cx).read_with(cx, |r, _| r.shown.sel.clone()), Selection::Commit(_)));
    assert_eq!(seen_in(&ws, cx), was);
}

#[gpui::test]
fn code_that_moved_while_the_app_was_closed_is_where_it_was_read(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let at = |r: &Review, no: u32| (r.shown.layout.top(row_of(r, "src/b.ts", no)) - r.scroll_y()).round();
    scroll_to(&active(&ws, cx), cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 60)) - 90.);
    let was = active(&ws, cx).read_with(cx, |r, _| at(r, 60));
    let state = quit(&repo, &ws, cx);
    drop(ws);
    let b = std::fs::read_to_string(repo.path.join("src/b.ts")).unwrap();
    std::fs::write(repo.path.join("src/b.ts"), lines(25, |i| format!("// more {i}")) + &b).unwrap();
    let (ws, cx) = start_again(state, cx);
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| at(r, 85)), was);
}

/// The lines shown around the hunks aren't any more: the diff's own stay where they were.
#[gpui::test]
fn the_diffs_lines_stay_where_they_were_without_those_shown_around_them(cx: &mut TestAppContext) {
    let repo = many(12);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        // Folded over them, once that is known.
        r.mark_viewed(&["f10", "f11", "f12", "f13", "f14"].map(|f| file_index(r, &format!("src/part1/{f}.ts"))), true, cx);
        r.expand(file_index(r, "src/part1/f15.ts"), 0, false, cx)
    });
    cx.run_until_parked();
    let at = |r: &Review| (r.shown.layout.top(row_of(r, "src/part1/f15.ts", 30)) - r.scroll_y()).round();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/part1/f15.ts", 30)) - 300.);
    let was = review.read_with(cx, |r, _| at(r));
    assert!(review.read_with(cx, |r, _| seen(r)).iter().any(|(text, _)| text.contains("f15_20 ")), "shown around it");
    drop(review);
    let (ws, cx) = restart_marks_late(&repo, ws, cx);
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!(at(r), was);
        assert!(!seen(r).iter().any(|(text, _)| text.contains("f15_20 ")));
    });
}

/// With nothing else in view, they are shown again.
#[gpui::test]
fn lines_shown_around_the_diffs_are_read_again(cx: &mut TestAppContext) {
    let text = |to: &str| lines(400, |i| if i == 5 || i == 390 { format!("let a{i} = {to};") } else { format!("let a{i} = {i};") });
    let repo = Fixture::new(&[("a.ts", text("1"), text("2"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.expand(0, 1, true, cx));
    cx.run_until_parked();
    let row = |r: &Review, no: u32| r.shown.doc.as_ref().unwrap().line_row(r.line_numbered(0, false, no).unwrap()).unwrap() as usize;
    scroll_to(&review, cx, |r| r.shown.layout.top(row(r, 200)) - 100.);
    let was = seen_in(&ws, cx);
    drop(review);
    let (ws, cx) = restart(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), was);
}

#[gpui::test]
fn a_file_shown_as_it_reads_is_where_it_was_read(cx: &mut TestAppContext) {
    let guide = |changed: &str| (1..=60).map(|i| format!("## Part {i}\n\nWhat part {i} is about{}.\n\n", if i % 7 == 0 { changed } else { "" })).collect::<String>();
    let repo = Fixture::new(&[("docs/guide.md", guide(""), guide(", in short"))]);
    let (ws, cx) = open_with(cx, &repo, r#"{"markdown_preview":true}"#);
    let scrolled = |cx: &mut VisualTestContext, ws: &Entity<Workspace>| active(ws, cx).read_with(cx, |r, _| r.scroll_y().round());
    scroll_to(&active(&ws, cx), cx, |r| r.max_scroll() / 2.);
    let diff = scrolled(cx, &ws);
    let file = open_file(&ws, cx, "docs/guide.md", version(Some("feature")));
    file.read_with(cx, |r, _| assert!(r.is_previewed(0)));
    scroll_to(&file, cx, |r| r.max_scroll() / 2.);
    let whole = scrolled(cx, &ws);
    assert!(diff > 0. && whole > 0.);
    drop(file);
    let (ws, cx) = restart(&repo, ws, cx);
    assert_eq!(scrolled(cx, &ws), whole);
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    assert_eq!(scrolled(cx, &ws), diff);
}

/// The app on `repo` with these settings.
fn open_with<'a>(cx: &'a mut TestAppContext, repo: &Fixture, settings: &str) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let state = repo.path.join(".git/dv-state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("settings.json"), settings).unwrap();
    open(cx, &repo.path)
}

/// Restarted at each of `n` places down the diff, in both layouts, it is there again.
fn is_kept_all_the_way_down(repo: &Fixture, ws: Entity<Workspace>, cx: &mut VisualTestContext, n: usize) {
    let mut moved = Vec::new();
    fn go(repo: &Fixture, ws: Entity<Workspace>, cx: &mut VisualTestContext, left: usize, n: usize, moved: &mut Vec<String>) {
        if left == 0 {
            return;
        }
        let split = left.is_multiple_of(2);
        ws.update(cx, |w, cx| w.set_split(split, cx));
        cx.run_until_parked();
        let review = active(&ws, cx);
        scroll_to(&review, cx, |r| (r.max_scroll() * left as f32 / (n + 1) as f32).round());
        cx.run_until_parked();
        let was = seen_in(&ws, cx);
        drop(review);
        let (ws, cx) = restart(repo, ws, cx);
        let now = seen_in(&ws, cx);
        if now != was {
            moved.push(format!("place {left}, split: {split}: {:?}, was {:?}", now.first(), was.first()));
        }
        go(repo, ws, cx, left - 1, n, moved);
    }
    go(repo, ws, cx, n, n, &mut moved);
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// Its passages are measured only once the view is there: tables, code and long texts take another
/// height than guessed. Several can begin in one line.
#[gpui::test]
fn passages_of_every_height_are_where_they_were_read(cx: &mut TestAppContext) {
    let part = |i: usize, word: &str| {
        let long = format!("{word} is read here and there. ").repeat(i % 11 + 1);
        let rows = (0..i % 5 + 1).map(|k| format!("| {k} | {long} |\n")).collect::<String>();
        let code = (0..i % 9 + 2).map(|k| format!("let a{k} = {i}; // {long}\n")).collect::<String>();
        format!("## Part {i}\n\n{long}\n\n- - {long}\n  - {long}\n\n| no | text |\n|---|---|\n{rows}\n```ts\n{code}```\n\n")
    };
    let text = |to: &str| (1..=16).map(|i| part(i, if i % 3 == 0 { to } else { "This" })).collect::<String>();
    let repo = Fixture::new(&[("docs/guide.md", text("One"), text("Another one"))]);
    let (ws, cx) = open_with(cx, &repo, r#"{"markdown_preview":true}"#);
    active(&ws, cx).read_with(cx, |r, _| assert!(r.is_previewed(0)));
    is_kept_all_the_way_down(&repo, ws, cx, 12);
}

/// Lines wrap at the view's width, which is known only once it was drawn.
#[gpui::test]
fn wrapped_lines_are_where_they_were_read(cx: &mut TestAppContext) {
    let text = |to: &str| lines(150, |i| format!("let a{i} = {}; {}", if i % 10 == 0 { to } else { "0" }, "// and more ".repeat(i * 7 % 40)));
    let repo = Fixture::new(&[("a.ts", text("1"), text("2"))]);
    let (ws, cx) = open_with(cx, &repo, r#"{"word_wrap":true}"#);
    is_kept_all_the_way_down(&repo, ws, cx, 8);
}

/// Folded for being viewed, it is no more than its header.
#[gpui::test]
fn a_viewed_file_shown_by_itself_is_shown_again(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        let file = file_index(r, "src/b.ts");
        r.mark_viewed(&[file], true, cx);
        r.go_to_file(file, cx);
    });
    cx.run_until_parked();
    let was = seen_in(&ws, cx);
    assert_eq!(was, [("src/b.ts: ".to_owned(), 0)]);
    drop(review);
    let (ws, cx) = restart_marks_late(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), was);
}

/// Lines that differ only in the source are told of in one place, wherever they are read.
#[gpui::test]
fn a_list_with_other_bullets_is_where_it_was_read(cx: &mut TestAppContext) {
    let list = |sign: &str| (1..=100).map(|i| format!("{sign} item {i}\n")).collect::<String>();
    let repo = Fixture::new(&[("list.md", list("*"), list("-"))]);
    let (ws, cx) = open_with(cx, &repo, r#"{"markdown_preview":true}"#);
    is_kept_all_the_way_down(&repo, ws, cx, 4);
}

/// What was opened in a file shown as it reads is open again where it was read.
#[gpui::test]
fn a_passage_that_was_left_out_is_where_it_was_read(cx: &mut TestAppContext) {
    let guide = |changed: &str| (1..=120).map(|i| format!("## Part {i}\n\nWhat part {i} is about{}.\n\n", if i > 60 { changed } else { "" })).collect::<String>();
    let repo = Fixture::new(&[("guide.md", guide(""), guide(", in short"))]);
    let (ws, cx) = open_with(cx, &repo, r#"{"markdown_preview":true}"#);
    let at = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        let row = (0..doc.rows.len()).find(|&row| doc.said(row, false).is_some_and(|s| s.text.contains("What part 30 is")));
        row.map(|row| r.shown.layout.top(row) - r.scroll_y())
    };
    let review = active(&ws, cx);
    assert_eq!(review.read_with(cx, |r, _| at(r)), None);
    // Each part takes 4 lines.
    review.update(cx, |r, cx| r.go_to_line(0, 29 * 4 + 3, cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |r| at(r).unwrap() + r.scroll_y() - 100.);
    let was = review.read_with(cx, |r, _| at(r));
    assert_eq!(was, Some(100.));
    drop(review);
    let (ws, cx) = restart(&repo, ws, cx);
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| at(r)), was);
}

/// Its marks are read after it is there: they fold the others.
#[gpui::test]
fn a_viewed_file_unfolded_to_be_read_stays_open(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        let files = ["src/a.ts", "src/b.ts"].map(|f| file_index(r, f));
        r.mark_viewed(&files, true, cx);
        r.toggle_fold(files[1], cx);
    });
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 50)) - 77.);
    let was = seen_in(&ws, cx);
    drop(review);
    let (ws, cx) = restart_marks_late(&repo, ws, cx);
    assert_eq!(seen_in(&ws, cx), was);
    active(&ws, cx).read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().is_folded(file_index(r, "src/a.ts"))));
}

/// What was gone back to isn't held any more once another file is shown, however far down that is.
#[gpui::test]
fn another_file_gone_to_stays_when_the_marks_are_read(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.mark_viewed(&[file_index(r, "src/c.ts")], true, cx);
        r.go_to_file(file_index(r, "src/b.ts"), cx);
    });
    cx.run_until_parked();
    drop(review);
    let held = hold("marks");
    let (ws, cx) = restart(&repo, ws, cx);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        assert_eq!(r.shown.view_file, file_index(r, "src/b.ts"));
        r.go_to_file(file_index(r, "src/a.ts"), cx)
    });
    cx.run_until_parked();
    let was = seen_in(&ws, cx);
    release(held, cx);
    assert_eq!(seen_in(&ws, cx), was);
}

/// Read while another tab was shown, a diff wasn't scrolled to its place yet.
#[gpui::test]
fn a_tab_never_shown_keeps_its_place_though_its_diff_was_read(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    scroll_to(&active(&ws, cx), cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 57)) - 50.);
    let was = seen_in(&ws, cx);
    let file = open_file(&ws, cx, "src/c.ts", version(Some("feature")));
    file.update(cx, |r, cx| {
        r.temporary = false;
        cx.notify();
    });
    drop(file);
    let mut state = quit(&repo, &ws, cx);
    state.active = 0;
    drop(ws);
    let held = hold("diff");
    let (ws, cx) = start_again(state, cx);
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    release(held, cx);
    ws.read_with(cx, |w, cx| assert!(w.tabs[0].read(cx).shown.doc.is_some(), "read out of sight"));
    let (ws, cx) = restart(&repo, ws, cx);
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    assert_eq!(seen_in(&ws, cx), was);
}

/// What the app is asked to show is shown, not what was read last.
#[gpui::test]
fn what_is_asked_for_is_shown_instead(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let place = |r: &Review| r.shown.layout.top(row_of(r, "src/a.ts", 60)) - 50.;
    scroll_to(&review, cx, place);
    let file = open_file(&ws, cx, "src/b.ts", version(Some("feature")));
    scroll_to(&file, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 20)) - 50.);
    drop((review, file));
    let mut state = quit(&repo, &ws, cx);
    state.active = 0;
    let held = hold("diff");
    drop(ws);
    let (ws, cx) = start_again(state.clone(), cx);
    let ask = |ws: &Entity<Workspace>, cx: &mut VisualTestContext, compare, file: Option<&str>| {
        let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: file.map(Into::into), line: file.map(|_| 70), compare, ..Default::default() };
        ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
        cx.run_until_parked();
    };
    // While the diff is on its way.
    ask(&ws, cx, Default::default(), Some("src/c.ts"));
    release(held, cx);
    active(&ws, cx).read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "src/c.ts", 70))));
    // In the tab of a file that isn't read yet.
    active(&ws, cx).update(cx, |_, cx| {
        let file = crate::file_tab::FileRef { path: "src/b.ts".into(), version: version(Some("feature")) };
        cx.emit(crate::review::ReviewEvent::OpenFile { file, line: Some(110), keep: false, preview: None });
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, _| (w.tabs.len(), w.active)), (2, 1));
    active(&ws, cx).read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "src/b.ts", 110))));
    // Another comparison is at its start; the same one, where it was.
    drop(ws);
    let range = |base: &str| dv_cli::Compare::Range { base: base.into(), target: Some("feature".into()), direct: false };
    for (base, there) in [("main~0", false), ("main", true)] {
        let held = hold("diff");
        let (ws, cx) = start_again(state.clone(), cx);
        ask(&ws, cx, range(base), None);
        release(held, cx);
        active(&ws, cx).read_with(cx, |r, _| assert_eq!(r.scroll_y(), if there { place(r) } else { 0. }, "{base}"));
    }
}

#[gpui::test]
fn the_files_of_a_diff_are_where_they_were(cx: &mut TestAppContext) {
    let repo = many(80);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Folders that close once the marks are read, over what is in view.
    review.update(cx, |r, cx| r.mark_viewed(&r.files_in("src/part2"), true, cx));
    cx.run_until_parked();
    let h = review.read_with(cx, |r, _| r.shown.tree_layout.height(0));
    scroll_tree(&review, cx, 20.4 * h);
    let at = |r: &Review| ["f42.ts", "part5"].map(|label| row_in_tree(r, label));
    let was = review.read_with(cx, |r, _| at(r));
    assert!(was[0].is_some_and(|y| y > 0 && y < 600), "{was:?}");
    drop(review);
    let (ws, cx) = restart_marks_late(&repo, ws, cx);
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| at(r)), was);
}

/// Also where the file shown isn't in view, and with files added over what is.
#[gpui::test]
fn the_files_beside_a_file_are_where_they_were(cx: &mut TestAppContext) {
    let repo = many(80);
    let (ws, cx) = open(cx, &repo.path);
    let file = open_file(&ws, cx, "src/part1/f12.ts", version(None));
    for dir in ["part8", "part7", "part6", "part5", "part4", "part3"] {
        click(cx, &format!("explorer:src/{dir}/"));
    }
    let h = file.read_with(cx, |r, _| r.shown.tree_layout.height(0).max(crate::side_panel::tree_layout(1).total()));
    scroll_tree(&file, cx, 24.6 * h);
    let at = |cx: &mut VisualTestContext| bounds(cx, "explorer:src/part4/f45.ts").map(|b| b.top());
    let was = at(cx);
    assert!(was.is_some() && bounds(cx, "explorer:src/part1/f12.ts").is_none());
    drop(file);
    let (ws, cx) = restart(&repo, ws, cx);
    assert_eq!(at(cx), was);
    let state = quit(&repo, &ws, cx);
    drop(ws);
    std::fs::write(repo.path.join("src/part3/added.ts"), "added\n").unwrap();
    let (ws, cx) = start_again(state, cx);
    assert_eq!(at(cx), was);
    scroll_tree(&active(&ws, cx), cx, 0.);
    assert!(bounds(cx, "explorer:src/part3/added.ts").is_some());
}

/// The commit that was shown is gone: where its tree was is of no other one.
#[gpui::test]
fn the_tree_of_a_commit_that_is_gone_is_forgotten(cx: &mut TestAppContext) {
    let repo = many(40);
    for f in 10..50 {
        let path = repo.path.join(format!("src/part{}/f{f}.ts", f / 10));
        std::fs::write(&path, std::fs::read_to_string(&path).unwrap() + "more\n").unwrap();
    }
    git(&repo.path, &["commit", "-q", "-am", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    scroll_tree(&review, cx, 300.);
    drop(review);
    let state = quit(&repo, &ws, cx);
    drop(ws);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "another"]);
    let (ws, cx) = start_again(state, cx);
    let review = active(&ws, cx);
    let tree = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.sel.clone(), f32::from(r.tree_scroll.offset().y)));
    assert_eq!(tree(cx), (Selection::All, 0.));
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    assert_eq!(tree(cx), (nth_of(&review, cx, 0), 0.));
}

/// So is that of a comparison another one was picked in place of before it was there.
#[gpui::test]
fn the_tree_of_a_comparison_never_shown_is_forgotten(cx: &mut TestAppContext) {
    let repo = many(40);
    git(&repo.path, &["commit", "-q", "--allow-empty", "-m", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    scroll_tree(&review, cx, 300.);
    drop(review);
    let state = quit(&repo, &ws, cx);
    drop(ws);
    let held = hold("diff");
    let (ws, cx) = start_again(state, cx);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature~1"), cx));
    held.send(()).ok();
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.shown.tree_rows.len() > 40 && r.tree_scroll.offset().y == px(0.), "{:?}", r.tree_scroll.offset()));
}

/// Something else is picked in a tab opened again on a commit, before the commits are listed.
#[gpui::test]
fn what_is_picked_before_the_commit_is_there_is_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    std::fs::write(repo.path.join("a.ts"), "not committed\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    drop(review);
    let state = quit(&repo, &ws, cx);
    drop(ws);
    let held = hold("commits");
    let (ws, cx) = start_again(state, cx);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        assert!(!matches!(r.commits, crate::commits_view::CommitsState::Ready(_)));
        r.select(Selection::Wip, cx);
    });
    cx.run_until_parked();
    held.send(()).unwrap();
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((&r.shown.sel, &r.selection), (&Selection::Wip, &Selection::Wip)));
}

/// Another comparison was on its way as the app quit, in place of a commit read far down: it is opened
/// from its top.
#[gpui::test]
fn a_comparison_on_its_way_is_opened_from_its_top(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 90)));
    let held = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    cx.run_until_parked();
    drop(review);
    let state = quit(&repo, &ws, cx);
    drop((ws, held));
    let (ws, cx) = start_again(state, cx);
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!((r.explicit.as_ref(), &r.shown.sel, r.scroll_y()), (Some(&DiffSpec::direct("main", "feature")), &Selection::All, 0.));
    });
}

/// Texts of many lines, tables and code, and code with long lines.
fn guides() -> Fixture {
    let part = |i: usize, word: &str| {
        let long = format!("{word} is read here and there. ").repeat(i % 11 + 6);
        format!("## Part {i}\n\n{long}\n\n| no | text |\n|---|---|\n| {i} | {long} |\n\n```ts\nlet a = {i}; // {long}\n```\n\n")
    };
    let text = |to: &str| (1..=30).map(|i| part(i, if i % 2 == 0 { to } else { "This" })).collect::<String>();
    let code = |to: &str| lines(200, |i| format!("let a{i} = {to}; {}", "// and more ".repeat(i * 7 % 40)));
    Fixture::new(&[("docs/a.md", text("One"), text("Another one")), ("docs/b.md", text("One"), text("Another one")), ("src/c.ts", code("1"), code("2"))])
}

const READ: &str = r#"{"markdown_preview":true,"word_wrap":true}"#;

/// The app with a second tab of the same changes.
fn two_tabs<'a>(cx: &'a mut TestAppContext, repo: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (ws, cx) = open_with(cx, repo, READ);
    ws.update_in(cx, |w, window, cx| {
        let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::direct("main", "feature")), ..TabSpec::default() };
        w.open(spec, None, true, false, window, cx)
    });
    cx.run_until_parked();
    (ws, cx)
}

/// What a frame begins after it was drawn is done.
fn after_frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

/// Shows the tab that `keys` go to: what each frame shows of it.
fn frames_of_tab(ws: &Entity<Workspace>, cx: &mut VisualTestContext, keys: &str) -> Vec<Seen> {
    let before = active(ws, cx);
    after_frame(cx);
    let frames = frames_of(|| {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    });
    assert!(before != active(ws, cx) && !frames.is_empty());
    frames
}

/// What was read of the second tab, and the app started again with the first one shown.
fn started_beside<'a>(repo: &Fixture, ws: Entity<Workspace>, cx: &'a mut VisualTestContext) -> (Seen, Entity<Workspace>, &'a mut VisualTestContext) {
    let was = seen_in(&ws, cx);
    let mut state = quit(repo, &ws, cx);
    state.active = 0;
    drop(ws);
    let (ws, cx) = start_again(state, cx);
    (was, ws, cx)
}

/// `frames` are all of what was read, and of nothing else before that.
fn is_only(frames: &[Seen], was: &Seen, what: &str) {
    let starts = |f: &Seen| f.iter().take(3).cloned().collect::<Vec<_>>();
    assert!(frames.iter().all(|f| f == was), "{what}: {:#?}\nwas {:?}", frames.iter().map(starts).collect::<Vec<_>>(), starts(was));
}

/// Its first frame is of where it was read, with its comments, which come last, and so are those after
/// it.
#[gpui::test]
fn a_tab_shown_first_is_where_it_was_read_in_every_frame(cx: &mut TestAppContext) {
    let repo = guides();
    leave(&repo, "docs/b.md", Side::New, (27, 27), "Why?");
    leave(&repo, "src/c.ts", Side::New, (62, 62), "Why?");
    let (mut ws, mut cx) = two_tabs(cx, &repo);
    let mut commented = 0;
    for split in [false, true] {
        for (path, line, down) in [("docs/a.md", 131, -40.), ("docs/b.md", 23, 200.), ("src/c.ts", 60, 250.)] {
            ws.update(cx, |w, cx| w.set_split(split, cx));
            let review = active(&ws, cx);
            review.update(cx, |r, cx| r.go_to_line(file_index(r, path), line, cx));
            cx.run_until_parked();
            scroll_to(&review, cx, |r| r.scroll_y() + down);
            commented += review.read_with(cx, |r, _| r.comments.slots.iter().filter(|s| on_screen(r, s.row as usize)).count());
            drop(review);
            let was;
            (was, ws, cx) = started_beside(&repo, ws, cx);
            assert!(was[0].1 < 0 || was[0].0 != "docs/a.md: ", "{was:?}");
            let held = hold("read-comments");
            let frames = frames_of(|| {
                cx.simulate_keystrokes("cmd-2");
                cx.run_until_parked();
                release(held, cx);
            });
            assert!(!frames.is_empty());
            is_only(&frames, &was, &format!("{path}, split: {split}"));
        }
    }
    assert!(commented >= 4, "{commented}");
}

/// Also at its end, which is known only once its passages are measured.
#[gpui::test]
fn a_tab_shown_first_is_at_its_end_in_every_frame(cx: &mut TestAppContext) {
    let part = |i: usize, word: &str| format!("| no | text |\n|---|---|\n| {i} | {} |\n\n", format!("{word} {i} is told here. ").repeat(40));
    let text = |to: &str| (1..=40).map(|i| part(i, to)).collect::<String>();
    let repo = Fixture::new(&[("docs/a.md", text("One"), text("Another one"))]);
    let (ws, cx) = two_tabs(cx, &repo);
    scroll_to(&active(&ws, cx), cx, |r| r.max_scroll());
    scroll_to(&active(&ws, cx), cx, |r| r.max_scroll());
    let (was, ws, cx) = started_beside(&repo, ws, cx);
    is_only(&frames_of_tab(&ws, cx, "cmd-2"), &was, "the end");
}

/// Files folded for being viewed are over what was read.
#[gpui::test]
fn a_tab_shown_first_waits_for_its_marks(cx: &mut TestAppContext) {
    let repo = many(40);
    let (ws, cx) = two_tabs(cx, &repo);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.mark_viewed(&(0..20).collect::<Vec<_>>(), true, cx));
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/part3/f30.ts", 30)) - 400.);
    drop(review);
    let held = hold("marks");
    let (was, ws, cx) = started_beside(&repo, ws, cx);
    let frames = frames_of(|| {
        cx.simulate_keystrokes("cmd-2");
        cx.run_until_parked();
        release(held, cx);
    });
    // The other tab, which is at its start, isn't waited for.
    let of_tab: Vec<Seen> = frames.into_iter().filter(|f| f[0] != ("src/part1/f10.ts: ".to_owned(), 0)).collect();
    assert!(!of_tab.is_empty() && active(&ws, cx).read_with(cx, |r, _| r.in_place_of.is_none()));
    is_only(&of_tab, &was, "marks");
}

/// The window has another size by now, or other panels: its lines wrap otherwise.
#[gpui::test]
fn a_tab_shown_again_is_laid_out_for_its_room_in_every_frame(cx: &mut TestAppContext) {
    let repo = guides();
    let (ws, cx) = two_tabs(cx, &repo);
    for what in ["window", "side panel", "sidebar"] {
        for (path, line) in [("docs/b.md", 23), ("src/c.ts", 60)] {
            let review = active(&ws, cx);
            review.update(cx, |r, cx| r.go_to_line(file_index(r, path), line, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("cmd-1");
            cx.run_until_parked();
            match what {
                "window" => cx.simulate_resize(size(px(1100.), px(700.))),
                "side panel" => cx.simulate_keystrokes("cmd-b"),
                _ => cx.simulate_keystrokes("alt-cmd-b"),
            }
            cx.run_until_parked();
            let frames = frames_of_tab(&ws, cx, "cmd-2");
            let w = |r: &Review| (r.area_w, r.shown.wrapped_w, f32::from(r.diff_scroll.bounds().size.width));
            let (area, wrapped, drawn) = review.read_with(cx, |r, _| w(r));
            assert!(area == drawn && wrapped == drawn, "{what}: {area} {wrapped} {drawn}");
            is_only(&frames, &seen_in(&ws, cx), what);
        }
    }
}

/// So is the one shown as another is closed.
#[gpui::test]
fn a_tab_shown_after_another_is_closed_is_laid_out_for_its_room(cx: &mut TestAppContext) {
    let repo = guides();
    let (ws, cx) = two_tabs(cx, &repo);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_line(file_index(r, "docs/b.md"), 23, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-1");
    cx.simulate_resize(size(px(1100.), px(700.)));
    cx.run_until_parked();
    let frames = frames_of_tab(&ws, cx, "cmd-w");
    assert_eq!((active(&ws, cx), ws.read_with(cx, |w, _| w.tabs.len())), (review, 1));
    is_only(&frames, &seen_in(&ws, cx), "closed");
}

/// A whole file has less room than a comparison, under another head.
#[gpui::test]
fn a_file_and_its_diff_are_where_they_were_read_in_every_frame(cx: &mut TestAppContext) {
    let repo = guides();
    let (ws, cx) = open_with(cx, &repo, READ);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_line(file_index(r, "docs/b.md"), 23, cx));
    cx.run_until_parked();
    let diff = seen_in(&ws, cx);
    let file = open_file(&ws, cx, "docs/a.md", version(Some("feature")));
    scroll_to(&file, cx, |r| (r.max_scroll() / 2.).round());
    drop((review, file));
    let (whole, ws, cx) = started_beside(&repo, ws, cx);
    is_only(&frames_of_tab(&ws, cx, "cmd-2"), &whole, "file");
    let mut state = quit(&repo, &ws, cx);
    state.active = 1;
    drop(ws);
    let (ws, cx) = start_again(state, cx);
    is_only(&frames_of_tab(&ws, cx, "cmd-1"), &diff, "diff");
}

/// Read out of sight, it wasn't laid out yet.
#[gpui::test]
fn a_tab_read_out_of_sight_is_where_it_was_read_in_every_frame(cx: &mut TestAppContext) {
    let repo = guides();
    let (ws, cx) = two_tabs(cx, &repo);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_line(file_index(r, "docs/b.md"), 23, cx));
    cx.run_until_parked();
    drop(review);
    let (was, ws, cx) = started_beside(&repo, ws, cx);
    let held = hold("diff");
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    release(held, cx);
    ws.read_with(cx, |w, cx| assert!(w.tabs[1].read(cx).shown.doc.is_some(), "read out of sight"));
    is_only(&frames_of_tab(&ws, cx, "cmd-2"), &was, "read out of sight");
}

/// What it takes the place of stays until its comments are read, also if that takes long. Its commits
/// and comments don't wait for its diff.
#[gpui::test]
fn a_tab_shown_first_comes_at_once_with_its_comments(cx: &mut TestAppContext) {
    let repo = guides();
    leave(&repo, "src/c.ts", Side::New, (62, 62), "Why?");
    let (ws, cx) = two_tabs(cx, &repo);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_line(file_index(r, "src/c.ts"), 60, cx));
    cx.run_until_parked();
    drop(review);
    let (was, ws, cx) = started_beside(&repo, ws, cx);
    let (diff, comments) = (hold("diff"), hold("read-comments"));
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    let review = active(&ws, cx);
    let reading = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (matches!(r.commits, CommitsState::Ready(_)), r.comments.reading, r.shown.doc.is_some()));
    assert_eq!(reading(cx), (true, true, false), "beside the diff");
    release(diff, cx);
    let frames = frames_of(|| {
        cx.executor().advance_clock(crate::entrance::HOLD + Duration::from_millis(50));
        cx.run_until_parked();
    });
    assert!(frames.is_empty() && review.read_with(cx, |r, _| r.in_place_of.is_some()), "its comments are still to come");
    let frames = frames_of(|| release(comments, cx));
    is_only(&frames, &was, "with its comments");
    assert!(!frames.is_empty() && review.read_with(cx, |r, _| r.in_place_of.is_none() && !r.comments.stale && r.comments.placed));
    // Its last commit is known to be what is shown: comments that aren't in that aren't looked for in it again.
    review.read_with(cx, |r, _| assert_eq!(r.latest_commit(), r.versions_shown().unwrap().new));
}

/// Without them, it doesn't wait for good.
#[gpui::test]
fn a_tab_shown_first_waits_for_its_comments_only_so_long(cx: &mut TestAppContext) {
    let repo = guides();
    leave(&repo, "src/c.ts", Side::New, (62, 62), "Why?");
    let (ws, cx) = two_tabs(cx, &repo);
    let (_, ws, cx) = started_beside(&repo, ws, cx);
    let comments = hold("read-comments");
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    let review = active(&ws, cx);
    for (waited, held) in [(crate::entrance::HOLD, true), (crate::entrance::REST - crate::entrance::HOLD, false)] {
        cx.executor().advance_clock(waited);
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| r.in_place_of.is_some()), held);
    }
    assert!(!review.read_with(cx, |r, _| r.doc_came.fading() || r.comments.placed), "it is seen at once");
    release(comments, cx);
    assert!(review.read_with(cx, |r, _| r.comments.placed));
}

/// The folders pinned over the tree are there in its first frame.
#[gpui::test]
fn the_tree_of_a_tab_shown_first_is_whole_in_every_frame(cx: &mut TestAppContext) {
    let repo = many(40);
    let (ws, cx) = two_tabs(cx, &repo);
    scroll_tree(&active(&ws, cx), cx, 300.);
    let (_, ws, cx) = started_beside(&repo, ws, cx);
    PINNED.take();
    frames_of_tab(&ws, cx, "cmd-2");
    assert!(active(&ws, cx).read_with(cx, |r, _| r.tree_scroll.offset().y < px(-200.)), "where it was");
    let drawn = PINNED.take();
    assert!(drawn.contains(&2) && !drawn.contains(&1), "src and the one in it: {drawn:?}");
}

/// Its text is as it was shaped, gone back to.
#[gpui::test]
fn a_tab_gone_back_to_shapes_nothing_anew(cx: &mut TestAppContext) {
    let repo = guides();
    let (ws, cx) = two_tabs(cx, &repo);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_line(file_index(r, "src/c.ts"), 60, cx));
    cx.run_until_parked();
    let shaped = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.lines_held.borrow().iter().map(std::sync::Arc::as_ptr).collect::<HashSet<_>>());
    let was = shaped(cx);
    assert!(was.len() > 20, "{}", was.len());
    for keys in ["cmd-1", "cmd-2"] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }
    assert_eq!(shaped(cx), was);
}

/// Going from tab to tab changes nothing about which answers wait in them.
#[gpui::test]
fn going_to_a_tab_reads_no_answers_again(cx: &mut TestAppContext) {
    let repo = guides();
    leave(&repo, "src/c.ts", Side::New, (62, 62), "Why?");
    let (ws, cx) = two_tabs(cx, &repo);
    let reads = |cx: &mut VisualTestContext| ws.read_with(cx, |w, _| w.behind.reads);
    let was = reads(cx);
    for keys in ["cmd-1", "cmd-2", "cmd-1"] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }
    assert_eq!(reads(cx), was);
}

/// What was read is hidden around the hunks until its file is read.
#[gpui::test]
fn a_tab_shown_first_waits_for_the_lines_around_its_hunks(cx: &mut TestAppContext) {
    let text = |to: &str| lines(400, |i| if i == 5 || i == 390 { format!("let a{i} = {to};") } else { format!("let a{i} = {i};") });
    let repo = Fixture::new(&[("a.ts", text("1"), text("2"))]);
    let (ws, cx) = two_tabs(cx, &repo);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.expand(0, 1, true, cx));
    cx.run_until_parked();
    let row = |r: &Review, no: u32| r.shown.doc.as_ref().unwrap().line_row(r.line_numbered(0, false, no).unwrap()).unwrap() as usize;
    scroll_to(&review, cx, |r| r.shown.layout.top(row(r, 200)) - 100.);
    drop(review);
    let (was, ws, cx) = started_beside(&repo, ws, cx);
    is_only(&frames_of_tab(&ws, cx, "cmd-2"), &was, "around the hunks");
}

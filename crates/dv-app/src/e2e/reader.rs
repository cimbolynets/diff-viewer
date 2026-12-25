//! What a reader did in a diff stays theirs, whatever takes its place and gives it back.

use super::comments::{comment_on, leave, start_again, write};
use super::state::{Reading, check, reading};
use super::*;
use crate::commits_view::Selection;
use crate::selection::{SelSide, TextPos, TextSelection};
use dv_core::comments::Side;

/// Line `i` of `src/b.ts`: every tenth is wider than the view.
fn b(i: usize, rest: &str) -> String {
    let wide = if i.is_multiple_of(10) { " wide".repeat(120) } else { String::new() };
    format!("const value{i} = {rest};{wide}")
}

/// Three commits over `main`, and changes that aren't committed: files at many places of a tree, one
/// of them generated and one deleted, changed at places far from each other.
pub(super) fn much() -> Fixture {
    let changed = |n: usize, at: &'static [usize]| (lines(n, |i| b(i, "1")), lines(n, move |i| b(i, if at.contains(&i) { "2" } else { "1" })));
    let mut files: Vec<(String, String, String)> = vec![
        ("package-lock.json".into(), lines(30, |i| format!("l{i}")), lines(30, |i| format!("m{i}"))),
        ("src/gone.ts".into(), lines(12, |i| format!("gone {i}")), String::new()),
    ];
    for (path, n, at) in [("src/a.ts", 90, &[10, 70][..]), ("src/b.ts", 200, &[20, 90, 130, 180]), ("src/c.ts", 60, &[30])] {
        let (old, new) = changed(n, at);
        files.push((path.into(), old, new));
    }
    for i in 0..60 {
        let (old, new) = changed(12, &[5]);
        files.push((format!("lib/part{}/f{i}.ts", i / 6), old, new));
    }
    let repo = Fixture::new(&files.iter().map(|(p, a, b)| (p.as_str(), a.clone(), b.clone())).collect::<Vec<_>>());
    git(&repo.path, &["rm", "-q", "src/gone.ts"]);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "first"]);
    commit(&repo, "src/a.ts", 80, "second", "second");
    commit(&repo, "src/b.ts", 100, "third", "third");
    change(&repo, "src/c.ts", 40, "not committed");
    repo
}

/// Changes line `no` of `path`.
pub(super) fn change(repo: &Fixture, path: &str, no: usize, to: &str) {
    let now = std::fs::read_to_string(repo.path.join(path)).unwrap();
    write(repo, path, &now.lines().enumerate().map(|(i, l)| if i + 1 == no { format!("{to}\n") } else { format!("{l}\n") }).collect::<String>());
}

pub(super) fn commit(repo: &Fixture, path: &str, no: usize, to: &str, subject: &str) {
    change(repo, path, no, to);
    git(&repo.path, &["commit", "-q", "-m", subject, "--", path]);
}

/// Everything a reader can do in a diff, in `review`: what there is to see of it then.
fn read_all_over(review: &Entity<Review>, cx: &mut VisualTestContext, one_file: bool, wrap: bool) -> Reading {
    review.update_in(cx, |r, window, cx| {
        let f = |path: &str| file_index(r, path);
        let (a, b, c, lock, gone, marked) = (f("src/a.ts"), f("src/b.ts"), f("src/c.ts"), f("package-lock.json"), f("src/gone.ts"), f("lib/part0/f3.ts"));
        r.toggle_card(lock, cx);
        r.toggle_fold(gone, cx);
        r.toggle_fold(c, cx);
        r.toggle_viewed(marked, cx);
        // Closed, as all of it is.
        r.mark_viewed(&r.files_in("lib/part2"), true, cx);
        r.toggle_dir("lib/part1", cx);
        r.expand(a, 1, false, cx);
        r.expand(b, 2, false, cx);
        r.set_query_text("value1", window, cx);
    });
    cx.run_until_parked();
    comment_on(review, cx, "src/b.ts", Side::New, (92, 92));
    cx.simulate_input("not sent");
    review.update_in(cx, |r, window, cx| {
        window.focus(&r.diff_focus, cx);
        let file = file_index(r, "src/b.ts");
        r.go_to_file(file, cx);
    });
    cx.run_until_parked();
    focus_diff(review, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("const value9");
    cx.simulate_keystrokes("enter enter enter");
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| {
        let on = r.search.matches.iter().position(|m| {
            let l = &r.shown.doc.as_ref().unwrap().diff.lines[m.line as usize];
            l.new_no == 130 && l.kind == dv_core::model::LineKind::Added
        });
        r.select_match(on.unwrap(), cx);
        let b = file_index(r, "src/b.ts");
        r.set_file_x(b, 210.);
        let side = if r.split { SelSide::New } else { SelSide::Unified };
        let pos = |no: u32, offset| TextPos { row: row_of(r, "src/b.ts", no) as u32, offset };
        r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), pos(128, 6), pos(131, 9), side));
        r.tree_scroll.set_offset(gpui::point(px(0.), px(-130.)));
        window.focus(&r.diff_focus, cx);
    });
    scroll_to(review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 127)) - 71.);
    let was = review.read_with(cx, |r, _| {
        check(r, true);
        reading(r)
    });
    // There is something of each kind to lose.
    assert_eq!((was.of.as_str(), was.file.as_deref(), was.sideways.len(), was.around.len()), ("All", Some("src/b.ts"), usize::from(!wrap), 2), "{was:#?}");
    assert_eq!((&was.opened[..], was.viewed.len(), was.folded.len()), (&["package-lock.json".to_owned()][..], 7, 8));
    assert!(was.folded.contains(&"src/c.ts".to_owned()) && !was.folded.contains(&"src/gone.ts".to_owned()));
    assert!(was.selected.as_ref().is_some_and(|s| s.lines().count() >= 4) && was.tree[0].1 < 0 && was.cards.len() == 2, "{was:#?}");
    assert!(was.found.1.is_some() && was.finding.as_ref().is_some_and(|f| f.0 == "src/b.ts" && f.2.is_some()), "{was:#?}");
    assert!(was.rows.iter().any(|(text, _)| text.contains("value130")) && (one_file || was.rows.len() > 5));
    was
}

/// Opens [`much`] in each layout, and has `then` done with what a reader did there.
fn in_every_layout(cx: &mut TestAppContext, then: impl Fn(&Fixture, Entity<Workspace>, &mut VisualTestContext, Reading, &str)) {
    for (split, one_file, wrap) in [(false, false, false), (true, false, false), (false, true, false), (true, true, false), (false, false, true), (true, false, true)] {
        let repo = much();
        leave(&repo, "src/b.ts", Side::New, (130, 130), "a comment");
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
        cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = wrap));
        ws.update(cx, |w, cx| {
            w.set_split(split, cx);
            w.set_one_file(one_file, cx);
        });
        cx.run_until_parked();
        let was = read_all_over(&active(&ws, cx), cx, one_file, wrap);
        then(&repo, ws, cx, was, &format!("split: {split}, one file: {one_file}, wrap: {wrap}"));
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn everything_stays_when_nothing_changed(cx: &mut TestAppContext) {
    in_every_layout(cx, |_, ws, cx, was, layout| {
        let review = active(&ws, cx);
        refresh(&review, cx);
        review.read_with(cx, |r, _| {
            check(r, true);
            assert_eq!(reading(r), was, "{layout}");
        });
    });
}

/// A file more before all others, and lines more over what is read, in its file.
#[gpui::test]
fn everything_stays_on_its_lines_when_others_change(cx: &mut TestAppContext) {
    in_every_layout(cx, |repo, ws, cx, was, layout| {
        let review = active(&ws, cx);
        std::fs::create_dir(repo.path.join("aaa")).unwrap();
        write(repo, "aaa/first.ts", &lines(40, |i| format!("first {i}")));
        git(&repo.path, &["add", "aaa"]);
        change(repo, "src/b.ts", 20, "more\nand more\nand more");
        refresh(&review, cx);
        review.read_with(cx, |r, _| {
            check(r, true);
            let now = reading(r);
            // Three lines are in the place of one: what is under them has the number two more.
            let down = |no: u32| if no > 20 { no + 2 } else { no };
            let mut then = was.clone();
            then.cards.iter_mut().filter(|c| c.1 == "src/b.ts").for_each(|c| c.2 = down(c.2));
            then.around.get_mut("src/b.ts").unwrap().iter_mut().for_each(|r| *r = (down(r.0), down(r.1)));
            // Numbers of the lines, and those of the search found in the new file.
            let text = |found: &Option<String>| found.as_ref().map(|l| l.split_once(": ").unwrap().1.to_owned());
            assert_eq!((text(&now.found.1), now.found.0), (text(&then.found.1), then.found.0), "{layout}");
            assert_eq!(now.finding.as_ref().map(|f| (&f.0, f.1, text(&f.2))), then.finding.as_ref().map(|f| (&f.0, f.1, text(&f.2))), "{layout}");
            (then.found, then.finding) = (now.found.clone(), now.finding.clone());
            assert_eq!(now, then, "{layout}");
        });
    });
}

/// To each part of the changes, from one to the next, and back. The last of them has none of the
/// lines commented.
#[gpui::test]
fn everything_stays_while_a_part_is_shown(cx: &mut TestAppContext) {
    in_every_layout(cx, |_, ws, cx, was, layout| {
        let review = active(&ws, cx);
        let parts = [nth_of(&review, cx, 1), nth_of(&review, cx, 2), Selection::Wip, nth_of(&review, cx, 0), nth_of(&review, cx, 1)];
        for (sel, path) in parts.into_iter().zip(["src/a.ts", "src/b.ts", "src/c.ts", "src/a.ts", "src/a.ts"]) {
            review.update(cx, |r, cx| r.select(sel.clone(), cx));
            cx.run_until_parked();
            review.read_with(cx, |r, _| {
                check(r, true);
                let now = reading(r);
                // Nothing done in all of the changes is done in it.
                assert_eq!((r.shown.sel.clone(), now.selected.as_ref(), now.sideways.len(), now.around.len(), now.viewed.len(), now.found.1.as_ref()), (sel, None, 0, 0, 0, None), "{layout}");
                assert_eq!(r.scroll_y(), 0., "{layout}");
                assert!(r.shown.doc.as_ref().unwrap().diff.files.iter().any(|f| f.path() == path));
            });
            // What is done in a part is of that part.
            review.update(cx, |r, cx| {
                let f = file_index(r, path);
                r.toggle_fold(f, cx);
                r.expand(f, 0, true, cx);
                r.set_file_x(f, 90.);
            });
            cx.run_until_parked();
        }
        review.update(cx, |r, cx| r.select(Selection::All, cx));
        // At once, and once all that is read for it has come.
        for _ in 0..2 {
            review.read_with(cx, |r, _| {
                check(r, false);
                assert_eq!(reading(r), was, "{layout}");
            });
            cx.run_until_parked();
        }
        review.read_with(cx, |r, _| check(r, true));
    });
}

/// A comment begun on a line that a commit doesn't have yet is on it again at once, before it is looked
/// for where the comments are.
#[gpui::test]
fn a_new_comment_is_where_it_was_begun_after_a_commit_without_its_line(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "b.ts", Side::New, (60, 60));
    cx.simulate_input("not sent");
    // After the diff, which has none of its lines.
    back_at_the_new_comment(&review, cx, 1);
}

/// So is one begun on a line not committed, on another branch by now: it is only where the line is as it
/// was.
#[gpui::test]
fn a_new_comment_of_another_branch_is_where_it_was_after_a_commit(cx: &mut TestAppContext) {
    let text = |line: &str| lines(100, |i| if i == 60 { line.into() } else { format!("b{i}") });
    let repo = Fixture::new(&[("a.ts", "1\n".into(), "2\n".into()), ("b.ts", text("b60"), text("b60") + "last\n")]);
    git(&repo.path, &["checkout", "-q", "main"]);
    std::fs::write(repo.path.join("b.ts"), text("not committed")).unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "b.ts", Side::New, (60, 60));
    cx.simulate_input("not sent");
    git(&repo.path, &["checkout", "-q", "-b", "next"]);
    std::fs::write(repo.path.join("a.ts"), "3\n").unwrap();
    git(&repo.path, &["commit", "-q", "-m", "next", "a.ts"]);
    refresh(&review, cx);
    back_at_the_new_comment(&review, cx, 0);
}

/// There are `in_commit` cards after the first commit's diff, and none in it.
fn back_at_the_new_comment(review: &Entity<Review>, cx: &mut VisualTestContext, in_commit: usize) {
    let was = review.read_with(cx, |r, _| reading(r));
    assert_eq!((&was.cards[0].1[..], was.cards[0].2, was.cards.len(), was.end.len()), ("b.ts", 60, 1, 0));
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        assert_eq!((r.comments.slots.len(), r.comments.end.len()), (0, in_commit));
        r.select(Selection::All, cx);
        assert_eq!((reading(r).cards, reading(r).end), (was.cards, was.end));
    });
}

/// What was being done with the pointer is over: the button can be let go of elsewhere.
#[gpui::test]
fn a_selection_being_drawn_ends_with_the_commit_opened(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        let pos = |no: u32| TextPos { row: row_of(r, "b.ts", no) as u32, offset: 1 };
        r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), pos(10), pos(12), SelSide::Unified));
        r.shown.selecting = true;
        r.select(nth(r, 0), cx);
    });
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        assert!(!r.shown.selecting);
        r.select(Selection::All, cx);
        assert!(!r.shown.selecting && r.shown.text_sel.is_some());
    });
}

/// What was being read for it isn't waited for: nothing is gone to by itself later on, and what didn't come
/// is asked for again.
#[gpui::test]
fn what_was_on_its_way_ends_with_the_commit_opened(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let to_commit_and_back = |cx: &mut VisualTestContext, meanwhile: &mut dyn FnMut(&mut VisualTestContext)| {
        review.update(cx, |r, cx| r.select(nth(r, 0), cx));
        cx.run_until_parked();
        meanwhile(cx);
        review.update(cx, |r, cx| r.select(Selection::All, cx));
        cx.run_until_parked();
    };
    let mut held = Some(hold("text"));
    review.update(cx, |r, cx| r.go_to_line(file_index(r, "b.ts"), 20, cx));
    cx.run_until_parked();
    to_commit_and_back(cx, &mut |cx| release(held.take().unwrap(), cx));
    scroll_to(&review, cx, |_| 100.);
    review.update(cx, |r, cx| r.look_below(file_index(r, "b.ts"), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.scroll_y(), shown_line(r, 20)), (100., None)));
    // Nor is it known for good that a file couldn't be read.
    review.update(cx, |r, _| r.shown.file_texts.insert(file_index(r, "b.ts"), crate::context::FileText::Failed));
    to_commit_and_back(cx, &mut |_| {});
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// line 20")));
}

/// A file too short for its header to be at the top, with another below it, is the current one still,
/// though the rows are laid out otherwise by then.
#[gpui::test]
fn the_file_gone_to_is_the_current_one_after_a_commit(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", lines(80, |i| format!("a{i}")), lines(80, |i| format!("b{i}"))), ("y.ts", "1\n".into(), "2\n".into()), ("z.ts", "1\n".into(), "2\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_file(1, cx));
    cx.run_until_parked();
    let current = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.current_file(), r.top_row() < r.shown.doc.as_ref().unwrap().file_rows[1] as usize));
    assert_eq!(current(cx), (Some(1), true));
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    ws.update(cx, |w, cx| w.set_split(true, cx));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    assert_eq!(current(cx), (Some(1), true));
}

/// The uncommitted changes read far down in a file that all of the changes didn't have yet are
/// committed: once those are read again, it is read on there.
#[gpui::test]
fn a_file_committed_as_it_is_read_is_read_on_in_all_of_the_changes(cx: &mut TestAppContext) {
    let repo = commits_repo();
    std::fs::write(repo.path.join("a.ts"), "not committed\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    std::fs::write(repo.path.join("new.ts"), lines(150, |i| format!("new{i}"))).unwrap();
    git(&repo.path, &["add", "-A"]);
    refresh(&review, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "new.ts", 90)));
    let was = review.read_with(cx, |r, _| super::state::rows(r));
    assert!(was[0].0.starts_with("new.ts"));
    git(&repo.path, &["commit", "-q", "-m", "all of it"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((&r.shown.sel, super::state::rows(r)), (&Selection::All, was)));
}

/// Nor is anything said of a comparison that there is none of.
#[gpui::test]
fn nothing_is_said_of_a_comparison_that_isnt_there(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        assert!(r.merge_base.is_some());
        let version = r.version(false).unwrap();
        r.nav.landed = Some(crate::navigation::Spot { version, path: "a.ts".into(), line: 1, range: 0..4, text: "base".into() });
        r.set_explicit(DiffSpec::merge_base("main", "nowhere"), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        check(r, true);
        assert!(r.shown.doc.is_none() && r.merge_base.is_none() && r.nav.landed.is_none());
    });
}

/// Another tab before it, and then all of it again.
#[gpui::test]
fn everything_stays_while_another_tab_is_shown(cx: &mut TestAppContext) {
    in_every_layout(cx, |repo, ws, cx, was, layout| {
        let review = active(&ws, cx);
        let other = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::direct("main", "feature")), ..TabSpec::default() };
        ws.update_in(cx, |w, window, cx| w.open(other, None, true, true, window, cx));
        cx.run_until_parked();
        assert_ne!(active(&ws, cx), review);
        let at = ws.read_with(cx, |w, _| w.tabs.iter().position(|t| *t == review).unwrap());
        ws.update_in(cx, |w, window, cx| w.activate(at, window, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            check(r, true);
            assert_eq!(reading(r), was, "{layout}");
        });
    });
}

/// Nothing of a diff is left where there is none, whatever was done in it: not found, or a file that
/// isn't there any more.
#[gpui::test]
fn nothing_is_left_where_no_diff_is(cx: &mut TestAppContext) {
    in_every_layout(cx, |repo, ws, cx, _, layout| {
        let review = active(&ws, cx);
        review.update(cx, |r, cx| r.open_file(file_index(r, "src/b.ts"), Some(130), cx));
        cx.run_until_parked();
        let file = active(&ws, cx);
        assert_ne!(file, review);
        file.update_in(cx, |r, window, cx| {
            r.set_query_text("value1", window, cx);
            r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), TextPos { row: 3, offset: 0 }, TextPos { row: 6, offset: 4 }, SelSide::Unified));
        });
        cx.run_until_parked();
        std::fs::remove_file(repo.path.join("src/b.ts")).unwrap();
        file.update(cx, |r, cx| r.refresh(cx));
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "nowhere"), cx));
        cx.run_until_parked();
        for tab in [&file, &review] {
            tab.read_with(cx, |r, _| {
                assert!(r.shown.doc.is_none(), "{layout}");
                check(r, true);
            });
        }
    });
}

/// Another comparison is begun with nothing done in it, also in the files that both have.
#[gpui::test]
fn another_comparison_has_nothing_of_the_one_before(cx: &mut TestAppContext) {
    in_every_layout(cx, |repo, ws, cx, _, layout| {
        let review = active(&ws, cx);
        review.update_in(cx, |r, window, cx| {
            r.set_query_text("", window, cx);
            r.close_find(window, cx);
            // Folders are closed, and comments written, in the tab.
            r.toggle_dir("lib/part1", cx);
            r.set_explicit(DiffSpec::direct("main", "feature~1"), cx);
        });
        cx.run_until_parked();
        let mut now = review.read_with(cx, |r, _| {
            check(r, true);
            reading(r)
        });
        now.cards.retain(|c| matches!(c.0, crate::comments::CardId::Thread(_)));
        let (fresh, cx) = (TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::direct("main", "feature~1")), ..TabSpec::default() }, cx);
        let (split, one_file) = ws.read_with(cx, |w, _| (w.split, w.one_file));
        let (new, cx) = start_again(State { tabs: vec![fresh], split, one_file, ..State::default() }, cx);
        assert_eq!(now, active(&new, cx).read_with(cx, |r, _| reading(r)), "{layout}");
        cx.update(|window, _| window.remove_window());
    });
}

/// It is of the diff on screen, with the comparison that is of. What is kept to open the tab again is
/// the one asked for, which nothing was read in yet.
#[gpui::test]
fn where_the_reader_is_while_another_comparison_comes(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for of in [Selection::All, nth_of(&review, cx, 1)] {
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::merge_base("main", "feature"), cx));
        cx.run_until_parked();
        review.update(cx, |r, cx| r.select(of.clone(), cx));
        cx.run_until_parked();
        scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 60)));
        let was = review.read_with(cx, |r, _| r.look());
        assert!(was.as_ref().is_some_and(|l| l.line().is_some()));
        let held = hold("diff");
        review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature~1"), cx));
        cx.run_until_parked();
        review.read_with(cx, |r, cx| {
            assert_eq!(r.look(), was);
            assert_eq!(r.tab_spec(cx).look, None);
        });
        release(held, cx);
        review.read_with(cx, |r, cx| {
            assert_ne!(r.look(), was);
            assert_eq!(r.tab_spec(cx).look, r.look());
        });
    }
}

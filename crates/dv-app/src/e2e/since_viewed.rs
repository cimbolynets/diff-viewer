//! Only what is new in a file since it was marked viewed, in place of all of its change.

use super::comments::{comment_on, leave, store, tell, threads, write};
use super::*;
use crate::commits_view::Selection;
use crate::selection::SelSide;
use dv_core::comments::Side;
use dv_core::marks::{VIEWED_FILE, View, Viewed};
use dv_core::model::LineKind;

fn text(changed: &[(usize, &str)]) -> String {
    lines(80, |i| changed.iter().find(|c| c.0 == i).map_or(format!("line {i}"), |c| c.1.to_owned()))
}

const VIEWED: &[(usize, &str)] = &[(10, "first"), (40, "second")];
/// One of them edited, the other taken back, and one more.
const NEW: &[(usize, &str)] = &[(10, "first, better"), (70, "third")];

/// `a.ts` changed at 10 and 40, `new.ts` added, `z.ts` changed at 5.
fn repo() -> Fixture {
    Fixture::new(&[
        ("a.ts", text(&[]), text(VIEWED)),
        ("new.ts", String::new(), lines(60, |i| format!("n{i}"))),
        ("z.ts", text(&[]), text(&[(5, "z")])),
    ])
}

fn commit(repo: &Fixture, path: &str, to: &str) {
    write(repo, path, to);
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "more"]);
}

/// The changed lines shown of `path`, each with its sign.
fn shown(r: &Review, path: &str) -> Vec<String> {
    let doc = r.shown.doc.as_ref().unwrap();
    let lines = doc.diff.files[file_index(r, path)].line_range().map(|l| &doc.diff.lines[l as usize]);
    lines
        .filter_map(|l| match l.kind {
            LineKind::Added => Some(format!("+{}", doc.diff.line_text(l))),
            LineKind::Removed => Some(format!("-{}", doc.diff.line_text(l))),
            _ => None,
        })
        .collect()
}

fn mark(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str) -> usize {
    let f = review.read_with(cx, |r, _| file_index(r, path));
    review.update(cx, |r, cx| r.toggle_viewed(f, cx));
    cx.run_until_parked();
    f
}

/// Marks `a.ts` viewed, has it changed, and shows only what is new in it.
fn only_new<'a>(cx: &'a mut TestAppContext, repo: &Fixture) -> (Entity<Workspace>, Entity<Review>, usize, &'a mut VisualTestContext) {
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.ts");
    commit(repo, "a.ts", &text(NEW));
    refresh(&review, cx);
    press(cx, a);
    review.read_with(cx, |r, _| assert_eq!(shown(r, "a.ts"), ["-first", "+first, better", "-second", "+line 40", "-line 70", "+third"]));
    (ws, review, a, cx)
}

/// A commit is opened while it is found out, in a diff that was read before the marks were.
#[gpui::test]
fn what_is_new_is_found_out_after_a_commit(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.ts");
    commit(&repo, "a.ts", &text(NEW));
    drop(review);
    let state = super::comments::quit(&repo, &ws, cx);
    drop(ws);
    let held = hold("news");
    let (ws, cx) = super::comments::start_again(state, cx);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        assert!(r.view(a) == View::Changed && !r.has_since_viewed(a));
        r.select(nth(r, 1), cx);
    });
    cx.run_until_parked();
    held.send(()).unwrap();
    cx.run_until_parked();
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.has_since_viewed(a)));
}

fn bounds(cx: &mut VisualTestContext, name: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

fn press(cx: &mut VisualTestContext, file: usize) {
    click(cx, &format!("since-viewed-{file}"));
}

fn state(r: &Review, path: &str) -> (View, bool, bool) {
    let f = file_index(r, path);
    let doc = r.shown.doc.as_ref().unwrap();
    (r.view(f), doc.is_folded(f), doc.diff.files[f].since_viewed.is_some())
}

const WHOLE: [&str; 4] = ["-line 10", "+first, better", "-line 70", "+third"];
const ALONE: (View, bool, bool) = (View::Changed, false, true);
const ALL: (View, bool, bool) = (View::Changed, false, false);

#[gpui::test]
fn the_button_shows_only_what_is_new_and_all_of_it_again(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.ts");
    let (button, frame) = (format!("since-viewed-{a}"), format!("new-frame-{a}"));
    assert!(bounds(cx, &button).is_none(), "nothing is new");
    commit(&repo, "a.ts", &text(NEW));
    refresh(&review, cx);
    let totals = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| {
            let d = &r.shown.doc.as_ref().unwrap().diff;
            (d.additions(), d.deletions(), r.shown.tree_rows.iter().map(|t| (t.additions, t.deletions)).collect::<Vec<_>>(), r.all_changes_counts())
        })
    };
    let (at, counted, change) = (bounds(cx, &button).unwrap(), totals(cx), review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().changes[a].clone()));
    review.read_with(cx, |r, _| assert_eq!((shown(r, "a.ts"), state(r, "a.ts")), (WHOLE.map(str::to_owned).to_vec(), ALL)));
    assert!(bounds(cx, &frame).is_none());

    click(cx, &button);
    review.read_with(cx, |r, _| {
        assert_eq!(shown(r, "a.ts"), ["-first", "+first, better", "-second", "+line 40", "-line 70", "+third"]);
        assert_eq!(state(r, "a.ts"), ALONE);
        assert_eq!(r.shown.doc.as_ref().unwrap().changes[a], change, "a mark is of all of it");
        assert_eq!(shown(r, "z.ts"), ["-line 5", "+z"]);
    });
    assert_eq!((bounds(cx, &button).unwrap(), totals(cx)), (at, counted), "nothing else moves or counts otherwise");
    let (frame_at, next) = (bounds(cx, &frame).expect("a frame"), bounds(cx, "header-path-1").unwrap());
    assert!(frame_at.contains(&at.center()) && !frame_at.contains(&next.center()), "around that file alone");

    click(cx, &button);
    review.read_with(cx, |r, _| assert_eq!((shown(r, "a.ts"), state(r, "a.ts")), (WHOLE.map(str::to_owned).to_vec(), ALL)));
    assert_eq!((bounds(cx, &button).unwrap(), bounds(cx, &frame)), (at, None));

    // By key; and viewed from there, all of its change is.
    focus_diff(&review, cx);
    review.update(cx, |r, cx| r.go_to_file(a, cx));
    cx.press("alt-v");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALONE));
    cx.press("v");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!((shown(r, "a.ts"), state(r, "a.ts")), (WHOLE.map(str::to_owned).to_vec(), (View::Yes, true, false)));
        assert!(r.shown.since_viewed.is_empty());
    });
    // What comes after that is new.
    commit(&repo, "a.ts", &text(&[NEW, &[(75, "fourth")]].concat()));
    refresh(&review, cx);
    press(cx, a);
    review.read_with(cx, |r, _| assert_eq!(shown(r, "a.ts"), ["-line 75", "+fourth"]));
}

#[gpui::test]
fn the_key_says_why_there_is_nothing_to_show(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let says = |cx: &mut VisualTestContext| {
        cx.press("alt-v");
        cx.run_until_parked();
        review.read_with(cx, |r, _| r.notice.clone().unwrap().to_string())
    };
    review.update(cx, |r, cx| r.go_to_file(0, cx));
    assert_eq!(says(cx), "a.ts is not viewed");
    let a = mark(&review, cx, "a.ts");
    review.update(cx, |r, cx| r.go_to_file(a, cx));
    assert_eq!(says(cx), "Nothing new in a.ts");
    // One marked before what it was could be kept.
    let id = review.read_with(cx, |r, _| r.repository().unwrap());
    cx.update(|_, cx| crate::marks::change_viewed(&id, cx, |v| v.comparisons.values_mut().flat_map(|c| &mut c.files).for_each(|m| m.sides = None)));
    commit(&repo, "a.ts", &text(NEW));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.go_to_file(a, cx));
    assert_eq!(says(cx), "Can't tell what is new in a.ts");
    assert!(bounds(cx, &format!("since-viewed-{a}")).is_none());
}

/// It stays as it is through what the reader does elsewhere, until another comparison is shown.
#[gpui::test]
fn it_stays_while_the_reader_goes_elsewhere(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, review, a, cx) = only_new(cx, &repo);
    let holds = |cx: &mut VisualTestContext, after: &str| review.read_with(cx, |r, _| assert_eq!((state(r, "a.ts"), state(r, "z.ts").2), (ALONE, false), "{after}"));
    for one in [false, true] {
        ws.update(cx, |w, cx| w.set_one_file(one, cx));
        cx.run_until_parked();
        for path in ["z.ts", "a.ts"] {
            review.update(cx, |r, cx| r.go_to_file(file_index(r, path), cx));
            cx.run_until_parked();
            holds(cx, path);
        }
        assert!(bounds(cx, &format!("since-viewed-{a}")).is_some(), "one file: {one}");
    }
    // Pressed there too.
    press(cx, a);
    review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALL));
    press(cx, a);
    holds(cx, "one file");
    ws.update(cx, |w, cx| w.set_one_file(false, cx));
    for to in [nth_of(&review, cx, 0), Selection::All] {
        review.update(cx, |r, cx| r.select(to, cx));
        cx.run_until_parked();
    }
    holds(cx, "a commit and back");
    // A read that comes while a commit is shown is made once all is again.
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    commit(&repo, "z.ts", &text(&[(6, "zz")]));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    holds(cx, "a refresh meanwhile");
    for spec in [DiffSpec::merge_base("main", "feature~1"), DiffSpec::merge_base("main", "feature")] {
        review.update(cx, |r, cx| r.load_doc(spec, cx));
        cx.run_until_parked();
    }
    // Also once it is read again.
    for _ in 0..2 {
        review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALL, "another comparison"));
        review.update(cx, |r, cx| r.refresh_diff(cx));
        cx.run_until_parked();
    }
    assert!(bounds(cx, &format!("since-viewed-{a}")).is_some(), "it can be shown there");
}

/// Updates show in it, on top of what was new before: only V says that something was seen.
#[gpui::test]
fn updates_are_added_to_it(cx: &mut TestAppContext) {
    for uncommitted in [false, true] {
        let repo = repo();
        let (ws, cx) = if uncommitted { open_spec(cx, &repo.path, DiffSpec::working_tree("main", true)) } else { open(cx, &repo.path) };
        let review = active(&ws, cx);
        let put = |cx: &mut VisualTestContext, path: &str, to: &[(usize, &str)]| {
            if uncommitted { write(&repo, path, &text(to)) } else { commit(&repo, path, &text(to)) }
            refresh(&review, cx);
        };
        let a = mark(&review, cx, "a.ts");
        mark(&review, cx, "z.ts");
        put(cx, "a.ts", &[(10, "first"), (40, "second"), (70, "third")]);
        press(cx, a);
        let at = |r: &Review| r.shown.layout.top(row_of(r, "a.ts", 70)) - r.scroll_y();
        let before = review.read_with(cx, |r, _| at(r));
        put(cx, "a.ts", &[(10, "first"), (20, "above"), (40, "second"), (70, "third")]);
        review.read_with(cx, |r, _| {
            assert_eq!(shown(r, "a.ts"), ["-line 20", "+above", "-line 70", "+third"]);
            assert_eq!((state(r, "a.ts"), at(r)), (ALONE, before), "the line read stays where it is");
        });
        // Another file's: it isn't shown alone unless asked for.
        put(cx, "z.ts", &[(5, "z"), (50, "zz")]);
        review.read_with(cx, |r, _| assert_eq!((state(r, "a.ts"), state(r, "z.ts"), shown(r, "z.ts").len()), (ALONE, ALL, 4)));
        // As it was viewed again.
        put(cx, "a.ts", VIEWED);
        review.read_with(cx, |r, _| {
            assert_eq!(state(r, "a.ts"), (View::Yes, true, false));
            assert!(r.shown.since_viewed.is_empty());
        });
    }
}

/// What is on disk as V is pressed isn't what was viewed, if the diff doesn't show it yet.
#[gpui::test]
fn an_update_not_shown_yet_isnt_marked_viewed(cx: &mut TestAppContext) {
    for alone in [false, true] {
        let repo = repo();
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
        let review = active(&ws, cx);
        if alone {
            mark(&review, cx, "a.ts");
        }
        let seen = [VIEWED, &[(70, "third")]].concat();
        write(&repo, "a.ts", &text(&seen));
        refresh(&review, cx);
        let a = review.read_with(cx, |r, _| file_index(r, "a.ts"));
        if alone {
            press(cx, a);
        }
        // Away from the hunks shown.
        write(&repo, "a.ts", &text(&[&seen[..], &[(20, "unseen")]].concat()));
        review.update(cx, |r, cx| r.toggle_viewed(a, cx));
        cx.run_until_parked();
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALL, "alone: {alone}"));
        press(cx, a);
        review.read_with(cx, |r, _| assert_eq!(shown(r, "a.ts"), ["-line 20", "+unseen"], "alone: {alone}"));
    }
}

/// A rebase that changes only the code around what was viewed leaves it viewed, also while the app
/// isn't running.
#[gpui::test]
fn what_only_the_base_changed_stays_viewed(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.ts");
    let change = review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().changes[a].clone());
    let rebase = |changed: &[(usize, &str)]| {
        git(&repo.path, &["checkout", "-q", "main"]);
        commit(&repo, "a.ts", &text(changed));
        git(&repo.path, &["checkout", "-q", "feature"]);
        git(&repo.path, &["rebase", "-q", "main"]);
    };
    rebase(&[(12, "the base's")]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_ne!(r.shown.doc.as_ref().unwrap().changes[a], change);
        assert_eq!(state(r, "a.ts"), (View::Yes, true, false));
    });
    // Started again after another one.
    rebase(&[(12, "the base's"), (38, "and more")]);
    assert!(crate::drafts::flush());
    cx.update(|_, cx| cx.set_global(crate::marks::Marks::default()));
    let spec = || TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec(), None, true, true, window, cx)));
    cx.run_until_parked();
    let again = active(&ws, cx);
    again.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), (View::Yes, true, false)));
    // With a change of the branch's own, that alone is new.
    let now = std::fs::read_to_string(repo.path.join("a.ts")).unwrap();
    commit(&repo, "a.ts", &now.replace("line 60\n", "mine\n"));
    refresh(&again, cx);
    press(cx, a);
    again.read_with(cx, |r, _| assert_eq!(shown(r, "a.ts"), ["-line 60", "+mine"]));
}

/// Each tab shows it or not; what is marked in one is in all.
#[gpui::test]
fn a_mark_made_in_another_tab_ends_it_or_moves_it_on(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, review, a, cx) = only_new(cx, &repo);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, true, window, cx)));
    cx.run_until_parked();
    let other = active(&ws, cx);
    other.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALL));
    let toggle = |cx: &mut VisualTestContext| {
        other.update(cx, |r, cx| r.toggle_viewed(a, cx));
        cx.run_until_parked();
    };
    // Of a change that the first one doesn't have yet.
    commit(&repo, "a.ts", &text(&[NEW, &[(75, "fourth")]].concat()));
    refresh(&other, cx);
    toggle(cx);
    review.read_with(cx, |r, _| {
        assert_eq!(state(r, "a.ts"), (View::Yes, true, false), "it was read again for it, as it is now");
        assert!(r.shown.since_viewed.is_empty());
    });
    toggle(cx);
    review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), (View::No, false, false)));
}

#[gpui::test]
fn a_new_file_shows_what_is_new_with_its_lines_around(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let f = mark(&review, cx, "new.ts");
    commit(&repo, "new.ts", &lines(60, |i| if i == 30 { "changed".into() } else { format!("n{i}") }));
    refresh(&review, cx);
    for split in [false, true] {
        review.update(cx, |r, cx| r.set_split(split, cx));
        cx.run_until_parked();
        press(cx, f);
        let hidden = |r: &Review| [0, 1].map(|gap| r.shown.doc.as_ref().unwrap().hidden_lines(f, gap, Some(60)));
        review.read_with(cx, |r, _| {
            assert_eq!(shown(r, "new.ts"), ["-n30", "+changed"], "split: {split}");
            assert_eq!(hidden(r), [Some(1..=26), Some(34..=60)]);
        });
        review.update(cx, |r, cx| r.expand(f, 0, false, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!(hidden(r)[0], Some(1..=6), "20 more"));
        // They stay as it changes elsewhere, and go with it.
        commit(&repo, "z.ts", &text(&[(5, if split { "y" } else { "x" })]));
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!(hidden(r)[0], Some(1..=6)));
        press(cx, f);
        review.read_with(cx, |r, _| assert_eq!(shown(r, "new.ts").len(), 60));
    }
}

/// A file folded, or a card, opens for what was asked for of it.
#[gpui::test]
fn a_folded_file_and_a_card_open_for_it(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", text(&[]), text(VIEWED)), ("package-lock.json", text(&[]), text(VIEWED))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let files = ["a.ts", "package-lock.json"].map(|p| mark(&review, cx, p));
    for p in ["a.ts", "package-lock.json"] {
        commit(&repo, p, &text(NEW));
    }
    refresh(&review, cx);
    review.update(cx, |r, cx| r.set_all_folded(true, cx));
    cx.run_until_parked();
    for f in files {
        press(cx, f);
        review.read_with(cx, |r, _| {
            let doc = r.shown.doc.as_ref().unwrap();
            assert_eq!(doc.display(f), dv_core::doc::FileDisplay::Lines);
            assert_eq!(doc.diff.files[f].additions, 3);
        });
    }
    // Folded by hand it stays shown alone.
    review.update(cx, |r, cx| r.set_all_folded(true, cx));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), (View::Changed, true, true)));
}

/// Comments are where their lines are, by the numbers they have in the comparison.
#[gpui::test]
fn comments_are_on_the_lines_of_the_comparison(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "a.ts", Side::Old, (70, 70), "on the base's line 70");
    leave(&repo, "a.ts", Side::Old, (30, 30), "on one that isn't shown");
    leave(&repo, "a.ts", Side::New, (10, 10), "on my line 10");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Two lines on top: what was viewed is numbered otherwise than the base.
    let on_top = |changed: &[(usize, &str)]| format!("x\ny\n{}", text(changed));
    commit(&repo, "a.ts", &on_top(VIEWED));
    refresh(&review, cx);
    let a = mark(&review, cx, "a.ts");
    commit(&repo, "a.ts", &on_top(&[(10, "first"), (40, "again"), (70, "third")]));
    refresh(&review, cx);
    press(cx, a);
    let under = |r: &Review, id: u32| {
        let slot = r.comments.slots.iter().find(|s| s.cards.contains(&crate::comments::CardId::Thread(id))).unwrap();
        let doc = r.shown.doc.as_ref().unwrap();
        doc.row_text(&doc.rows[slot.row as usize]).to_owned()
    };
    review.read_with(cx, |r, _| {
        assert_eq!(shown(r, "a.ts"), ["-second", "+again", "-line 70", "+third"]);
        assert_eq!(under(r, 1), "line 70");
        assert!(r.comments.off_lines.contains(&crate::comments::CardId::Thread(2)));
        assert!(!r.comments.off_lines.contains(&crate::comments::CardId::Thread(1)));
    });
    // A line that was viewed and is gone is on neither side; one of the base's is its line 70.
    let row = |r: &Review, says: &str| {
        let doc = r.shown.doc.as_ref().unwrap();
        (0..doc.rows.len()).find(|&i| doc.rows[i].file as usize == a && doc.row_text(&doc.rows[i]) == says).unwrap()
    };
    let (gone, old) = review.read_with(cx, |r, _| {
        assert_eq!(r.plus_lines(row(r, "second"), SelSide::Unified), None);
        assert!(r.name_in(row(r, "second"), SelSide::Unified, 1).is_none());
        (row(r, "second"), r.plus_lines(row(r, "line 70"), SelSide::Unified).unwrap())
    });
    assert_eq!(old, (a, Side::Old, 70, 70));
    scroll_to(&review, cx, |r| r.shown.layout.top(gone) - 200.);
    point_at_row(&review, cx, gone);
    assert!(bounds(cx, &format!("plus-{gone}")).is_none(), "nor can it be commented on");
    point_at_row(&review, cx, gone + 1);
    assert!(bounds(cx, &format!("plus-{}", gone + 1)).is_some());
    comment_on(&review, cx, "a.ts", Side::Old, (70, 70));
    cx.simulate_input("why");
    cx.press("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).pop().unwrap();
    assert_eq!((t.side, t.start, store(&repo).saved(&t).unwrap()), (Side::Old, 70, text(&[])), "on the base's file");
    tell(&ws, cx, &repo);
    review.read_with(cx, |r, _| assert_eq!(under(r, t.id), "line 70"));
}

/// A comment on a line of a file that is another by now is on the file as it was shown.
#[gpui::test]
fn a_comment_there_is_on_the_file_as_it_was_shown(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.ts");
    write(&repo, "a.ts", &text(NEW));
    refresh(&review, cx);
    press(cx, a);
    write(&repo, "a.ts", "gone\n");
    comment_on(&review, cx, "a.ts", Side::New, (70, 70));
    cx.simulate_input("hm");
    cx.press("cmd-enter");
    cx.run_until_parked();
    let t = threads(&repo).pop().unwrap();
    assert_eq!((t.side, t.start, store(&repo).saved(&t).unwrap()), (Side::New, 70, text(NEW)));
}

/// The uncommitted changes, and what changed since the user's comments, have marks of their own.
#[gpui::test]
fn it_is_of_the_part_shown(cx: &mut TestAppContext) {
    let repo = repo();
    write(&repo, "a.ts", &text(&[VIEWED, &[(60, "uncommitted")]].concat()));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    let a = mark(&review, cx, "a.ts");
    write(&repo, "a.ts", &text(&[VIEWED, &[(60, "uncommitted"), (70, "more")]].concat()));
    refresh(&review, cx);
    press(cx, a);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), shown(r, "a.ts"), state(r, "a.ts")), (Selection::Wip, vec!["-line 70".into(), "+more".into()], ALONE)));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALONE));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((state(r, "a.ts"), shown(r, "a.ts").len()), ((View::No, false, false), 8)));
}

/// Pressed while another comparison is on its way, or as a commit is: nothing gets mixed up.
#[gpui::test]
fn pressed_while_something_else_is_read(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, review, a, cx) = only_new(cx, &repo);
    let _ = ws;
    // The whole again, but a commit comes first.
    let refreshing = hold("refresh");
    press(cx, a);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    release(refreshing, cx);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((state(r, "a.ts"), shown(r, "a.ts")), (ALL, WHOLE.map(str::to_owned).to_vec())));
    // Twice before the first is read.
    let refreshing = hold("refresh");
    press(cx, a);
    press(cx, a);
    release(refreshing, cx);
    review.read_with(cx, |r, _| assert_eq!((state(r, "a.ts"), r.shown.since_viewed.len()), (ALL, 0)));
    let loading = hold("diff");
    review.update(cx, |r, cx| r.load_doc(DiffSpec::merge_base("main", "feature~1"), cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.toggle_since_viewed(a, cx));
    release(loading, cx);
    review.read_with(cx, |r, _| assert_eq!((state(r, "a.ts").2, r.shown.since_viewed.len()), (false, 0)));
}

/// What is kept of files goes with their marks, once the app is started again.
#[gpui::test]
fn copies_go_with_their_marks(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for p in ["a.ts", "z.ts"] {
        mark(&review, cx, p);
    }
    assert!(crate::drafts::flush());
    let kept: Viewed = store(&repo).read_own(VIEWED_FILE).unwrap();
    let names: Vec<String> = kept.copies().into_iter().map(str::to_owned).collect();
    let mut texts: Vec<String> = names.iter().map(|n| store(&repo).viewed(n).unwrap()).collect();
    texts.sort();
    assert_eq!(texts, [text(VIEWED), text(&[(5, "z")])]);
    mark(&review, cx, "z.ts");
    assert!(crate::drafts::flush());
    cx.update(|_, cx| cx.set_global(crate::marks::Marks::default()));
    cx.update(|_, cx| review.update(cx, |r, cx| r.want_marks(cx)));
    cx.run_until_parked();
    assert_eq!(names.iter().filter(|n| store(&repo).viewed(n).is_some()).count(), 1);
}

/// The header stays where it is on screen, or pinned at the top.
#[gpui::test]
fn the_header_stays_where_it_is(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[
        ("a.ts", text(&[]), text(&[(5, "z")])),
        ("b.ts", text(&[]), lines(80, |i| format!("b{i}"))),
        ("c.ts", text(&[]), lines(80, |i| format!("c{i}"))),
        ("d.ts", text(&[]), lines(80, |i| format!("d{i}"))),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let b = mark(&review, cx, "b.ts");
    commit(&repo, "b.ts", &lines(80, |i| if i == 40 { "new".into() } else { format!("b{i}") }));
    refresh(&review, cx);
    let at = |r: &Review| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[b] as usize) - r.scroll_y();
    scroll_to(&review, cx, |r| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[b] as usize) - 60.);
    for _ in 0..2 {
        press(cx, b);
        assert_eq!(review.read_with(cx, |r, _| at(r)), 60.);
    }
    // Read far into it.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 60)));
    press(cx, b);
    review.read_with(cx, |r, _| assert_eq!((at(r), r.current_file()), (0., Some(b))));
    // The keys are about it, though what is in the middle of the view is another by now.
    focus_diff(&review, cx);
    for shown in [false, true] {
        cx.press("alt-v");
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!((state(r, "b.ts").2, r.current_file()), (shown, Some(b))));
    }
    cx.press("v");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(state(r, "b.ts"), (View::Yes, true, false)));
}

/// The button is where it was also where the path is cut short for it, whatever the counts beside it.
#[gpui::test]
fn the_button_stays_under_the_pointer_in_a_narrow_header(cx: &mut TestAppContext) {
    let path = "packages/a-rather-long-name/src/features/another-one/a-file-with-a-long-name.ts";
    let many = |own: &str| lines(400, |i| if i % 2 == 0 { format!("{own} {i}") } else { format!("line {i}") });
    // Fewer than all of it, and more.
    for (viewed, now) in [(many("mine"), many("mine").replace("mine 40\n", "new\n")), (text(&[(5, "z")]), many("mine"))] {
        let repo = Fixture::new(&[(path, many("line"), viewed)]);
        let (ws, cx) = open(cx, &repo.path);
        let review = active(&ws, cx);
        let f = mark(&review, cx, path);
        commit(&repo, path, &now);
        refresh(&review, cx);
        for width in [1920., 960., 760.] {
            cx.simulate_resize(gpui::size(px(width), px(900.)));
            cx.run_until_parked();
            let button = format!("since-viewed-{f}");
            let at = bounds(cx, &button).unwrap();
            press(cx, f);
            review.read_with(cx, |r, _| assert!(r.wants_since_viewed(f)));
            assert_eq!(bounds(cx, &button).unwrap(), at, "{width}");
            press(cx, f);
            assert_eq!(bounds(cx, &button).unwrap(), at, "{width}");
        }
    }
}

/// `a.ts` and `z.ts` viewed and changed since, with 12 files between them and one uncommitted.
fn many(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, Entity<Review>, [usize; 2], &mut VisualTestContext) {
    let names: Vec<String> = (0..12).map(|i| format!("m{i:02}.ts")).collect();
    let mut files = vec![("a.ts", text(&[]), text(VIEWED)), ("z.ts", text(&[]), text(VIEWED))];
    files.extend(names.iter().map(|n| (n.as_str(), text(&[]), text(&[(5, "m")]))));
    let repo = Fixture::new(&files);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    let marked = ["a.ts", "z.ts"].map(|p| mark(&review, cx, p));
    commit(&repo, "a.ts", &text(NEW));
    commit(&repo, "z.ts", &text(NEW));
    write(&repo, "m00.ts", &text(&[(5, "m"), (6, "uncommitted")]));
    refresh(&review, cx);
    (repo, ws, review, marked, cx)
}

/// Gone to the uncommitted changes before what was asked for is read: it is of the other diff.
#[gpui::test]
fn what_is_asked_for_isnt_of_another_part(cx: &mut TestAppContext) {
    let (repo, _ws, review, [_, z], cx) = many(cx);
    let refreshing = hold("refresh");
    press_key(&review, cx, z);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    release(refreshing, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), r.shown.doc.as_ref().unwrap().diff.files.len()), (Selection::Wip, 1)));
    write(&repo, "m00.ts", &text(&[(5, "m"), (6, "uncommitted"), (7, "more")]));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(shown(r, "m00.ts").len(), 4));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.wants_since_viewed(z), state(r, "z.ts").2, "the button says what is shown"));
}

/// Nor is a file of the other diff brought into view, or unfolded, for having the same number.
#[gpui::test]
fn what_is_asked_for_moves_nothing_of_another_part(cx: &mut TestAppContext) {
    let (repo, _ws, review, _, cx) = many(cx);
    let first = review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().order[0] as usize);
    assert_eq!(first, 0);
    let refreshing = hold("refresh");
    press_key(&review, cx, first);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.set_all_folded(true, cx));
    write(&repo, "m00.ts", &text(&[(5, "m"), (6, "uncommitted"), (7, "more")]));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((shown(r, "m00.ts").len(), r.shown.doc.as_ref().unwrap().is_folded(0)), (4, true)));
    release(refreshing, cx);
}

/// It is for as long as they are shown.
#[gpui::test]
fn a_part_shown_again_shows_all_of_its_files(cx: &mut TestAppContext) {
    let (repo, _ws, review, _, cx) = many(cx);
    let show = |cx: &mut VisualTestContext, sel: Selection| {
        review.update(cx, |r, cx| r.select(sel, cx));
        cx.run_until_parked();
    };
    show(cx, Selection::Wip);
    mark(&review, cx, "m00.ts");
    write(&repo, "m00.ts", &text(&[(5, "m"), (6, "uncommitted"), (7, "more")]));
    refresh(&review, cx);
    press_key(&review, cx, 0);
    review.read_with(cx, |r, _| assert_eq!(state(r, "m00.ts"), ALONE));
    let commit = nth_of(&review, cx, 0);
    show(cx, commit);
    show(cx, Selection::Wip);
    for _ in 0..2 {
        review.read_with(cx, |r, _| assert_eq!(state(r, "m00.ts"), ALL));
        review.update(cx, |r, cx| r.refresh_diff(cx));
        cx.run_until_parked();
    }
}

/// A press there doesn't lose what is still being read of the whole comparison.
#[gpui::test]
fn a_press_in_the_uncommitted_changes_loses_nothing(cx: &mut TestAppContext) {
    let (repo, _ws, review, [a, _], cx) = many(cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    mark(&review, cx, "m00.ts");
    write(&repo, "m00.ts", &text(&[(5, "m"), (6, "uncommitted"), (7, "more")]));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    let refreshing = hold("refresh");
    press_key(&review, cx, a);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    press_key(&review, cx, 0);
    release(refreshing, cx);
    review.read_with(cx, |r, _| assert_eq!(shown(r, "m00.ts"), ["-line 7", "+more"]));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(state(r, "a.ts").2 && r.wants_since_viewed(a)));
}

/// ⌥V on file `f`.
fn press_key(review: &Entity<Review>, cx: &mut VisualTestContext, f: usize) {
    focus_diff(review, cx);
    review.update(cx, |r, cx| r.go_to_file(f, cx));
    cx.press("alt-v");
    cx.run_until_parked();
}

/// Who went on before it is read stays there, and the keys are about that file.
#[gpui::test]
fn who_went_on_isnt_brought_back(cx: &mut TestAppContext) {
    let (_repo, ws, review, [a, z], cx) = many(cx);
    for one in [false, true] {
        ws.update(cx, |w, cx| w.set_one_file(one, cx));
        cx.run_until_parked();
        for (asked, then) in [(z, "m05.ts"), (a, "m06.ts")] {
            let refreshing = hold("refresh");
            press_key(&review, cx, asked);
            let then = review.read_with(cx, |r, _| file_index(r, then));
            review.update(cx, |r, cx| r.go_to_file(then, cx));
            cx.run_until_parked();
            let at = |r: &Review| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[then] as usize) - r.scroll_y();
            let before = review.read_with(cx, |r, _| at(r));
            release(refreshing, cx);
            review.read_with(cx, |r, _| assert_eq!((r.current_file(), at(r)), (Some(then), before), "one file: {one}"));
        }
    }
}

/// Viewed, or folded, before it is read: it stays so.
#[gpui::test]
fn a_file_viewed_before_it_is_read_stays_folded(cx: &mut TestAppContext) {
    let (repo, _ws, review, [a, _], cx) = many(cx);
    for on in [true, false] {
        if !on {
            commit(&repo, "a.ts", &text(&[NEW, &[(75, "fourth")]].concat()));
            refresh(&review, cx);
            press_key(&review, cx, a);
        }
        let refreshing = hold("refresh");
        press_key(&review, cx, a);
        cx.press("v");
        cx.run_until_parked();
        release(refreshing, cx);
        review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), (View::Yes, true, false), "asked for: {on}"));
    }
}

/// It couldn't be read: the button says what is shown, and nothing changes by itself later.
#[gpui::test]
fn a_failed_read_changes_nothing(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, review, a, cx) = only_new(cx, &repo);
    for on in [true, false] {
        git(&repo.path, &["branch", "-m", "main", "elsewhere"]);
        press(cx, a);
        review.read_with(cx, |r, _| {
            assert!(r.notice.clone().unwrap().starts_with("Not refreshed"));
            assert_eq!((r.wants_since_viewed(a), state(r, "a.ts").2), (on, on));
        });
        git(&repo.path, &["branch", "-m", "elsewhere", "main"]);
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts").2, on));
        press(cx, a);
    }
}

/// Code selected stays selected if it is still shown; else nothing is, not what reads the same.
#[gpui::test]
fn a_selection_doesnt_move_to_other_code(cx: &mut TestAppContext) {
    let fns = |changed: &[usize]| (0..20).map(|i| format!("fn f{i}() {{\n    if ready() {{\n        return {};\n    }}\n}}\n", if changed.contains(&i) { "Some(1)" } else { "None" })).collect::<String>();
    let repo = Fixture::new(&[("a.rs", fns(&[]), fns(&[3, 8]))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.rs");
    commit(&repo, "a.rs", &fns(&[3, 15]));
    refresh(&review, cx);
    for (line, stays) in [(19, false), (79, true)] {
        select_lines(&review, cx, "a.rs", line);
        let selected = |r: &Review| r.selection_text();
        let before = review.read_with(cx, |r, _| selected(r));
        assert!(before.is_some());
        press(cx, a);
        review.read_with(cx, |r, _| assert_eq!(selected(r), before.filter(|_| stays), "line {line}"));
        press(cx, a);
    }
}

/// What a file was is kept once it is shown again, if the app was quit before it could be.
#[gpui::test]
fn what_wasnt_kept_is_kept_later(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.ts");
    let id = review.read_with(cx, |r, _| r.repository().unwrap());
    cx.update(|_, cx| crate::marks::change_viewed(&id, cx, |v| v.comparisons.values_mut().flat_map(|c| &mut c.files).for_each(|m| m.sides = None)));
    commit(&repo, "z.ts", &text(&[(6, "zz")]));
    refresh(&review, cx);
    commit(&repo, "a.ts", &text(NEW));
    refresh(&review, cx);
    press(cx, a);
    review.read_with(cx, |r, _| assert_eq!(state(r, "a.ts"), ALONE));
}

/// Renamed while only what is new is shown, it is still the same file.
#[gpui::test]
fn a_file_renamed_stays_as_it_was_shown(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, review, a, cx) = only_new(cx, &repo);
    git(&repo.path, &["mv", "a.ts", "b.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "move"]);
    for _ in 0..2 {
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!((state(r, "b.ts"), shown(r, "b.ts").len()), (ALONE, 6)));
    }
    press(cx, a);
    review.read_with(cx, |r, _| assert_eq!(state(r, "b.ts"), ALL));
}

fn select_lines(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str, line: u32) {
    use crate::selection::{TextPos, TextSelection};
    review.update(cx, |r, cx| {
        let row = row_of(r, path, line) as u32;
        let end = r.shown.doc.as_ref().unwrap().row_text(&r.shown.doc.as_ref().unwrap().rows[row as usize]).len() as u32;
        r.shown.text_sel = Some(TextSelection::new(r.shown.doc.as_ref().unwrap(), TextPos { row, offset: 0 }, TextPos { row, offset: end }, SelSide::Unified));
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_picture_is_compared_with_the_one_that_was_viewed(cx: &mut TestAppContext) {
    let svg = |w: u32| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"60\">\n  <rect width=\"{w}\" height=\"60\"/>\n</svg>\n");
    let repo = Fixture::new(&[("a.svg", svg(100), svg(200))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = mark(&review, cx, "a.svg");
    commit(&repo, "a.svg", &svg(300));
    refresh(&review, cx);
    press(cx, a);
    review.update(cx, |r, cx| r.toggle_preview(a, cx));
    cx.run_until_parked();
    // An SVG is drawn twice as large as it is.
    review.read_with(cx, |r, _| assert_eq!(r.shown.previews.read[&a].drawn_widths(), [Some(400), Some(600)]));
}

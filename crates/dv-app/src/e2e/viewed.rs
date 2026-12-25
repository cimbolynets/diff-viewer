//! Files marked viewed: with V or the box in their header, kept for the comparison shown, folded
//! while they are.

use super::*;
use crate::commits_view::Selection;
use dv_core::Repo;
use dv_core::comments::Store;
use dv_core::marks::{VIEWED_FILE, View, Viewed};

/// `a.ts`, `b.ts` and `c.ts`, a line of each changed on the branch, each in a commit of its own.
fn repo() -> Fixture {
    let file = |name: &str, changed: bool| lines(30, |i| if i == 10 && changed { format!("{name} changed") } else { format!("{name}{i}") });
    let repo = Fixture::new(&[("src/a.ts", file("a", false), file("a", true))]);
    for name in ["b", "c"] {
        let path = repo.path.join(format!("src/{name}.ts"));
        std::fs::write(&path, file(name, false)).unwrap();
        git(&repo.path, &["checkout", "-q", "main"]);
        git(&repo.path, &["add", "-A"]);
        git(&repo.path, &["commit", "-q", "-m", name]);
        git(&repo.path, &["checkout", "-q", "feature"]);
        git(&repo.path, &["merge", "-q", "main", "-m", "merge"]);
        std::fs::write(&path, file(name, true)).unwrap();
        git(&repo.path, &["commit", "-q", "-am", &format!("change {name}")]);
    }
    repo
}

fn views(r: &Review) -> Vec<View> {
    (0..r.shown.doc.as_ref().unwrap().diff.files.len()).map(|f| r.view(f)).collect()
}

fn folded(r: &Review, path: &str) -> bool {
    r.shown.doc.as_ref().unwrap().is_folded(file_index(r, path))
}

/// The marks on disk, once written.
fn kept(repo: &Fixture) -> Viewed {
    assert!(crate::drafts::flush());
    Store::open(&repo.path.join(".git/dv-state"), &Repo::new(&repo.path)).unwrap().read_own(VIEWED_FILE).unwrap()
}

#[gpui::test]
fn v_marks_the_current_file_viewed_and_its_box_unmarks_it(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let a = review.read_with(cx, |r, _| file_index(r, "src/a.ts"));
    review.read_with(cx, |r, _| assert_eq!((r.current_file(), r.viewed_shown()), (Some(a), Some(0))));
    cx.simulate_keystrokes("v");
    review.read_with(cx, |r, _| {
        assert_eq!(views(r), [View::Yes, View::No, View::No]);
        assert!(folded(r, "src/a.ts"));
        assert_eq!(r.viewed_shown(), Some(1));
        assert_eq!(r.current_file(), Some(a), "it stays the current file");
    });
    assert!(cx.debug_bounds("totals-viewed").is_some());
    let key = review.read_with(cx, |r, _| r.viewed_key()).unwrap();
    assert_eq!(key, "main...feature");
    assert_eq!(kept(&repo).comparisons[&key].files.len(), 1);

    // Once more, V only says which file it was about.
    cx.simulate_keystrokes("v");
    review.read_with(cx, |r, _| {
        assert_eq!(views(r), [View::Yes, View::No, View::No]);
        assert_eq!(r.notice.as_deref(), Some("a.ts is already viewed"));
    });
    click(cx, &format!("viewed-{a}"));
    review.read_with(cx, |r, _| {
        assert_eq!(views(r), [View::No; 3]);
        assert!(!folded(r, "src/a.ts"));
    });
    assert!(kept(&repo).comparisons.is_empty(), "nothing is left marked");
}

/// Marks of a comparison with what is checked out are of the commits it was: another checkout
/// has none of them.
#[gpui::test]
fn marks_with_head_are_of_the_commit_it_was(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["checkout", "-q", "--detach"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "HEAD"));
    let review = active(&ws, cx);
    let head = dv_core::repo::resolve(&Repo::new(&repo.path), "HEAD").unwrap().unwrap();
    assert_eq!(review.read_with(cx, |r, _| r.viewed_key()), Some(format!("main...{head}")));
}

/// What can't be read of them (of another version, say) is begun again, and kept from the next
/// mark on.
#[gpui::test]
fn marks_that_cant_be_read_are_begun_again(cx: &mut TestAppContext) {
    let repo = repo();
    let store = Store::open(&repo.path.join(".git/dv-state"), &Repo::new(&repo.path)).unwrap();
    for name in [VIEWED_FILE, dv_core::marks::SEEN_FILE] {
        store.write_own(name, &"of another version").unwrap();
    }
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("v");
    review.read_with(cx, |r, _| assert_eq!(views(r), [View::Yes, View::No, View::No]));
    assert_eq!(kept(&repo).comparisons["main...feature"].files.len(), 1);
}

/// Marked while another comparison loads, a file is of the commit still shown.
#[gpui::test]
fn a_file_marked_while_another_comparison_loads_is_of_what_is_shown(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let commit = review.read_with(cx, |r, _| {
        let crate::commits_view::CommitsState::Ready(c) = &r.commits else { panic!("no commits") };
        c.list.iter().position(|c| c.subject == "change b").unwrap()
    });
    review.update(cx, |r, cx| r.select(nth(r, commit), cx));
    cx.run_until_parked();
    let key = review.read_with(cx, |r, _| r.viewed_key()).unwrap();
    let held = hold("diff");
    review.update(cx, |r, cx| {
        r.load_doc(DiffSpec::direct("main", "main"), cx);
        r.toggle_viewed(0, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(views(r), [View::Yes]));
    release(held, cx);
    assert_eq!(kept(&repo).comparisons.keys().collect::<Vec<_>>(), [&key]);
}

/// Until the marks are read, no file can be marked: none would be kept.
#[gpui::test]
fn files_can_be_marked_once_the_marks_are_read(cx: &mut TestAppContext) {
    let repo = repo();
    let held = hold("marks");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert_eq!(r.viewed_shown(), None));
    assert!(cx.debug_bounds("viewed-0").is_none());
    release(held, cx);
    review.read_with(cx, |r, _| assert_eq!(r.viewed_shown(), Some(0)));
    assert!(cx.debug_bounds("viewed-0").is_some());
}

/// A file changed since it was viewed unfolds as the diff is read again where it is: the code
/// read stays where it is on screen.
#[gpui::test]
fn a_viewed_file_that_changes_unfolds_where_it_is(cx: &mut TestAppContext) {
    let tall = |name: &str, changed: bool| lines(120, |i| if changed { format!("{name} changed {i}") } else { format!("{name}{i}") });
    let repo = Fixture::new(&[("a.ts", tall("a", false), tall("a", true)), ("b.ts", tall("b", false), tall("b", true))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = review.read_with(cx, |r, _| file_index(r, "a.ts"));
    review.update(cx, |r, cx| r.toggle_viewed(a, cx));
    cx.run_until_parked();
    let line_y = |r: &Review| r.shown.layout.top(row_of(r, "b.ts", 60)) - r.scroll_y();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 60)) - r.head_h() - 100.);
    let before = review.read_with(cx, |r, _| line_y(r));
    std::fs::write(repo.path.join("a.ts"), tall("a again", true)).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "a again"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.view(a), View::Changed);
        assert!(!folded(r, "a.ts"));
        assert!((line_y(r) - before).abs() < 0.5, "b.ts's line stays where it was: {} then {}", before, line_y(r));
    });
}

/// A viewed file nothing changes stays viewed and folded, nothing more said of it: neither a
/// commit to another file nor a rebase that moves its change unmarks it.
#[gpui::test]
fn a_viewed_file_nothing_changes_stays_viewed_and_folded(cx: &mut TestAppContext) {
    let file = |name: &str, changed: bool| lines(30, |i| if i == 10 && changed { format!("{name} changed") } else { format!("{name}{i}") });
    let repo = Fixture::new(&[("a.ts", file("a", false), file("a", true)), ("b.ts", file("b", false), file("b", true))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let a = review.read_with(cx, |r, _| file_index(r, "a.ts"));
    click(cx, &format!("viewed-{a}"));
    let still = |cx: &mut VisualTestContext, after: &str| {
        review.read_with(cx, |r, _| {
            assert_eq!((r.view(a), r.viewed_shown()), (View::Yes, Some(1)), "{after}");
            assert!(folded(r, "a.ts"), "{after}");
        })
    };
    still(cx, "marked");
    std::fs::write(repo.path.join("b.ts"), file("b again", true)).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "b again"]);
    refresh(&review, cx);
    still(cx, "a commit to another file");
    // Rebased onto a base with a line more above its change.
    git(&repo.path, &["checkout", "-q", "main"]);
    std::fs::write(repo.path.join("a.ts"), format!("top\n{}", file("a", false))).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "top"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["rebase", "-q", "main"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        let d = &r.shown.doc.as_ref().unwrap().diff;
        let changed = d.lines.iter().find(|l| d.line_text(l) == "a changed").unwrap();
        assert_eq!(changed.new_no, 11, "the change has moved");
    });
    still(cx, "a rebase");
}

/// The uncommitted changes are one comparison, in a tab of their own or a commits list's row.
#[gpui::test]
fn the_uncommitted_changes_have_one_set_of_marks(cx: &mut TestAppContext) {
    let repo = repo();
    std::fs::write(repo.path.join("src/a.ts"), "uncommitted\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let alone = active(&ws, cx).read_with(cx, |r, _| r.viewed_key()).unwrap();
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::working_tree("main", false)), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, true, window, cx)));
    cx.run_until_parked();
    let branch = active(&ws, cx);
    branch.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    assert_eq!(branch.read_with(cx, |r, _| r.viewed_key()), Some(alone));
}

#[gpui::test]
fn shift_v_goes_to_the_next_file_not_viewed(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let current = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.doc.as_ref().unwrap().diff.files[r.current_file().unwrap()].path().to_owned());
    cx.simulate_keystrokes("v shift-v");
    assert_eq!(current(cx), "src/b.ts");
    // Past the last, from the first.
    cx.simulate_keystrokes("shift-v shift-v");
    assert_eq!(current(cx), "src/b.ts");
    cx.simulate_keystrokes("v shift-v v shift-v");
    review.read_with(cx, |r, _| assert_eq!(views(r), [View::Yes; 3]));
    assert_eq!(current(cx), "src/c.ts", "none left to go to");
}

#[gpui::test]
fn a_mark_is_kept_for_the_files_change_in_its_comparison(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let b = review.read_with(cx, |r, _| file_index(r, "src/b.ts"));
    click(cx, &format!("viewed-{b}"));
    review.read_with(cx, |r, _| assert_eq!(views(r), [View::No, View::Yes, View::No]));

    // Read again, as at the next start: viewed and folded at once.
    assert!(crate::drafts::flush());
    cx.update(|_, cx| cx.set_global(crate::marks::Marks::default()));
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, true, window, cx)));
    cx.run_until_parked();
    let again = active(&ws, cx);
    assert_ne!(again, review);
    again.read_with(cx, |r, _| {
        assert_eq!(views(r), [View::No, View::Yes, View::No]);
        assert!(folded(r, "src/b.ts"));
    });

    // Not in the commit that changed it: that is another comparison.
    let commit = again.read_with(cx, |r, _| {
        let crate::commits_view::CommitsState::Ready(c) = &r.commits else { panic!("no commits") };
        c.list.iter().position(|c| c.subject == "change b").unwrap()
    });
    again.update(cx, |r, cx| r.select(nth(r, commit), cx));
    cx.run_until_parked();
    again.read_with(cx, |r, _| {
        assert_eq!(r.shown.doc.as_ref().unwrap().diff.files[0].path(), "src/b.ts");
        assert_eq!(r.viewed_key().unwrap()[..7], *"commit ");
        assert_eq!(views(r), [View::No]);
    });
    again.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    again.read_with(cx, |r, _| assert_eq!(views(r), [View::No, View::Yes, View::No]));

    // Changed since: unfolded, and said so.
    std::fs::write(repo.path.join("src/b.ts"), lines(30, |i| format!("b{i} again"))).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "b again"]);
    refresh(&again, cx);
    again.read_with(cx, |r, _| {
        assert_eq!(views(r), [View::No, View::Changed, View::No]);
        assert!(!folded(r, "src/b.ts"));
        assert_eq!(r.viewed_shown(), Some(0));
    });
    // Marked again, of its change now.
    click(cx, &format!("viewed-{b}"));
    again.read_with(cx, |r, _| assert_eq!(views(r), [View::No, View::Yes, View::No]));
    review.read_with(cx, |r, _| assert_eq!(r.view(b), View::Changed, "the first tab still shows the change before"));
}

/// What a layout change leaves on screen stays the current file: V marks the one gone to, not the
/// one that is in the middle of the view now.
#[gpui::test]
fn the_file_gone_to_stays_the_current_one_in_another_layout(cx: &mut TestAppContext) {
    let long = |i: usize, w: &str| lines(12, |l| format!("const {w}{i}_{l} = [{}];", "'words of it', ".repeat(8)));
    let files: Vec<(String, String, String)> = (10..40).map(|i| (format!("src/f{i}.ts"), long(i, "a"), long(i, "a").replace(&format!("a{i}_6 "), "other "))).collect();
    let files: Vec<(&str, String, String)> = files.iter().map(|(p, a, b)| (p.as_str(), a.clone(), b.clone())).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_resize(gpui::size(px(1300.), px(1000.)));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    focus_diff(&review, cx);
    for keys in ["s", "alt-z", "cmd-b", "cmd-="] {
        for to in ["src/f12.ts", "src/f25.ts", "src/f38.ts"] {
            review.update(cx, |r, cx| r.go_to_file(file_index(r, to), cx));
            cx.run_until_parked();
            for way in ["there", "and back"] {
                cx.simulate_keystrokes(if keys == "cmd-=" && way == "and back" { "cmd--" } else { keys });
                cx.run_until_parked();
                review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, to)), "{keys} {way}, at {to}"));
            }
        }
    }
    // Scrolled on, it is whichever is read.
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "src/f12.ts"), cx));
    cx.simulate_keystrokes("s");
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/f20.ts", 6)) - 300.);
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/f20.ts"))));
}

/// Nothing left to view isn't a failure, and what the filter hides is told: it wasn't seen.
#[gpui::test]
fn the_files_the_filter_hides_are_told_once_all_others_are_viewed(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let mark = |cx: &mut VisualTestContext, path: &str| {
        review.update(cx, |r, cx| r.toggle_viewed(file_index(r, path), cx));
        cx.run_until_parked();
    };
    mark(cx, "src/a.ts");
    mark(cx, "src/b.ts");
    review.update_in(cx, |r, window, cx| r.set_filter_for_script("!c.ts", window, cx));
    cx.run_until_parked();
    focus_diff(&review, cx);
    cx.simulate_keystrokes("shift-v");
    review.read_with(cx, |r, _| assert_eq!((r.notice.as_deref(), r.notice_done), (Some("All files viewed · 1 hidden"), true)));
    review.update_in(cx, |r, window, cx| r.set_filter_for_script("", window, cx));
    cx.run_until_parked();
    mark(cx, "src/c.ts");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("shift-v");
    review.read_with(cx, |r, _| assert_eq!((r.notice.as_deref(), r.notice_done), (Some("All files viewed"), true)));
}

/// The file gone to that another layout, or another width, takes off the screen isn't the current
/// one any more: V marks one that is in view.
#[gpui::test]
fn a_file_the_layout_takes_out_of_view_isnt_marked(cx: &mut TestAppContext) {
    let changed = |name: &str| (lines(49, |i| format!("{name}{i}")), lines(49, |i| format!("{name} is another {i}")));
    let (a, b, c) = (changed("a"), changed("b"), changed("c"));
    let repo = Fixture::new(&[("a.ts", a.0, a.1), ("b.ts", b.0, b.1), ("c.ts", c.0, c.1), ("z.ts", "one\n".into(), "two\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_split(true, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "z.ts"), cx));
    focus_diff(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "z.ts"))));
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert!(!on_screen(r, row_of(r, "z.ts", 1)), "out of view");
        assert_eq!(r.current_file(), Some(file_index(r, "c.ts")));
    });
    cx.simulate_keystrokes("v");
    review.read_with(cx, |r, _| assert_eq!(views(r), [View::No, View::No, View::Yes, View::No]));
}

/// A folder's files are marked from its menu, as many as the tree has: not those the filter hides.
#[gpui::test]
fn a_folder_is_marked_from_its_menu(cx: &mut TestAppContext) {
    let text = |name: &str, changed: bool| lines(30, |i| if i == 10 && changed { format!("{name} changed") } else { format!("{name}{i}") });
    let repo = Fixture::new(&["lib/z.ts", "src/app/a.ts", "src/app/deep/b.ts", "src/app/skip.css", "src/application.ts"].map(|p| (p, text(p, false), text(p, true))));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update_in(cx, |r, window, cx| r.set_filter_for_script("!*.css", window, cx));
    cx.run_until_parked();
    // The folder's row, by its path, and those faded as viewed.
    let row = |cx: &mut VisualTestContext, dir: &str| {
        let ix = review.read_with(cx, |r, _| r.shown.tree_rows.iter().position(|t| matches!(&t.kind, dv_core::tree::TreeRowKind::Dir { path, .. } if path == dir)).unwrap());
        format!("tree-row-{ix}")
    };
    let viewed = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| {
            let files = &r.shown.doc.as_ref().unwrap().diff.files;
            let marked: Vec<String> = (0..files.len()).filter(|&f| r.view(f) == View::Yes).map(|f| files[f].path().to_owned()).collect();
            let rows: Vec<String> = r.shown.tree_rows.iter().filter(|t| matches!(t.kind, dv_core::tree::TreeRowKind::Dir { .. }) && r.row_viewed(t)).map(|t| t.label.clone()).collect();
            (marked.join(" "), rows.join(" "))
        })
    };
    let app = row(cx, "src/app");
    super::explorer::pick(cx, &app, 1);
    assert_eq!(viewed(cx), ("src/app/a.ts src/app/deep/b.ts".into(), "app".into()));
    review.read_with(cx, |r, _| assert!(folded(r, "src/app/a.ts") && folded(r, "src/app/deep/b.ts") && !folded(r, "src/application.ts")));
    // With one of them left, the rest is marked; with none, they aren't any more.
    review.update(cx, |r, cx| r.toggle_viewed(file_index(r, "src/app/a.ts"), cx));
    cx.run_until_parked();
    assert_eq!(viewed(cx), ("src/app/deep/b.ts".into(), "deep".into()));
    for (n, now) in [(0, "src/app/a.ts src/app/deep/b.ts"), (1, "")] {
        let app = row(cx, "src/app");
        super::explorer::pick(cx, &app, 1);
        assert_eq!(viewed(cx).0, now, "time {n}");
    }
    // So is a file, after opening it whole.
    let lib = review.read_with(cx, |r, _| r.shown.tree_rows.iter().position(|t| t.label == "z.ts").unwrap());
    for now in ["lib/z.ts", ""] {
        if now.is_empty() {
            review.update(cx, |r, cx| r.toggle_dir("lib", cx));
            cx.run_until_parked();
        }
        super::explorer::pick(cx, &format!("tree-row-{lib}"), 2);
        assert_eq!(viewed(cx).0, now);
    }
    // Collapsed, it does the same.
    review.update(cx, |r, cx| r.toggle_dir("src/app", cx));
    cx.run_until_parked();
    let app = row(cx, "src/app");
    super::explorer::pick(cx, &app, 1);
    assert_eq!(viewed(cx), ("src/app/a.ts src/app/deep/b.ts".into(), "app".into()));
}

/// The tree's rows: a folder's label ends with `/`, or with `…` if it is closed; the one marked as
/// what is read is in brackets.
fn tree(r: &Review) -> String {
    let at = |r: &Review| r.current_file().and_then(|file| r.tree_row_at(r.shown.doc.as_ref()?.order.iter().position(|&f| f as usize == file)?));
    let row = |(ix, t): (usize, &dv_core::tree::TreeRow)| {
        let end = match t.kind {
            dv_core::tree::TreeRowKind::Dir { open: true, .. } => "/",
            dv_core::tree::TreeRowKind::Dir { .. } => "…",
            _ => "",
        };
        let label = format!("{}{end}", t.label);
        if at(r) == Some(ix) { format!("[{label}]") } else { label }
    };
    r.shown.tree_rows.iter().enumerate().map(row).collect::<Vec<_>>().join(" ")
}

/// A folder whose files are all viewed is closed, until it is opened, or one isn't viewed any more.
#[gpui::test]
fn a_folder_all_viewed_is_closed(cx: &mut TestAppContext) {
    let text = |name: &str, changed: bool| lines(30, |i| if i == 10 && changed { format!("{name} changed") } else { format!("{name}{i}") });
    let repo = Fixture::new(&["a/one.ts", "a/two.ts", "b/deep/three.ts", "b/four.ts", "five.ts"].map(|p| (p, text(p, false), text(p, true))));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| tree(r));
    let mark = |cx: &mut VisualTestContext, files: &[&str], viewed: bool| {
        review.update(cx, |r, cx| {
            let files: Vec<usize> = files.iter().map(|p| file_index(r, p)).collect();
            r.mark_viewed(&files, viewed, cx);
        });
        cx.run_until_parked();
    };
    let toggle = |cx: &mut VisualTestContext, dir: &str| {
        review.update(cx, |r, cx| r.toggle_dir(dir, cx));
        cx.run_until_parked();
    };
    assert_eq!(shown(cx), "a/ [one.ts] two.ts b/ deep/ three.ts four.ts five.ts");
    cx.simulate_keystrokes("v");
    assert_eq!(shown(cx), "a/ [one.ts] two.ts b/ deep/ three.ts four.ts five.ts");
    mark(cx, &["a/two.ts"], true);
    assert_eq!(shown(cx), "[a…] b/ deep/ three.ts four.ts five.ts", "what is read is in it");
    // Opened by hand, it stays so, also when all is read again.
    toggle(cx, "a");
    assert_eq!(shown(cx), "a/ [one.ts] two.ts b/ deep/ three.ts four.ts five.ts");
    git(&repo.path, &["checkout", "-q", "feature"]);
    std::fs::write(repo.path.join("five.ts"), "other\n").unwrap();
    git(&repo.path, &["commit", "-q", "-am", "other"]);
    refresh(&review, cx);
    assert_eq!(shown(cx), "a/ [one.ts] two.ts b/ deep/ three.ts four.ts five.ts");
    // Closed by hand, and once more when all of it is viewed again.
    toggle(cx, "a");
    assert_eq!(shown(cx), "[a…] b/ deep/ three.ts four.ts five.ts");
    toggle(cx, "a");
    mark(cx, &["a/two.ts"], false);
    mark(cx, &["a/two.ts"], true);
    assert_eq!(shown(cx), "[a…] b/ deep/ three.ts four.ts five.ts");
    // One in another: each is closed when its own are viewed.
    mark(cx, &["b/deep/three.ts"], true);
    assert_eq!(shown(cx), "[a…] b/ deep… four.ts five.ts");
    mark(cx, &["b/four.ts"], true);
    assert_eq!(shown(cx), "[a…] b… five.ts");
    toggle(cx, "b");
    assert_eq!(shown(cx), "[a…] b/ deep… four.ts five.ts");
    // One closed by hand stays closed, whatever is viewed.
    review.update(cx, |r, cx| r.set_all_dirs_collapsed(false, cx));
    assert_eq!(shown(cx), "a/ [one.ts] two.ts b/ deep/ three.ts four.ts five.ts");
    review.update(cx, |r, cx| r.set_all_dirs_collapsed(true, cx));
    mark(cx, &["b/four.ts"], false);
    assert_eq!(shown(cx), "[a…] b… five.ts");
    review.update(cx, |r, cx| r.set_all_dirs_collapsed(false, cx));
    mark(cx, &["a/one.ts"], false);
    mark(cx, &["a/one.ts"], true);
    assert_eq!(shown(cx), "[a…] b/ deep/ three.ts four.ts five.ts");
    // What a filter leaves out doesn't count, and what it looks for is shown.
    for (filter, there) in [("!four", "[a…] b/deep/ three.ts five.ts"), ("one", "a/ [one.ts]"), ("", "[a…] b/ deep/ three.ts four.ts five.ts")] {
        review.update_in(cx, |r, window, cx| r.set_filter_for_script(filter, window, cx));
        cx.run_until_parked();
        assert_eq!(shown(cx), there, "{filter:?}");
    }
    // With one that came since, or changed, there is something to look at in it.
    std::fs::write(repo.path.join("a/new.ts"), "new\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "new"]);
    refresh(&review, cx);
    assert_eq!(shown(cx), "a/ new.ts [one.ts] two.ts b/ deep/ three.ts four.ts five.ts");
    // A commit has marks of its own; the file gone to before it is the one that is read after it.
    for (sel, there) in [(nth_of(&review, cx, 0), "a/ [one.ts] two.ts b/ deep/ three.ts four.ts five.ts"), (Selection::All, "a/ new.ts [one.ts] two.ts b/ deep/ three.ts four.ts five.ts")] {
        review.update(cx, |r, cx| r.select(sel, cx));
        cx.run_until_parked();
        assert_eq!(shown(cx), there);
    }
}

/// Started again, the app has the folders of the tree as they were: those closed by hand, and those
/// all viewed that were opened. They are saved as that is done, and kept by a tab that isn't shown.
#[gpui::test]
fn the_folders_are_as_they_were_when_the_app_is_started_again(cx: &mut TestAppContext) {
    use super::comments::{quit, start_again};
    let text = |name: &str, changed: bool| lines(30, |i| if i == 10 && changed { format!("{name} changed") } else { format!("{name}{i}") });
    let repo = Fixture::new(&["a/one.ts", "a/two.ts", "b/deep/three.ts", "b/four.ts", "c/five.ts"].map(|p| (p, text(p, false), text(p, true))));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.mark_viewed(&["a/one.ts", "a/two.ts", "c/five.ts"].map(|p| file_index(r, p)), true, cx));
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| tree(r)), "[a…] b/ deep/ three.ts four.ts c…");
    for dir in ["a", "b/deep"] {
        review.update(cx, |r, cx| r.toggle_dir(dir, cx));
        cx.run_until_parked();
    }
    let there = "a/ [one.ts] two.ts b/ deep… four.ts c…";
    assert_eq!(review.read_with(cx, |r, _| tree(r)), there);
    let saved = crate::persist::State::load(&repo.path.join(".git/dv-state/workspace.json")).tabs[0].folders.clone();
    assert_eq!((saved.closed.len(), saved.opened["main...feature"].len()), (1, 1), "also if the app doesn't quit as it should");

    let mut state = quit(&repo, &ws, cx);
    assert_eq!(state.tabs[0].folders, saved);
    // Behind another tab, which has its own.
    state.tabs.push(crate::persist::TabSpec { folders: Default::default(), ..state.tabs[0].clone() });
    state.active = 1;
    drop((review, ws));
    let (ws, cx) = start_again(state, cx);
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| tree(r)), "[a…] b/ deep/ three.ts four.ts c…");
    let mut state = quit(&repo, &ws, cx);
    assert_eq!(state.tabs[0].folders, saved, "never shown");
    state.active = 0;
    drop(ws);
    let (ws, cx) = start_again(state, cx);
    let review = active(&ws, cx);
    assert_eq!(review.read_with(cx, |r, _| tree(r)), there);

    // Unmarked, a folder isn't one that was opened though all in it is viewed.
    review.update(cx, |r, cx| r.clear_viewed(cx));
    cx.run_until_parked();
    let state = ws.read_with(cx, |w, cx| w.state(cx));
    assert_eq!((state.tabs[0].folders.closed.clone(), state.tabs[0].folders.opened.len()), (saved.closed, 0));
    // One with nothing to tell says nothing.
    review.update(cx, |r, cx| r.set_all_dirs_collapsed(false, cx));
    cx.run_until_parked();
    let saved = std::fs::read_to_string(repo.path.join(".git/dv-state/workspace.json")).unwrap();
    assert!(!saved.contains(r#""folders":"#), "{saved}");
}

/// What is looked for is shown, in a folder closed by hand too; which is closed again after.
#[gpui::test]
fn a_path_looked_for_is_shown_in_a_closed_folder(cx: &mut TestAppContext) {
    let repo = Fixture::new(&["a/one.ts", "a/two.ts", "b/three.ts"].map(|p| (p, String::new(), format!("{p}\n"))));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| tree(r));
    let filter = |cx: &mut VisualTestContext, text: &str| {
        review.update_in(cx, |r, window, cx| r.set_filter_for_script(text, window, cx));
        cx.run_until_parked();
    };
    review.update(cx, |r, cx| r.set_all_dirs_collapsed(true, cx));
    assert_eq!(shown(cx), "[a…] b…");
    filter(cx, "one");
    assert_eq!(shown(cx), "a/ [one.ts]");
    // Closed while it is looked for, it is until something else is.
    review.update(cx, |r, cx| r.toggle_dir("a", cx));
    assert_eq!(shown(cx), "[a…]");
    review.update(cx, |r, cx| r.toggle_dir("a", cx));
    assert_eq!(shown(cx), "a/ [one.ts]");
    review.update(cx, |r, cx| r.set_all_dirs_collapsed(true, cx));
    assert_eq!(shown(cx), "[a…]");
    filter(cx, "t");
    assert_eq!(shown(cx), "a/ [one.ts] two.ts b/ three.ts");
    filter(cx, "");
    assert_eq!(shown(cx), "[a…] b…");
    filter(cx, "!two");
    assert_eq!(shown(cx), "[a…] b…");
}

/// A folder that closes is where its files were, and the rest of the tree stays where it is.
#[gpui::test]
fn the_tree_stays_in_place_as_folders_of_it_close(cx: &mut TestAppContext) {
    let files: Vec<(String, String, String)> = (10..90).map(|i| (format!("src/part{}/f{i}.ts", i / 10), String::new(), format!("{i}\n"))).collect();
    let repo = Fixture::new(&files.iter().map(|(p, a, b)| (p.as_str(), a.clone(), b.clone())).collect::<Vec<_>>());
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Where a row is in the panel, by its label.
    let at = |r: &Review, label: &str| r.shown.tree_rows.iter().position(|t| t.label == label).map(|ix| r.shown.tree_layout.top(ix) + f32::from(r.list_scroll().offset().y));
    let mark = |cx: &mut VisualTestContext, dir: &str, viewed: bool| {
        review.update(cx, |r, cx| r.mark_viewed(&r.files_in(dir), viewed, cx));
        cx.run_until_parked();
    };
    let h = review.read_with(cx, |r, _| r.shown.tree_layout.height(0));
    review.update(cx, |r, cx| {
        let row = r.shown.tree_rows.iter().position(|t| t.label == "f55.ts").unwrap();
        r.list_scroll().set_offset(gpui::point(px(0.), px(-r.shown.tree_layout.top(row) + 2. * h)));
        cx.notify();
    });
    cx.run_until_parked();
    let was = review.read_with(cx, |r, _| (at(r, "f55.ts"), at(r, "f60.ts")));
    assert_eq!(was.0, Some(2. * h), "under its folders");
    // Over it, and under it.
    for (dir, viewed) in [("src/part2", true), ("src/part7", true), ("src/part2", false)] {
        mark(cx, dir, viewed);
        assert_eq!(review.read_with(cx, |r, _| (at(r, "f55.ts"), at(r, "f60.ts"))), was, "{dir}");
    }
    // While another list is in its place, too.
    for viewed in [true, false] {
        for panel in [crate::commits_view::Panel::Comments, crate::commits_view::Panel::Files] {
            review.update(cx, |r, cx| r.set_panel(panel, cx));
            cx.run_until_parked();
            if panel != crate::commits_view::Panel::Files {
                mark(cx, "src/part2", viewed);
            }
        }
        assert_eq!(review.read_with(cx, |r, _| (at(r, "f55.ts"), at(r, "f60.ts"))), was, "{viewed}");
    }
    mark(cx, "src/part7", false);
    mark(cx, "src/part5", true);
    assert_eq!(review.read_with(cx, |r, _| at(r, "part5")), Some(2. * h));
}

/// What is read stays where it is as files over it fold.
#[gpui::test]
fn marking_a_folder_keeps_what_is_read_in_place(cx: &mut TestAppContext) {
    let text = |name: &str, changed: bool| lines(60, |i| if i % 7 == 0 && changed { format!("{name} changed {i}") } else { format!("{name}{i}") });
    let repo = Fixture::new(&["a/one.ts", "a/two.ts", "b/three.ts"].map(|p| (p, text(p, false), text(p, true))));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let place = |r: &Review| r.shown.layout.top(row_of(r, "b/three.ts", 35)) - r.scroll_y();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b/three.ts", 35)) - 200.);
    let was = review.read_with(cx, |r, _| place(r));
    review.update(cx, |r, cx| r.mark_viewed(&r.files_in("a"), true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert!(folded(r, "a/one.ts") && folded(r, "a/two.ts"));
        assert_eq!(place(r), was);
    });
}

/// The same changes in another repository are others, though it is in the place of this one.
#[gpui::test]
fn marks_stay_with_their_repository(cx: &mut TestAppContext) {
    let with = |other: &str| Fixture::new(&[("a.ts", "one\n".into(), "two\n".into()), ("other", format!("{other}\n"), format!("{other}\n"))]);
    let (a, b) = (with("A"), with("B"));
    let (ws, cx) = open(cx, &a.path);
    let r = active(&ws, cx);
    r.update(cx, |r, cx| r.toggle_viewed(0, cx));
    cx.run_until_parked();
    assert_eq!(r.read_with(cx, |r, _| views(r)), [View::Yes]);
    replace_repository(&a, &b);
    std::fs::write(a.path.join("other"), "B\n").unwrap();
    refresh(&r, cx);
    assert_eq!(r.read_with(cx, |r, _| views(r)), [View::No]);
    r.update(cx, |r, cx| r.toggle_viewed(0, cx));
    cx.run_until_parked();
    r.update(cx, |r, cx| r.toggle_viewed(0, cx));
    cx.run_until_parked();
    put_back_repository(&a, &b);
    std::fs::write(a.path.join("other"), "A\n").unwrap();
    refresh(&r, cx);
    assert_eq!(r.read_with(cx, |r, _| views(r)), [View::Yes]);
}

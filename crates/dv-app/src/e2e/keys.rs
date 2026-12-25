//! The keys, as they are typed.

use super::*;
use dv_core::Repo;
use dv_core::comments::{NewThread, Side, Store};

fn named(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |w, cx| w.tabs.iter().map(|t| t.read(cx).file.as_ref().map_or("diff".to_owned(), |f| f.name().to_owned())).collect())
}

fn top_text(r: &Review) -> String {
    let doc = r.shown.doc.as_ref().unwrap();
    doc.row_text(&doc.rows[r.top_row()]).to_string()
}

#[gpui::test]
fn tabs_by_number_and_a_closed_one_again(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    for name in ["a.ts", "b.ts", "c.ts"] {
        cx.simulate_keystrokes("cmd-1 cmd-p");
        cx.simulate_input(name);
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
    }
    assert_eq!(named(&ws, cx), ["diff", "c.ts", "b.ts", "a.ts"]);
    let shown = |cx: &mut VisualTestContext| ws.read_with(cx, |w, _| w.active);
    for (key, ix) in [("cmd-1", 0), ("cmd-3", 2), ("cmd-9", 3), ("cmd-7", 3), ("cmd-2", 1), ("cmd-{", 0), ("cmd-}", 1)] {
        cx.simulate_keystrokes(key);
        assert_eq!(shown(cx), ix, "{key}");
    }
    // Closed on a line, with its neighbour after it.
    cx.simulate_keystrokes("cmd-3 space space");
    let line = active(&ws, cx).read_with(cx, |r, _| top_text(r));
    assert!(!line.is_empty());
    cx.simulate_keystrokes("cmd-w cmd-1 cmd-w");
    assert_eq!(named(&ws, cx), ["c.ts", "a.ts"]);
    cx.simulate_keystrokes("cmd-shift-t");
    cx.run_until_parked();
    assert_eq!((named(&ws, cx), shown(cx)), (vec!["diff".to_owned(), "c.ts".into(), "a.ts".into()], 0));
    assert!(active(&ws, cx).read_with(cx, |r, _| r.explicit.is_some() && r.shown.doc.is_some()), "the same comparison");
    cx.simulate_keystrokes("cmd-shift-t");
    cx.run_until_parked();
    assert_eq!((named(&ws, cx), shown(cx)), (vec!["diff".to_owned(), "c.ts".into(), "b.ts".into(), "a.ts".into()], 2));
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| top_text(r)), line);
    // Nothing more was closed.
    cx.simulate_keystrokes("cmd-shift-t");
    assert_eq!(named(&ws, cx).len(), 4);
}

#[gpui::test]
fn a_closed_tab_opens_on_the_commit_it_showed(cx: &mut TestAppContext) {
    let repo = search_repo();
    std::fs::write(repo.path.join("src/d.ts"), "d\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    let (ws, cx) = open(cx, &repo.path);
    cx.simulate_keystrokes("alt-down alt-down");
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| active(&ws, cx).read_with(cx, |r, _| (r.shown.sel.clone(), r.shown.doc.as_ref().unwrap().diff.files.len()));
    let was = shown(cx);
    assert!(matches!(was.0, crate::commits_view::Selection::Commit(_)), "{was:?}");
    cx.simulate_keystrokes("cmd-w cmd-shift-t");
    cx.run_until_parked();
    assert_eq!(shown(cx), was);
}

#[gpui::test]
fn a_closed_tab_opens_on_the_uncommitted_changes_it_showed(cx: &mut TestAppContext) {
    use crate::commits_view::Selection;
    let repo = search_repo();
    std::fs::write(repo.path.join("src/a.ts"), "uncommitted\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    active(&ws, cx).update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| r.shown.sel.clone()), Selection::Wip);
    cx.simulate_keystrokes("cmd-w cmd-shift-t");
    cx.run_until_parked();
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| r.shown.sel.clone()), Selection::Wip);
}

/// Uncommitted changes gone by the time a closed tab opens again: it shows all of the changes,
/// and stays so when there are other uncommitted changes later.
#[gpui::test]
fn a_closed_tab_on_uncommitted_changes_gone_since_stays_on_all(cx: &mut TestAppContext) {
    use crate::commits_view::Selection;
    let repo = search_repo();
    std::fs::write(repo.path.join("src/a.ts"), "uncommitted\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    active(&ws, cx).update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-w");
    git(&repo.path, &["checkout", "-q", "--", "src/a.ts"]);
    cx.simulate_keystrokes("cmd-shift-t");
    cx.run_until_parked();
    let review = active(&ws, cx);
    let shown = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.sel.clone());
    assert_eq!(shown(cx), Selection::All);
    std::fs::write(repo.path.join("src/other.ts"), "other\n").unwrap();
    refresh(&review, cx);
    std::fs::write(repo.path.join("src/later.ts"), "later\n").unwrap();
    git(&repo.path, &["add", "src/later.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "later"]);
    refresh(&review, cx);
    assert_eq!(shown(cx), Selection::All);
}

#[gpui::test]
fn a_closed_tab_opens_on_its_commit_with_no_line_in_view(cx: &mut TestAppContext) {
    use crate::commits_view::{CommitsState, Selection};
    let repo = search_repo();
    std::fs::write(repo.path.join("src/d.ts"), "d\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    git(&repo.path, &["rm", "-q", "src/d.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "third"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        let CommitsState::Ready(c) = &r.commits else { panic!("commits") };
        let third = c.list.iter().position(|c| c.subject == "third").unwrap();
        r.select(nth(r, third), cx)
    });
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| active(&ws, cx).read_with(cx, |r, _| r.shown.sel.clone());
    let was = shown(cx);
    assert!(matches!(was, Selection::Commit(_)));
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().rows.iter().all(|row| row.kind != dv_core::RowKind::Line), "no line in view"));
    cx.simulate_keystrokes("cmd-w cmd-shift-t");
    cx.run_until_parked();
    assert_eq!(shown(cx), was);
}

#[gpui::test]
fn the_look_of_the_diff_by_keys(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let size = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::settings::settings(cx).code_font_size);
    let usual = size(cx);
    cx.simulate_keystrokes("cmd-= cmd-+");
    assert_eq!(size(cx), usual + 2.);
    cx.simulate_keystrokes("cmd-- cmd-- cmd--");
    assert_eq!(size(cx), usual - 1.);
    cx.simulate_keystrokes("cmd-0");
    assert_eq!(size(cx), usual);
    let looks = |cx: &mut VisualTestContext| (ws.read_with(cx, |w, _| w.split), cx.update(|_, cx| crate::settings::settings(cx).word_wrap));
    let (split, wrap) = looks(cx);
    cx.simulate_keystrokes("s alt-z");
    assert_eq!(looks(cx), (!split, !wrap));
    cx.simulate_keystrokes("s alt-z");
    assert_eq!(looks(cx), (split, wrap));
}

#[gpui::test]
fn a_line_by_its_number(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("ctrl-g");
    cx.simulate_input("0");
    cx.simulate_keystrokes("enter");
    assert!(review.read_with(cx, |r, _| r.palette.is_some()), "no such line");
    cx.simulate_keystrokes("backspace");
    cx.simulate_input("90");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let seen = |cx: &mut VisualTestContext, text: &str| {
        review.read_with(cx, |r, _| {
            let doc = r.shown.doc.as_ref().unwrap();
            let row = (0..doc.rows.len()).find(|&i| doc.row_text(&doc.rows[i]).contains(text)).unwrap();
            let y = r.shown.layout.top(row) - r.nav_y();
            (0. ..f32::from(r.diff_scroll.bounds().size.height)).contains(&y)
        })
    };
    assert!(review.read_with(cx, |r, _| r.palette.is_none()) && seen(cx, "const a80 "), "line 90 of a.ts");
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert!(!seen(cx, "const a80 "), "back where it was gone from");
}

#[gpui::test]
fn files_fold_by_keys(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let folded = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (0..3).map(|f| r.shown.doc.as_ref().unwrap().is_folded(f)).collect::<Vec<_>>());
    cx.simulate_keystrokes("shift-j f");
    assert_eq!(folded(cx), [false, true, false]);
    cx.run_until_parked();
    // The same file again, though another one is in the middle now.
    cx.simulate_keystrokes("f");
    assert_eq!(folded(cx), [false; 3]);
    cx.simulate_keystrokes("f shift-f");
    assert_eq!(folded(cx), [true; 3]);
    cx.simulate_keystrokes("shift-f");
    assert_eq!(folded(cx), [false; 3]);
}

#[gpui::test]
fn open_comments_one_after_the_other(cx: &mut TestAppContext) {
    let repo = search_repo();
    let store = Store::open(&repo.path.join(".git/dv-state"), &Repo::new(&repo.path)).unwrap();
    let git = Repo::new(&repo.path);
    let commit = dv_core::repo::resolve(&git, "feature").unwrap().unwrap();
    let leave = |path: &str, line: u32| {
        let content = git.read_file(Some("feature"), path).unwrap().unwrap();
        store.add(&NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side: Side::New, start: line, end: line, text: "why?", content: &content }).unwrap().id
    };
    // Not in the order they were written in.
    let (last, first, third, second) = (leave("src/c.ts", 40), leave("src/a.ts", 12), leave("src/b.ts", 90), leave("src/b.ts", 30));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let current = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        review.read_with(cx, |r, _| r.comments.current.unwrap())
    };
    for (key, id) in [("m", first), ("m", second), ("m", third), ("m", last), ("m", first), ("shift-m", last), ("shift-m", third)] {
        cx.simulate_keystrokes(key);
        assert_eq!(current(cx), id, "{key}");
        let card = cx.debug_bounds(Box::leak(format!("comment-{id}").into_boxed_str())).expect("its card is drawn");
        assert!(card.top() >= px(0.) && card.top() < px(900.), "{card:?}");
    }
    // From where the view is, when none was gone to.
    review.update(cx, |r, _| r.comments.current = None);
    cx.simulate_keystrokes("home shift-j m");
    assert_eq!(current(cx), second);
}

#[gpui::test]
fn the_keys_are_listed(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    for closes in ["escape", "?"] {
        cx.simulate_keystrokes("?");
        cx.run_until_parked();
        let panel = cx.debug_bounds("keys").expect("listed");
        assert!(panel.bottom() < px(900.), "{panel:?}");
        cx.simulate_keystrokes(closes);
        cx.run_until_parked();
        assert!(cx.debug_bounds("keys").is_none());
    }
    // The diff has the keys again; in a field it is a character.
    let review = active(&ws, cx);
    cx.simulate_keystrokes("shift-j cmd-f ?");
    cx.run_until_parked();
    assert!(cx.debug_bounds("keys").is_none());
    assert_eq!(review.read_with(cx, |r, _| r.current_file()), Some(1));
    // In a low window it scrolls.
    cx.simulate_keystrokes("escape");
    cx.simulate_resize(size(px(960.), px(500.)));
    cx.simulate_keystrokes("?");
    cx.run_until_parked();
    let panel = cx.debug_bounds("keys").unwrap();
    assert!(panel.bottom() <= px(500.) && panel.left() >= px(0.) && panel.right() <= px(960.), "{panel:?}");
}

#[gpui::test]
fn cmd_r_fetches_or_finds_references(cx: &mut TestAppContext) {
    let repo = search_repo();
    git(&repo.path, &["remote", "add", "origin", "/nowhere/at/all"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let fetched = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| !matches!(r.fetch, crate::review::FetchState::Idle));
    assert!(!fetched(cx));
    cx.simulate_keystrokes("cmd-r");
    cx.run_until_parked();
    assert!(fetched(cx), "there is nothing there to fetch, which it says");
}

#[gpui::test]
fn hints_that_dont_fit_are_left_out_whole(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let hint = |cx: &mut VisualTestContext, name: &'static str| cx.debug_bounds(name).filter(|b| b.top() < px(899.));
    assert!(hint(cx, "hint-Next/prev file").is_some());
    cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = 14.));
    cx.simulate_resize(size(px(800.), px(900.)));
    cx.run_until_parked();
    assert!(hint(cx, "hint-Next/prev file").is_none() && hint(cx, "hint-Go to file").is_some());
    assert!(hint(cx, "hint-Keys").unwrap().right() <= px(800.));
}

//! What changes on disk shows without coming back to the app.

use super::*;
use crate::commits_view::Selection;
use crate::watch::{News, Places, System, Watch};
use dv_core::Repo;
use gpui::WindowVisibility;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// `main` with uncommitted changes in two files.
fn at_work() -> Fixture {
    let base = |p: &str| lines(90, |i| format!("let {p}{i} = {i};"));
    let repo = Fixture::new(&["a.ts", "b.ts", "feature.ts"].map(|p| (p, base(&p[..1]), base(&p[..1]) + if p == "feature.ts" { "more\n" } else { "" })));
    git(&repo.path, &["checkout", "-q", "main"]);
    write(&repo, "a.ts", 0);
    write(&repo, "b.ts", 0);
    repo
}

/// The `n`th version of `path`.
fn write(repo: &Fixture, path: &str, n: usize) {
    let text = lines(90, |i| if i == 60 { format!("version {n}") } else { format!("let {}{i} = {i};", &path[..1]) });
    std::fs::write(repo.path.join(path), text).unwrap();
}

fn changed(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |w, window, cx| w.on_disk(News::Changed, window, cx));
    cx.run_until_parked();
}

fn after(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn reads(review: &Entity<Review>, cx: &mut VisualTestContext) -> u64 {
    review.read_with(cx, |r, _| r.repo_reads)
}

/// Whether the version `n` of a file shows.
fn shows(review: &Entity<Review>, cx: &mut VisualTestContext, n: usize) -> bool {
    review.read_with(cx, |r, _| contents(r).contains(&format!("version {n}\n")))
}

#[gpui::test]
fn writes_are_read_together_once_they_pause(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let before = reads(&review, cx);
    for n in 1..=3 {
        write(&repo, "a.ts", n);
        changed(&ws, cx);
        after(cx, 900);
        assert_eq!(reads(&review, cx), before, "it goes on");
    }
    after(cx, 200);
    assert_eq!(reads(&review, cx), before + 1);
    assert!(shows(&review, cx, 3));
    after(cx, 60_000);
    assert_eq!(reads(&review, cx), before + 1, "nothing more happened");
}

#[gpui::test]
fn writes_that_go_on_are_read_now_and_then(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let before = reads(&review, cx);
    for n in 1..=80 {
        write(&repo, "a.ts", n);
        changed(&ws, cx);
        after(cx, 250);
    }
    let after_20s = reads(&review, cx) - before;
    assert!((3..=4).contains(&after_20s), "{after_20s}");
    after(cx, 6_000);
    assert!(reads(&review, cx) - before <= after_20s + 1);
    assert!(shows(&review, cx, 80));
}

/// One read at a time: what changes meanwhile is read after it.
#[gpui::test]
fn a_read_on_its_way_is_not_cut_short(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let before = reads(&review, cx);
    for at in ["info", "refresh", "commits"] {
        let held = hold(at);
        let from = reads(&review, cx);
        write(&repo, "a.ts", 1);
        changed(&ws, cx);
        after(cx, 6_000);
        assert_eq!(reads(&review, cx), from + 1, "{at}");
        write(&repo, "a.ts", 2);
        changed(&ws, cx);
        after(cx, 20_000);
        assert_eq!(reads(&review, cx), from + 1, "{at} is still held");
        release(held, cx);
        after(cx, 6_000);
        assert_eq!(reads(&review, cx), from + 2, "{at}");
        assert!(shows(&review, cx, 2));
    }
    assert_eq!(reads(&review, cx), before + 6);
}

#[gpui::test]
fn while_the_window_is_hidden_nothing_is_read(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let before = reads(&review, cx);
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    write(&repo, "a.ts", 1);
    changed(&ws, cx);
    after(cx, 60_000);
    assert_eq!(reads(&review, cx), before);
    cx.simulate_visibility_change(WindowVisibility::Visible);
    after(cx, 0);
    assert_eq!(reads(&review, cx), before + 1);
    assert!(shows(&review, cx, 1));
    // Beside another app's window, it is read as in front.
    cx.deactivate_window();
    write(&repo, "a.ts", 2);
    changed(&ws, cx);
    after(cx, 6_000);
    assert!(shows(&review, cx, 2));
}

#[gpui::test]
fn what_the_reader_is_in_the_middle_of_is_waited_for(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    review.update(cx, |r, _| r.shown.selecting = true);
    write(&repo, "a.ts", 1);
    changed(&ws, cx);
    after(cx, 8_000);
    assert!(!shows(&review, cx, 1));
    review.update(cx, |r, _| r.shown.selecting = false);
    after(cx, 600);
    assert!(shows(&review, cx, 1));
}

/// While a branch is rebased (or that has stopped) its comparison stays shown, where the reader is.
#[gpui::test]
fn a_rebase_keeps_the_comparison(cx: &mut TestAppContext) {
    let repo = at_work();
    git(&repo.path, &["commit", "-q", "-am", "on main"]);
    git(&repo.path, &["checkout", "-q", "-b", "work"]);
    write(&repo, "a.ts", 1);
    git(&repo.path, &["commit", "-q", "-am", "ours"]);
    git(&repo.path, &["checkout", "-q", "main"]);
    write(&repo, "a.ts", 2);
    git(&repo.path, &["commit", "-q", "-am", "theirs"]);
    git(&repo.path, &["checkout", "-q", "work"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "work"));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_comparison(dv_core::compare::Comparison::new(dv_core::compare::Preset::LocalBase), cx));
    cx.run_until_parked();
    let shown = |r: &Review| (r.branch.to_string(), r.loaded_spec.clone(), r.generation, r.notice.is_some());
    let was = review.read_with(cx, |r, _| shown(r));
    assert_eq!(was.0, "work");
    let out = std::process::Command::new("git").arg("-C").arg(&repo.path).args(["rebase", "main"]).output().unwrap();
    assert!(!out.status.success(), "it stops on a conflict");
    changed(&ws, cx);
    after(cx, 1_100);
    review.read_with(cx, |r, _| assert_eq!(shown(r), was));
}

/// While files are written a read can fail: the next one says more than a notice would.
#[gpui::test]
fn a_failed_read_says_nothing(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    std::fs::rename(repo.path.join(".git/HEAD"), repo.path.join(".git/gone")).unwrap();
    changed(&ws, cx);
    after(cx, 1_100);
    review.read_with(cx, |r, _| assert!(r.notice.is_none() && r.shown.doc.is_some()));
    // Coming back to the app does.
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.notice.is_some() && r.shown.doc.is_some()));
    std::fs::rename(repo.path.join(".git/gone"), repo.path.join(".git/HEAD")).unwrap();
    write(&repo, "a.ts", 1);
    changed(&ws, cx);
    after(cx, 6_000);
    assert!(shows(&review, cx, 1));
}

/// Only the tabs of the worktree whose files changed are read again.
#[gpui::test]
fn tabs_of_the_worktree_are_read_when_shown(cx: &mut TestAppContext) {
    let (repo, other) = (at_work(), at_work());
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    for path in [&repo.path, &other.path] {
        let spec = TabSpec { path: path.clone(), explicit: Some(DiffSpec::working_tree("HEAD", false)), ..TabSpec::default() };
        ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
        cx.run_until_parked();
    }
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    changed(&ws, cx);
    after(cx, 1_100);
    let stale = ws.read_with(cx, |w, cx| w.tabs.iter().map(|t| t.read(cx).stale).collect::<Vec<_>>());
    assert_eq!(stale, [false, true, false]);
}

/// What was uncommitted is committed: all changes show, at the same code.
#[gpui::test]
fn a_commit_leaves_the_reader_where_they_are(cx: &mut TestAppContext) {
    let repo = at_work();
    git(&repo.path, &["checkout", "-q", "-b", "work"]);
    git(&repo.path, &["commit", "-q", "-am", "first"]);
    // A file the comparison doesn't have yet.
    std::fs::write(repo.path.join("new.ts"), lines(200, |i| format!("let new{i} = {i};"))).unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    let top = |r: &Review| {
        let (doc, row) = (r.shown.doc.as_ref().unwrap(), r.top_row());
        let line = doc.rows[row].line().unwrap();
        (doc.diff.line_text(&doc.diff.lines[line as usize]).to_owned(), r.shown.layout.top(row) - r.scroll_y())
    };
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "new.ts", 120)));
    let was = review.read_with(cx, |r, _| (r.shown.sel.clone(), top(r)));
    assert_eq!(was.0, Selection::Wip);
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    changed(&ws, cx);
    after(cx, 1_100);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), top(r)), (Selection::All, was.1)));
}

/// Slow reads have a pause between them, however much is written meanwhile.
#[gpui::test]
fn slow_reads_leave_a_pause(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let before = reads(&review, cx);
    let held = hold("refresh");
    changed(&ws, cx);
    after(cx, 1_100);
    for _ in 0..30 {
        changed(&ws, cx);
        after(cx, 300);
    }
    release(held, cx);
    for _ in 0..5 {
        changed(&ws, cx);
        after(cx, 300);
        assert_eq!(reads(&review, cx), before + 1);
    }
    after(cx, 1_000);
    assert_eq!(reads(&review, cx), before + 2);
}

/// Back in the app while its files are being read: once more after that, not beside it.
#[gpui::test]
fn coming_back_waits_for_a_read_on_its_way(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let before = reads(&review, cx);
    cx.deactivate_window();
    let held = hold("info");
    changed(&ws, cx);
    after(cx, 1_100);
    write(&repo, "a.ts", 1);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(reads(&review, cx), before + 1);
    release(held, cx);
    after(cx, 2_100);
    assert_eq!(reads(&review, cx), before + 2);
    assert!(shows(&review, cx, 1));
}

/// A list of what was found, beside a file it led to, follows the files as the file does.
#[gpui::test]
fn a_list_beside_a_file_is_read_with_it(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let list = active(&ws, cx);
    list.update_in(cx, |r, window, cx| r.search_repository_for(Some("let f60 ".into()), window, cx));
    after(cx, 1_000);
    assert_eq!(navigation::listed(&list, cx), ["feature.ts:60"]);
    list.update(cx, |r, cx| r.select_found(0, cx));
    after(cx, 1_000);
    let file = active(&ws, cx);
    assert!(file != list && file.read_with(cx, |r, cx| r.list_beside(cx).as_ref() == Some(&list)));
    let text = std::fs::read_to_string(repo.path.join("feature.ts")).unwrap();
    std::fs::write(repo.path.join("feature.ts"), "// first\n".to_owned() + &text).unwrap();
    changed(&ws, cx);
    after(cx, 2_100);
    assert_eq!(navigation::listed(&list, cx), ["feature.ts:61"]);
}

/// A tab whose diff was read before its worktree was watched is read once more.
#[gpui::test]
fn a_first_read_that_was_not_watched_says_so(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let told = std::rc::Rc::new(RefCell::new(Vec::new()));
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::working_tree("main", false)), ..TabSpec::default() };
    let held = hold("info");
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
    let (review, t) = (active(&ws, cx), told.clone());
    cx.update(|_, cx| {
        cx.subscribe(&review, move |_, ev: &crate::review::ReviewEvent, _| {
            if let crate::review::ReviewEvent::Loaded { first, read } = ev {
                t.borrow_mut().push((*first, *read));
            }
        })
        .detach();
    });
    release(held, cx);
    refresh(&review, cx);
    assert_eq!(*told.borrow(), [(true, false), (false, true)]);
}

/// In the middle of a rebase the branch is not what is on disk: what is written then isn't of a
/// state it ended at, and its files aren't opened from there.
#[gpui::test]
fn a_rebase_is_no_state_of_the_branch(cx: &mut TestAppContext) {
    let repo = at_work();
    git(&repo.path, &["stash", "-q"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    let (tree, head) = (DiffSpec::working_tree("main", true), DiffSpec::merge_base("main", "HEAD"));
    let known = |r: &Review| (r.rounds_of(&tree).is_some(), r.rounds_of(&head).is_some());
    let on_disk = |r: &Review| r.checkout().is_some();
    review.read_with(cx, |r, _| assert_eq!(known(r), (true, true)));
    review.update(cx, |r, cx| r.set_comparison(dv_core::compare::Comparison::new(dv_core::compare::Preset::LocalBase), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(on_disk(r)));
    review.update(cx, |r, cx| {
        r.info.as_mut().unwrap().rebasing = true;
        cx.notify();
    });
    review.read_with(cx, |r, _| assert!(known(r) == (false, false) && !on_disk(r)));
}

/// A system allows only so many watchers, for all programs together. Without one the app is told again and
/// again that something may have changed, until there is one.
#[test]
fn what_the_system_does_not_watch_is_looked_at_regularly() {
    let repo = at_work();
    let refused = Arc::new(AtomicBool::new(true));
    let (tell, told) = mpsc::channel();
    let tell = std::sync::Mutex::new(tell);
    let watch = Watch::with(System { refuses: refused.clone(), ..System::default() }, move |n| tell.lock().unwrap().send(n).unwrap());
    let next = || told.recv_timeout(Duration::from_secs(10)).expect("no news");
    let rests = |ms: u64| told.recv_timeout(Duration::from_millis(ms)) == Err(mpsc::RecvTimeoutError::Timeout);
    assert!(rests(700), "nothing is to be watched yet");
    let places = Places { asked: true, ..Places::at(&repo.path).unwrap() };
    watch.follow(places.clone(), true);
    assert_eq!([next(), next(), next()], [News::Unwatched; 3]);
    // As the app does after each read.
    refused.store(false, Relaxed);
    watch.follow(places, true);
    while told.recv_timeout(Duration::from_millis(1_500)).is_ok() {}
    assert!(rests(1_000), "it is watched now");
    write(&repo, "a.ts", 1);
    assert_eq!(next(), News::Changed);
}

/// Another computer's changes to a disk that both have aren't told, but this one's are.
#[test]
fn a_disk_that_others_write_to_is_looked_at_and_watched() {
    let repo = at_work();
    let (tell, told) = mpsc::channel();
    let tell = std::sync::Mutex::new(tell);
    let watch = Watch::with(System { tells_all: |_| false, ..System::default() }, move |n| tell.lock().unwrap().send(n).unwrap());
    watch.follow(Places { asked: true, ..Places::at(&repo.path).unwrap() }, true);
    let news = |wanted: News| (0..100).map(|_| told.recv_timeout(Duration::from_secs(10)).expect("no news")).any(|n| n == wanted);
    assert!(news(News::Unwatched) && news(News::Unwatched));
    write(&repo, "a.ts", 1);
    assert!(news(News::Changed));
}

/// In a large repository, or over a slow network, a look takes long.
#[gpui::test]
fn looks_are_the_further_apart_the_longer_they_take(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let look = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| w.on_disk(News::Unwatched, window, cx));
        cx.run_until_parked();
    };
    let before = reads(&review, cx);
    look(cx);
    after(cx, 2_100);
    look(cx);
    assert_eq!(reads(&review, cx), before + 2, "quick ones each time");
    after(cx, 2_100);
    let held = hold("info");
    look(cx);
    after(cx, 3_000);
    release(held, cx);
    write(&repo, "a.ts", 1);
    for _ in 0..27 {
        after(cx, 2_000);
        look(cx);
    }
    assert_eq!(reads(&review, cx), before + 3, "57 s after one of 3 s began");
    after(cx, 4_000);
    assert_eq!(reads(&review, cx), before + 4);
    assert!(shows(&review, cx, 1));
    // What is told is read as ever.
    let held = hold("info");
    after(cx, 2_100);
    look(cx);
    after(cx, 3_000);
    release(held, cx);
    let from = reads(&review, cx);
    look(cx);
    write(&repo, "a.ts", 2);
    changed(&ws, cx);
    after(cx, 6_000);
    assert_eq!(reads(&review, cx), from + 1);
    assert!(shows(&review, cx, 2));
    // How long ago it was read is not how long that took.
    after(cx, 100_000);
    look(cx);
    after(cx, 100_000);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::working_tree("main", false)), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
    cx.run_until_parked();
    let other = active(&ws, cx);
    let from = reads(&other, cx);
    assert!(other != review && from > 0);
    look(cx);
    after(cx, 2_100);
    look(cx);
    assert_eq!(reads(&other, cx), from + 2);
}

/// Not all that changes is told, as on a disk that others write to.
#[gpui::test]
fn once_the_window_is_seen_again_it_is_looked_at(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    cx.deactivate_window();
    after(cx, 5_000);
    let before = reads(&review, cx);
    let come_and_go = |cx: &mut VisualTestContext| {
        cx.simulate_visibility_change(WindowVisibility::Hidden);
        after(cx, 5_000);
        cx.simulate_visibility_change(WindowVisibility::Visible);
        cx.run_until_parked();
    };
    write(&repo, "a.ts", 1);
    come_and_go(cx);
    after(cx, 1_000);
    assert_eq!(reads(&review, cx), before + 1);
    assert!(shows(&review, cx, 1));
    after(cx, 60_000);
    assert_eq!(reads(&review, cx), before + 1, "once");
    // Coming back to the app reads all: not twice then, whichever comes first.
    come_and_go(cx);
    cx.update(|window, _| window.activate_window());
    after(cx, 6_000);
    assert_eq!(reads(&review, cx), before + 2);
    cx.deactivate_window();
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    after(cx, 5_000);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.simulate_visibility_change(WindowVisibility::Visible);
    after(cx, 6_000);
    assert_eq!(reads(&review, cx), before + 3);
}

/// What may have changed is read, but not while nobody can see it.
#[gpui::test]
fn what_is_not_watched_is_read_all_the_same(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let look = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| w.on_disk(News::Unwatched, window, cx));
        cx.run_until_parked();
    };
    write(&repo, "a.ts", 1);
    look(cx);
    assert!(shows(&review, cx, 1));
    after(cx, 5_000);
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    let before = reads(&review, cx);
    write(&repo, "a.ts", 2);
    for _ in 0..3 {
        look(cx);
        after(cx, 5_000);
    }
    assert_eq!(reads(&review, cx), before);
    cx.simulate_visibility_change(WindowVisibility::Visible);
    cx.run_until_parked();
    assert!(shows(&review, cx, 2));
}

/// What is shown gets old then.
#[gpui::test]
fn reads_that_go_on_failing_are_told(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let (git_dir, aside) = (repo.path.join(".git"), repo.path.join("aside"));
    let look = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| w.on_disk(News::Unwatched, window, cx));
        after(cx, 2_500);
        review.read_with(cx, |r, _| r.notice.clone().is_some_and(|n| n.starts_with("Not refreshed: ")))
    };
    std::fs::rename(&git_dir, &aside).unwrap();
    assert_eq!([look(cx), look(cx)], [false; 2]);
    std::fs::rename(&aside, &git_dir).unwrap();
    assert!(!look(cx), "it works again");
    std::fs::rename(&git_dir, &aside).unwrap();
    assert_eq!([look(cx), look(cx), look(cx)], [false, false, true]);
    after(cx, 6_000);
    assert_eq!([look(cx), look(cx)], [false; 2], "once");
}

/// The system tells of what changes in a worktree, but not of what is ignored in it, nor of what
/// the app itself does.
#[test]
fn the_system_tells_what_changes() {
    std::thread::scope(|s| {
        // As a system does it that watches a folder with all in it, and one that watches each.
        for all_below in [true, false] {
            s.spawn(move || tells_what_changes(all_below));
        }
    });
}

fn tells_what_changes(all_below: bool) {
    let repo = at_work();
    // As what a container keeps there for another user. git leaves it out too.
    let closed = repo.path.join("closed");
    let let_in = |mode| std::fs::set_permissions(&closed, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    if !all_below {
        std::fs::create_dir(&closed).unwrap();
        let_in(0);
    }
    std::fs::write(repo.path.join(".gitignore"), "out/\n*.log\n").unwrap();
    std::fs::create_dir(repo.path.join("out")).unwrap();
    std::fs::write(repo.path.join("out/x"), "").unwrap();
    // A submodule, with rules of its own.
    let lib = at_work();
    std::fs::write(lib.path.join(".gitignore"), "out/\n").unwrap();
    git(&lib.path, &["add", ".gitignore"]);
    git(&lib.path, &["commit", "-q", "-m", "rules"]);
    git(&repo.path, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", lib.path.to_str().unwrap(), "lib"]);
    std::fs::create_dir(repo.path.join("lib/out")).unwrap();
    git(&repo.path, &["commit", "-q", "-m", "lib"]);
    git(&repo.path, &["worktree", "add", "-q", "-b", "side", "wt/side"]);
    let side = repo.path.join("wt/side");
    let places = |root: &Path| {
        let info = dv_core::repo::RepoInfo::load(root).unwrap();
        let left_out = dv_core::repo::status_and_left_out(root).unwrap().1;
        Places { root: info.root, common_dir: info.common_dir, linked: info.linked, left_out: left_out.into(), asked: true }
    };
    let (tell, told) = mpsc::channel();
    let tell = std::sync::Mutex::new(tell);
    let watch = Watch::with(System { all_below, ..System::default() }, move |n| tell.lock().unwrap().send(n).unwrap());
    let next = || told.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("no news, with all below: {all_below}"));
    // Until none came for a while.
    let quiet = |ms: u64| while told.recv_timeout(Duration::from_millis(ms)).is_ok() {};
    watch.follow(places(&repo.path), false);
    assert_eq!(next(), News::Began);
    // Its own files were written just before.
    quiet(1_500);
    watch.follow(places(&repo.path), false);
    std::fs::write(repo.path.join("out/x"), "1").unwrap();
    std::fs::write(side.join("a.ts"), "of another worktree").unwrap();
    let r = Repo::new(&repo.path);
    dv_core::repo::status_and_left_out(&repo.path).unwrap();
    dv_core::DiffDocument::load(&r, &DiffSpec::working_tree("HEAD", false)).unwrap();
    assert_eq!(told.recv_timeout(Duration::from_millis(1_500)), Err(mpsc::RecvTimeoutError::Timeout));
    // Those git doesn't know yet, or that are gone again, are asked for.
    watch.forget();
    for path in ["new.log", "lib/out/x", "lib/out/y"] {
        std::fs::write(repo.path.join(path), "1").unwrap();
    }
    std::fs::remove_file(repo.path.join("new.log")).unwrap();
    assert_eq!(next(), News::Changed);
    quiet(800);
    assert!(!watch.counts()());
    std::fs::write(repo.path.join("lib/out/z"), "1").unwrap();
    assert_eq!(told.recv_timeout(Duration::from_millis(1_500)), Err(mpsc::RecvTimeoutError::Timeout), "known by now");
    std::fs::write(repo.path.join("lib/a.ts"), "1").unwrap();
    assert_eq!(next(), News::Changed);
    quiet(800);
    assert!(watch.counts()());
    write(&repo, "a.ts", 1);
    assert_eq!(next(), News::Changed);
    quiet(800);
    assert!(watch.counts()() && !watch.counts()(), "asked once");
    // Folders that come, with folders in them, and what comes into those later.
    std::fs::create_dir_all(repo.path.join("made/deep")).unwrap();
    std::fs::write(repo.path.join("made/deep/a.ts"), "1").unwrap();
    assert_eq!(next(), News::Changed);
    quiet(1_500);
    assert!(watch.counts()());
    std::fs::write(repo.path.join("made/deep/a.ts"), "2").unwrap();
    assert_eq!(next(), News::Changed);
    quiet(800);
    std::fs::remove_dir_all(repo.path.join("made")).unwrap();
    assert_eq!(next(), News::Changed);
    quiet(800);
    // Many at once, of which one is ignored. On a system that watches all below, what stands in for the
    // other way begins anew for each folder, which takes long.
    let many = if all_below || !dv_platform::files().watches_all_below() { 200 } else { 10 };
    for n in 0..many {
        std::fs::create_dir_all(repo.path.join(format!("many/{n}/out"))).unwrap();
    }
    std::fs::write(repo.path.join(format!("many/{}/a.ts", many - 1)), "1").unwrap();
    assert_eq!(next(), News::Changed);
    quiet(1_500);
    assert!(watch.counts()());
    std::fs::write(repo.path.join(format!("many/{}/out/x", many - 1)), "1").unwrap();
    quiet(1_500);
    assert!(!watch.counts()());
    std::fs::write(repo.path.join("many/7/a.ts"), "1").unwrap();
    assert_eq!(next(), News::Changed);
    quiet(800);
    std::fs::remove_dir_all(repo.path.join("many")).unwrap();
    quiet(1_500);
    watch.forget();
    git(&repo.path, &["commit", "-q", "-am", "more"]);
    assert_eq!(next(), News::Changed);
    quiet(800);
    // Another worktree, whose git directory is elsewhere.
    watch.follow(places(&side), false);
    assert_eq!(next(), News::Began);
    quiet(800);
    write(&repo, "a.ts", 2);
    assert_eq!(told.recv_timeout(Duration::from_millis(1_500)), Err(mpsc::RecvTimeoutError::Timeout));
    git(&side, &["commit", "-q", "--allow-empty", "-m", "of the side"]);
    assert_eq!(next(), News::Changed);
    if !all_below {
        let_in(0o755);
    }
}

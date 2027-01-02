//! Reading again what changed in the repository: commits, uncommitted work, failures, and the
//! reader's place.

use super::*;
use crate::commits_view::Selection;
use crate::review::LoadState;
use dv_core::compare::{Comparison, Preset};

fn write(repo: &Fixture, name: &str, text: &str) {
    std::fs::write(repo.path.join(name), text).unwrap();
}

fn subjects(r: &Review) -> Vec<String> {
    commit_list(r).list.iter().map(|c| c.subject.clone()).collect()
}

/// Text of the first line at the top of the view, and how far down it starts.
fn reading(r: &Review) -> (String, f32) {
    let doc = r.shown.doc.as_ref().unwrap();
    let row = r.top_row();
    (doc.row_text(&doc.rows[row]).to_owned(), r.shown.layout.top(row) - r.scroll_y() - r.head_h())
}

#[gpui::test]
fn an_amended_message_is_the_one_listed(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "three, better"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(subjects(r), ["change", "two", "three, better"]));
}

#[gpui::test]
fn a_search_of_all_commits_follows_the_history(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "needle");
    cx.run_until_parked();
    let hits = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.all_hits.as_ref().map(|h| h.total));
    assert_eq!(hits(cx), Some(1));
    // Other content under the same number of commits.
    write(&repo, "a.ts", "base\nfirst\nsecond\nneedle needle\n");
    git(&repo.path, &["commit", "-q", "--amend", "-am", "three"]);
    refresh(&review, cx);
    assert_eq!(hits(cx), Some(2));
    // Fewer of them.
    git(&repo.path, &["reset", "-q", "--hard", "HEAD~2"]);
    refresh(&review, cx);
    assert_eq!(hits(cx), Some(0));
    review.read_with(cx, |r, _| assert_eq!(subjects(r), ["change"]));
}

#[gpui::test]
fn committing_the_changes_shown_lists_the_commit(cx: &mut TestAppContext) {
    let repo = commits_repo();
    write(&repo, "a.ts", "base\nuncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(commit_list(r).rows.contains(&Selection::Wip)));
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(subjects(r), ["change", "two", "three", "four"]);
        assert!(!commit_list(r).rows.contains(&Selection::Wip), "nothing is uncommitted any more");
    });
}

#[gpui::test]
fn uncommitted_changes_once_committed_give_way_to_the_whole(cx: &mut TestAppContext) {
    let repo = commits_repo();
    write(&repo, "a.ts", "base\nuncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    // Edited while its own changes are shown: the whole comparison has it too.
    write(&repo, "a.ts", "base\nedited since\n");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.shown.sel == Selection::Wip && contents(r).contains("edited since")));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(contents(r).contains("edited since") && !contents(r).contains("uncommitted")));

    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::All, Selection::All));
        assert_eq!(subjects(r).last().map(String::as_str), Some("four"));
    });
}

#[gpui::test]
fn a_commit_on_its_way_is_still_that_commit_in_a_new_list(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // A commit before the others, so each moves down by one; then one picked while it is read.
    git(&repo.path, &["checkout", "-q", "-b", "longer", "main"]);
    std::fs::write(repo.path.join("z.ts"), "z\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "zero"]);
    git(&repo.path, &["cherry-pick", "main..feature"]);
    git(&repo.path, &["branch", "-f", "feature", "longer"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    review.update(cx, |r, cx| {
        r.refresh(cx);
        r.select(nth(r, 2), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        // Whichever came first, the commit marked is the one shown.
        if let Selection::Commit(sha) = &r.shown.sel {
            assert!(r.subject_of(sha).as_deref() == Some("three") && contents(r).contains("needle"));
        }
        assert_eq!(r.shown.sel, r.selection);
    });
}

#[gpui::test]
fn lines_shown_around_the_hunks_are_the_current_ones(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// line 20"), "nothing changed: they stay"));
    // Line 20 changes on both sides, so the patch doesn't.
    git(&repo.path, &["checkout", "-q", "main"]);
    let b = std::fs::read_to_string(repo.path.join("b.ts")).unwrap();
    write(&repo, "b.ts", &b.replace("// line 20", "// changed on main"));
    git(&repo.path, &["commit", "-q", "-am", "on main"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["merge", "-q", "--no-edit", "main"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_ne!(shown_line(r, 20).as_deref(), Some("// line 20")));
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// changed on main")));
}

#[gpui::test]
fn a_notice_said_again_is_shown_for_its_own_time(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let later = |secs: u64, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(std::time::Duration::from_secs(secs));
        cx.run_until_parked();
    };
    review.update(cx, |r, cx| r.say_done("Fetched origin: up to date".into(), cx));
    later(3, cx);
    review.update(cx, |r, cx| r.say_done("Fetched origin: up to date".into(), cx));
    later(3, cx);
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("Fetched origin: up to date"), "3 s after it was said again"));
    later(3, cx);
    review.read_with(cx, |r, _| assert_eq!(r.notice, None));
}

/// A notice that goes, in its time or closed, sinks out of view: drawn a moment more, then gone.
#[gpui::test]
fn a_notice_that_goes_sinks_out_of_view_first(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let later = |wait: std::time::Duration, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(wait);
        cx.run_until_parked();
    };
    review.update(cx, |r, cx| r.say_done("Fetched origin: up to date".into(), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("toast").is_some());
    later(std::time::Duration::from_secs(5), cx);
    review.read_with(cx, |r, _| assert_eq!(r.notice, None));
    assert!(cx.debug_bounds("toast").is_some(), "going");
    later(crate::ui::TOAST_LEAVES, cx);
    assert!(cx.debug_bounds("toast").is_none());

    review.update(cx, |r, cx| r.say("Not in this diff: a.ts".into(), cx));
    cx.run_until_parked();
    click(cx, "toast-close");
    review.read_with(cx, |r, _| assert_eq!(r.notice, None));
    assert!(cx.debug_bounds("toast").is_some(), "going");
    // Another said meanwhile is shown at once, alone.
    review.update(cx, |r, cx| r.say("Not in this diff: b.ts".into(), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("Not in this diff: b.ts")));
    later(crate::ui::TOAST_LEAVES, cx);
    assert!(cx.debug_bounds("toast").is_some(), "the new one stays");
}

#[gpui::test]
fn a_failed_refresh_says_so_keeps_the_diff_and_recovers(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let (git_dir, aside) = (repo.path.join(".git"), repo.path.join("git-aside"));
    std::fs::rename(&git_dir, &aside).unwrap();
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(r.notice.is_some(), "it is said");
        assert!(contents(r).contains("const a1 = 1;"), "what was read stays");
    });
    std::fs::rename(&aside, &git_dir).unwrap();
    write(&repo, "c.ts", "after the failure\n");
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(matches!(r.state, LoadState::Ready) && contents(r).contains("after the failure")));
}

#[gpui::test]
fn a_base_that_is_gone_is_said(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    git(&repo.path, &["branch", "-D", "main"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.shown.doc.is_some() && r.notice.is_some()));
}

#[gpui::test]
fn a_tab_that_could_not_be_read_is_once_it_can(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let late = tempfile::tempdir().unwrap();
    let path = late.path().canonicalize().unwrap();
    let spec = TabSpec { path: path.clone(), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, false, window, cx)));
    cx.run_until_parked();
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(matches!(r.state, LoadState::Failed(_))));
    git(&path, &["init", "-q"]);
    std::fs::write(path.join("a.ts"), "a\n").unwrap();
    git(&path, &["add", "-A"]);
    git(&path, &["commit", "-q", "-m", "first"]);
    std::fs::write(path.join("a.ts"), "b\n").unwrap();
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(matches!(r.state, LoadState::Ready) && contents(r) == "a\nb\n"));
}

#[gpui::test]
fn lines_added_above_in_the_same_file_leave_the_place(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "a.ts", 175)));
    let before = review.read_with(cx, |r, _| reading(r));
    let a = std::fs::read_to_string(repo.path.join("a.ts")).unwrap();
    write(&repo, "a.ts", &(lines(80, |i| format!("// extra {i}")) + &a));
    refresh(&review, cx);
    assert_eq!(review.read_with(cx, |r, _| reading(r)), before);
    // The line itself rewritten: what is around it stays.
    let next = review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let row = r.top_row() + 1;
        (doc.row_text(&doc.rows[row]).to_owned(), r.shown.layout.top(row) - r.scroll_y())
    });
    let a = std::fs::read_to_string(repo.path.join("a.ts")).unwrap();
    write(&repo, "a.ts", &("// one more\n".to_owned() + &a.replace(&format!("{}\n", before.0), "rewritten\n")));
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let row = (0..doc.rows.len()).find(|&i| doc.row_text(&doc.rows[i]) == next.0).unwrap();
        assert!((r.shown.layout.top(row) - r.scroll_y() - next.1).abs() < 0.5);
    });
}

#[gpui::test]
fn one_file_at_a_time_starts_where_it_was_read(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "a.ts", 175)));
    let before = review.read_with(cx, |r, _| reading(r));
    for on in [true, false] {
        ws.update(cx, |w, cx| w.set_one_file(on, cx));
        cx.run_until_parked();
        assert_eq!(review.read_with(cx, |r, _| reading(r)), before, "one file: {on}");
    }
}

#[gpui::test]
fn a_preset_asked_for_replaces_the_refs_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "main"));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().diff.files.is_empty()));
    let spec = TabSpec { path: repo.path.clone(), comparison: Some(Comparison::new(Preset::LocalBase)), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, false, true, window, cx)));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.loaded_spec, Some(DiffSpec::merge_base("main", "feature")));
        assert!(contents(r).contains("needle"));
    });
}

/// `dv open --preset P --file F` on an open tab, which reads the repository again when its
/// window comes up for it.
#[gpui::test]
fn a_preset_whose_refs_are_new_is_shown_at_the_file_asked_for(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "main"));
    let review = active(&ws, cx);
    git(&repo.path, &["remote", "add", "origin", "/nonexistent"]);
    git(&repo.path, &["update-ref", "refs/remotes/origin/main", "main"]);
    let spec = TabSpec { path: repo.path.clone(), comparison: Some(Comparison::new(Preset::RemoteBase)), ..TabSpec::default() };
    cx.update(|window, cx| {
        ws.update(cx, |w, cx| {
            w.open(spec, None, false, true, window, cx);
            w.active_review().cloned().unwrap().update(cx, |r, cx| r.show_file("a.ts".into(), Some(2), cx));
            w.refresh_tabs(cx);
        })
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let shown = r.loaded_spec.as_ref().unwrap();
        assert!(shown.base.ends_with("origin/main"), "{shown:?}");
        assert!(contents(r).contains("needle"));
        assert_eq!(r.notice, None, "the file is in the diff asked for");
    });
}

#[gpui::test]
fn commits_made_while_one_is_shown_are_listed(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    let before = review.read_with(cx, |r, _| contents(r));
    write(&repo, "a.ts", "base\nfourth\n");
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(subjects(r), ["change", "two", "three", "four"]);
        assert_eq!((r.shown.sel.clone(), r.selection.clone(), contents(r)), (nth(r, 1), nth(r, 1), before));
    });
    // Rewritten without it: there is nothing of it left to show.
    git(&repo.path, &["reset", "-q", "--hard", "HEAD~3"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), subjects(r)), (Selection::All, vec!["change".to_owned()])));
}

#[gpui::test]
fn a_refresh_overtaken_by_a_commit_shown_is_made_for_the_whole_later(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    write(&repo, "a.ts", "base\nfourth\n");
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    let held = hold("refresh");
    review.update(cx, |r, cx| r.refresh(cx));
    cx.run_until_parked();
    // A commit, shown before the refresh is done.
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    release(held, cx);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(subjects(r), ["change", "two", "three", "four"]);
        assert!(contents(r).contains("fourth"));
    });
}

#[gpui::test]
fn uncommitted_changes_committed_on_their_way_give_way_to_the_whole(cx: &mut TestAppContext) {
    let repo = commits_repo();
    write(&repo, "a.ts", "base\nuncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let held = hold("select");
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    refresh(&review, cx);
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.dirty, 0);
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::All, Selection::All));
        assert_eq!(subjects(r).last().map(String::as_str), Some("four"));
    });
}

/// With no file to show there is no list to wait for: these used to redraw without end.
#[gpui::test]
fn a_file_asked_for_where_no_file_is_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "main"));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.show_file("a.ts".into(), Some(2), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("Not in this diff: a.ts")));

    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.set_filter_for_script("nothing-like-this", window, cx)));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().order.is_empty()));
    review.update(cx, |r, cx| r.show_file("a.ts".into(), None, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.filter.text.is_empty() && r.current_file().is_some()));
}

// ---- reads that overlap, and what changes between them --------------------------------------

#[gpui::test]
fn a_line_asked_for_is_of_the_file_at_its_path_now(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "old\n".into(), "older\n".into())]);
    // Out of the index, and another file there: a deletion and an addition at one path.
    git(&repo.path, &["rm", "-q", "--cached", "a.ts"]);
    write(&repo, "a.ts", &lines(100, |i| format!("new {i}")));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.show_file("a.ts".into(), Some(90), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        assert_eq!(doc.diff.files.len(), 2);
        let file = doc.diff.files.iter().position(|f| f.new_path.as_deref() == Some("a.ts")).unwrap();
        let line = doc.diff.files[file].line_range().find(|&l| doc.diff.lines[l as usize].new_no == 90).unwrap();
        assert!(on_screen(r, doc.line_row(line).unwrap() as usize), "line 90 of the new a.ts is in view");
    });
}

#[gpui::test]
fn a_line_on_its_way_in_a_file_filtered_out_meanwhile(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update_in(cx, |r, window, cx| {
        r.show_file("b.ts".into(), Some(20), cx);
        r.set_filter_for_script("a.ts", window, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(!r.shown.doc.as_ref().unwrap().is_shown(file_index(r, "b.ts"))));
}

#[gpui::test]
fn a_line_on_its_way_doesnt_take_the_reader_back(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.show_file("b.ts".into(), Some(20), cx);
        r.show_file("a.ts".into(), Some(200), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "a.ts", 200))));
}

#[gpui::test]
fn a_commit_is_never_shown_as_another_one(cx: &mut TestAppContext) {
    // Commits left of two, and of three: nothing is at the place of the one shown, or another is.
    for (drop, shown, next) in [(2, 1, 0), (1, 0, 1)] {
        let repo = commits_repo();
        let (ws, cx) = open(cx, &repo.path);
        let review = active(&ws, cx);
        match drop {
            2 => git(&repo.path, &["reset", "-q", "--hard", "feature~2"]),
            _ => git(&repo.path, &["branch", "-f", "main", "feature~2"]),
        }
        let listing = hold("commits");
        refresh(&review, cx);
        review.update(cx, |r, cx| r.select(nth(r, shown), cx));
        cx.run_until_parked();
        let first = hold("select");
        review.update(cx, |r, cx| r.select(nth(r, next), cx));
        cx.run_until_parked();
        let second = hold("select");
        release(listing, cx);
        review.update(cx, |r, cx| {
            if let Selection::Commit(sha) = &r.shown.sel {
                let subject = r.subject_of(sha).unwrap();
                assert!(subject != "two" || contents(r).contains("temp"), "{subject}: {}", contents(r));
            }
            r.expand(0, 1, true, cx);
        });
        release(first, cx);
        second.send(()).ok();
        cx.run_until_parked();
    }
}

#[gpui::test]
fn an_older_list_of_commits_never_replaces_a_newer_one(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let older = hold("commits");
    refresh(&review, cx);
    write(&repo, "a.ts", "four\n");
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    refresh(&review, cx);
    release(older, cx);
    review.read_with(cx, |r, _| assert_eq!(subjects(r), ["change", "two", "three", "four"]));
}

#[gpui::test]
fn coming_back_while_a_comparison_loads_reads_it_again(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    write(&repo, "a.ts", "one\n");
    let loading = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("HEAD", false), cx));
    cx.run_until_parked();
    write(&repo, "a.ts", "two\n");
    refresh(&review, cx);
    release(loading, cx);
    review.read_with(cx, |r, _| assert!(contents(r).contains("two\n")));
}

#[gpui::test]
fn the_commits_listed_are_those_in_the_diff(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let loading = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    cx.run_until_parked();
    write(&repo, "a.ts", "one\n");
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    release(loading, cx);
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("needle"));
        assert_eq!(subjects(r), ["change", "two", "three"]);
        assert_eq!(commit_list(r).range_label, "main..feature");
    });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(subjects(r), ["change", "two", "three", "four"]));
}

#[gpui::test]
fn an_edit_around_the_hunks_is_shown_as_one(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let b = std::fs::read_to_string(repo.path.join("b.ts")).unwrap();
    write(&repo, "b.ts", &b.replace("// line 20\n", "// edited\n"));
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    let kind = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        doc.diff.lines.iter().find(|l| doc.diff.line_text(l) == "// edited").map(|l| l.kind)
    };
    review.read_with(cx, |r, _| assert_eq!(kind(r), Some(dv_core::model::LineKind::Added)));
}

#[gpui::test]
fn lines_shown_around_the_hunks_are_current_after_a_commit_was_shown(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    git(&repo.path, &["checkout", "-q", "main"]);
    let b = std::fs::read_to_string(repo.path.join("b.ts")).unwrap();
    write(&repo, "b.ts", &b.replace("// line 20", "// changed on both"));
    git(&repo.path, &["commit", "-q", "-am", "both"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["merge", "-q", "--no-edit", "main"]);
    refresh(&review, cx);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_ne!(shown_line(r, 20).as_deref(), Some("// line 20")));
}

#[gpui::test]
fn lines_that_could_not_be_shown_are_once_they_can(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, _| r.shown.file_texts.insert(file_index(r, "b.ts"), crate::context::FileText::Failed));
    refresh(&review, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// line 20")));
}

#[gpui::test]
fn a_file_asked_for_without_a_comparison_is_found_in_the_default_one(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "main"));
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("a.ts".into()), line: Some(4), ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 1, "the same tab");
    active(&ws, cx).read_with(cx, |r, _| assert!(contents(r).contains("needle") && r.notice.is_none()));
}

/// The comparison there is read again when its tab is shown: what is asked for is looked for in
/// that read, not in the one before.
#[gpui::test]
fn a_file_asked_for_is_looked_for_in_the_comparison_read_again(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    std::fs::write(repo.path.join("a.ts"), "base\nedited now\n").unwrap();
    active(&ws, cx).update(cx, |r, _| r.stale = true);
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("a.ts".into()), line: Some(2), ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| {
        assert!(contents(r).contains("edited now"), "{}", contents(r));
        assert!(r.notice.is_none() && r.pending_target.is_none());
    });
}

/// A comparison asked for after a file is what is shown, whatever was asked for before.
#[gpui::test]
fn a_comparison_asked_for_after_a_file_is_what_is_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let held = hold("diff");
    active(&ws, cx).update(cx, |r, cx| r.load_doc(DiffSpec::direct("main", "main"), cx));
    let ask = |compare, file: Option<&str>| dv_cli::OpenRequest { path: Some(repo.path.clone()), compare, file: file.map(str::to_owned), line: file.map(|_| 2), ..Default::default() };
    let range = dv_cli::Compare::Range { base: "main".into(), target: Some("main".into()), direct: true };
    ws.update_in(cx, |w, window, cx| w.handle_request(ask(dv_cli::Compare::Default, Some("a.ts")), window, cx));
    ws.update_in(cx, |w, window, cx| w.handle_request(ask(range, None), window, cx));
    release(held, cx);
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!(r.loaded_spec, Some(DiffSpec::direct("main", "main")));
        assert!(r.pending_target.is_none());
    });
}

/// A preset picked after a file was asked for is what is shown, though the file isn't in it.
#[gpui::test]
fn a_preset_picked_after_a_file_was_asked_for_is_what_is_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let held = hold("diff");
    active(&ws, cx).update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "main"), cx));
    cx.run_until_parked();
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("a.ts".into()), line: Some(2), ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    let second = hold("diff");
    cx.press("alt-1");
    cx.run_until_parked();
    release(second, cx);
    release(held, cx);
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!(r.loaded_spec, Some(DiffSpec::working_tree("HEAD", false)));
        assert!(r.pending_target.is_none());
    });
}

/// A preset asked for that may be there since the repository was read, and another asked for
/// before that read is done: the later one is shown.
#[gpui::test]
fn a_preset_asked_for_while_an_earlier_one_waits_for_the_repository_is_what_is_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    git(&repo.path, &["remote", "add", "origin", "https://example.invalid/r.git"]);
    git(&repo.path, &["update-ref", "refs/remotes/origin/main", "main"]);
    std::fs::write(repo.path.join("z.ts"), "wanted\n").unwrap();
    // As a request does, with the window already active.
    let ask = |preset, file: &str, cx: &mut VisualTestContext| {
        let req = dv_cli::OpenRequest {
            compare: dv_cli::Compare::Preset { preset, direct: false, swapped: false, wip: false },
            ..Default::default()
        };
        let spec = crate::requests::tab_spec(&req, repo.path.clone());
        ws.update_in(cx, |w, window, cx| w.open(spec, None, false, true, window, cx));
        active(&ws, cx).update(cx, |r, cx| {
            r.select(crate::commits_view::Selection::All, cx);
            r.show_file(file.into(), None, cx);
        });
        cx.run_until_parked();
    };
    let held = hold("info");
    ask(dv_core::compare::Preset::RemoteBase, "a.ts", cx);
    ask(dv_core::compare::Preset::Uncommitted, "z.ts", cx);
    release(held, cx);
    active(&ws, cx).read_with(cx, |r, _| {
        assert_eq!(r.loaded_spec, Some(DiffSpec::working_tree("HEAD", false)), "{:?}", r.notice);
        assert!(contents(r).contains("wanted") && r.notice.is_none(), "{:?}", r.notice);
    });
}

/// A file of the diff shown that grew since, asked for at a line it has only now, in a tab to be
/// read again: that line is shown, once read.
#[gpui::test]
fn a_line_asked_for_in_a_file_that_grew_is_shown_once_read_again(cx: &mut TestAppContext) {
    let repo = commits_repo();
    std::fs::write(repo.path.join("z.ts"), "one\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    std::fs::write(repo.path.join("z.ts"), lines(350, |i| format!("grown{i}"))).unwrap();
    active(&ws, cx).update(cx, |r, _| r.stale = true);
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("z.ts".into()), line: Some(280), ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| {
        assert!(r.pending_target.is_none() && r.notice.is_none(), "{:?}", r.notice);
        assert!(on_screen(r, row_of(r, "z.ts", 280)), "line 280 at {}, the view at {}", r.shown.layout.top(row_of(r, "z.ts", 280)), r.scroll_y());
    });
}

/// A file that came while the diff was read, asked for before the read queued after it: looked
/// for in that read, which has it.
#[gpui::test]
fn a_file_asked_for_is_looked_for_in_the_read_queued_after_the_one_on_its_way(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let held = hold("diff");
    review.update(cx, |r, cx| r.reload(cx));
    cx.run_until_parked();
    std::fs::write(repo.path.join("z.ts"), "wanted\n").unwrap();
    review.update(cx, |r, cx| {
        r.refresh_diff(cx);
        r.show_file_anywhere("z.ts".into(), None, cx);
    });
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.loaded_spec, Some(DiffSpec::working_tree("main", false)), "{:?}", r.notice);
        assert!(r.pending_target.is_none() && r.notice.is_none(), "{:?}", r.notice);
        assert!(contents(r).contains("wanted"));
    });
}

/// A file asked for with another comparison while the one shown is read again: shown once that
/// comparison is, not once the read of the one before is done.
#[gpui::test]
fn a_file_asked_for_with_another_comparison_isnt_held_up_by_a_refresh_of_the_one_before(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let held = hold("refresh");
    review.update(cx, |r, cx| r.refresh_diff(cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        r.set_explicit(DiffSpec::direct("main", "feature"), cx);
        r.show_file("a.ts".into(), Some(2), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.loaded_spec, Some(DiffSpec::direct("main", "feature")));
        assert!(r.pending_target.is_none() && r.notice.is_none(), "{:?} {:?}", r.pending_target, r.notice);
    });
    release(held, cx);
}

/// A file asked for without a comparison, in a tab whose comparison can't be read: it is looked
/// for in the default one.
#[gpui::test]
fn a_file_asked_for_in_a_comparison_that_failed_is_found_in_the_default_one(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let range = dv_cli::Compare::Range { base: "main".into(), target: Some("missing".into()), direct: true };
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), compare: range, ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    assert!(active(&ws, cx).read_with(cx, |r, _| matches!(r.state, crate::review::LoadState::Failed(_))));
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("a.ts".into()), line: Some(2), ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| {
        assert!(r.shown.doc.is_some() && contents(r).contains("needle"));
        assert!(r.pending_target.is_none());
    });
}

/// A refresh that comes while a commit is being opened, which is given up for all changes
/// before it is shown: those are read again.
#[gpui::test]
fn a_refresh_that_comes_while_a_commit_given_up_was_opened_is_shown(cx: &mut TestAppContext) {
    use crate::commits_view::Selection;
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into())]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    std::fs::write(repo.path.join("z.ts"), "just added\n").unwrap();
    let incoming = hold("refresh");
    refresh(&review, cx);
    let pick = |sel, cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.select(sel, cx));
        cx.run_until_parked();
    };
    pick(nth_of(&review, cx, 0), cx);
    pick(Selection::All, cx);
    let opening = hold("select");
    pick(nth_of(&review, cx, 0), cx);
    release(incoming, cx);
    assert_eq!(review.read_with(cx, |r, _| (r.shown.sel.clone(), r.selection.clone())), (Selection::All, nth_of(&review, cx, 0)));
    pick(Selection::All, cx);
    release(opening, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::All, Selection::All));
        assert!(contents(r).contains("just added"), "{}", contents(r));
    });
}

/// Back to all of the changes before a refresh of them came: they are the ones read then.
#[gpui::test]
fn a_refresh_that_comes_once_all_is_shown_again_is_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    std::fs::write(repo.path.join("later.ts"), "later\n").unwrap();
    git(&repo.path, &["add", "later.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "later"]);
    let held = hold("refresh");
    refresh(&review, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.sel, Selection::All);
        assert!(contents(r).contains("later"), "{}", contents(r));
    });
}

/// A deleted file picked to open in a tab of its own, once the diff was read again meanwhile: as it
/// was.
#[gpui::test]
fn a_deleted_file_picked_while_the_diff_is_read_again_opens_as_it_was(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into()), ("legacy.ts", "legacy\n".into(), "legacy\n".into())]);
    git(&repo.path, &["rm", "-q", "legacy.ts"]);
    git(&repo.path, &["commit", "-q", "-m", "drop legacy"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("cmd-p");
    cx.simulate_input("legacy");
    cx.run_until_parked();
    write(&repo, "a.ts", "base\nfirst\nmore\n");
    git(&repo.path, &["commit", "-q", "-am", "more"]);
    refresh(&review, cx);
    assert!(review.read_with(cx, |r, _| r.palette.is_some()));
    cx.press("cmd-enter");
    cx.run_until_parked();
    let tab = active(&ws, cx);
    tab.read_with(cx, |r, _| assert_eq!((r.file.as_ref().map(|f| f.path.as_str()), contents(r).as_str()), (Some("legacy.ts"), "legacy\n")));
}

/// A file picked while the diff is read again is gone to in the one read.
#[gpui::test]
fn a_file_picked_while_the_diff_is_read_again_is_gone_to(cx: &mut TestAppContext) {
    let files = ["a.ts", "b.ts", "c.ts"].map(|n| (n, format!("{n}\n"), format!("{n}\nchanged\n")));
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.press("cmd-p");
    cx.simulate_input("c.ts");
    cx.run_until_parked();
    write(&repo, "b.ts", "b.ts\nchanged\nmore\n");
    git(&repo.path, &["commit", "-q", "-am", "more"]);
    refresh(&review, cx);
    cx.press("enter");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let at = r.current_file().map(|f| r.shown.doc.as_ref().unwrap().diff.files[f].path().to_owned());
        assert_eq!(at.as_deref(), Some("c.ts"));
    });
}

/// A revision confirmed, another one after it, and the first typed again: the answer for the first
/// doesn't confirm it.
#[gpui::test]
fn an_answer_for_a_revision_confirmed_before_doesnt_confirm_it_typed_again(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let before = review.read_with(cx, |r, _| r.spec());
    review.update_in(cx, |r, window, cx| r.open_ref_picker(crate::ref_picker::PickSide::Base, window, cx));
    cx.run_until_parked();
    let first = hold("revision");
    cx.simulate_input("HEAD~1");
    cx.press("enter");
    cx.run_until_parked();
    let second = hold("revision");
    cx.press("cmd-a");
    cx.simulate_input("HEAD~2");
    cx.press("enter");
    cx.run_until_parked();
    // Typed again, not confirmed.
    cx.press("cmd-a");
    cx.simulate_input("HEAD~1");
    release(first, cx);
    release(second, cx);
    review.read_with(cx, |r, _| assert_eq!((r.ref_picker.is_some(), r.spec()), (true, before)));
}

/// Fetch is of the remote of what is compared, and the note says when that remote was fetched,
/// of several too: `FETCH_HEAD` names those of the last fetch.
#[gpui::test]
fn the_remote_fetched_is_that_of_what_is_compared(cx: &mut TestAppContext) {
    let repo = commits_repo();
    for remote in ["origin", "fork"] {
        git(&repo.path, &["remote", "add", remote, &format!("../nowhere-{remote}")]);
        git(&repo.path, &["update-ref", &format!("refs/remotes/{remote}/feature"), "feature"]);
    }
    // `fork` alone is its default branch, as git reads it.
    git(&repo.path, &["symbolic-ref", "refs/remotes/fork/HEAD", "refs/remotes/fork/feature"]);
    // Fetched last two days ago, from fork.
    let fetch_head = repo.path.join(".git/FETCH_HEAD");
    std::fs::write(&fetch_head, "0000000000000000000000000000000000000000\t\tbranch 'feature' of ../nowhere-fork\n").unwrap();
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400 + 600);
    std::fs::File::options().write(true).open(&fetch_head).unwrap().set_modified(then).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    for target in ["fork/feature", "fork"] {
        let range = dv_cli::Compare::Range { base: "main".into(), target: Some(target.into()), direct: true };
        let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), compare: range, ..Default::default() };
        ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
        cx.run_until_parked();
        let review = active(&ws, cx);
        review.read_with(cx, |r, _| {
            assert_eq!(r.fetch_remote().as_deref(), Some("fork"), "{target}");
            assert_eq!(r.fetch_note(), "Fetched 2 days ago");
        });
    }
}

/// A fetch says what it changed in the remote's branches.
#[gpui::test]
fn a_fetch_says_what_it_changed(cx: &mut TestAppContext) {
    let repo = commits_repo();
    git(&repo.path, &["remote", "add", "origin", &repo.path.display().to_string()]);
    for b in ["gone", "moved"] {
        git(&repo.path, &["branch", b, "main"]);
    }
    git(&repo.path, &["fetch", "-q", "origin"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let fetch = |cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.fetch(cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| (r.notice.clone().unwrap_or_default().to_string(), r.fetch_note()))
    };
    assert_eq!(fetch(cx), ("Fetched origin: nothing new".to_owned(), "Fetched just now".to_owned()));
    git(&repo.path, &["branch", "-D", "gone"]);
    git(&repo.path, &["branch", "-f", "moved", "feature"]);
    git(&repo.path, &["branch", "new", "main"]);
    assert_eq!(fetch(cx).0, "Fetched origin: 1 updated, 1 new, 1 pruned");
}

#[gpui::test]
fn a_failed_fetch_says_why(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let gone = repo.path.join("no-such-remote.git");
    git(&repo.path, &["remote", "add", "origin", &gone.display().to_string()]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.fetch(cx));
    cx.run_until_parked();
    let said = review.read_with(cx, |r, _| r.notice.clone().unwrap_or_default().to_string());
    assert_eq!(said, format!("Fetch failed: '{}' does not appear to be a git repository", gone.display()));
}

/// A fetch that failed, then one from a terminal that didn't: the failure isn't said any more.
#[gpui::test]
fn a_fetch_made_since_one_failed_ends_its_note(cx: &mut TestAppContext) {
    let repo = commits_repo();
    git(&repo.path, &["remote", "add", "origin", &repo.path.join("no-such-remote.git").display().to_string()]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.fetch(cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.fetch_note().starts_with("Fetch failed"), "{}", r.fetch_note()));
    git(&repo.path, &["remote", "set-url", "origin", &repo.path.display().to_string()]);
    git(&repo.path, &["fetch", "-q", "origin"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(r.fetch_note(), "Fetched just now"));
}

/// A fetch in one tab: the others of its repository have it once they are shown.
#[gpui::test]
fn a_fetch_in_one_tab_is_known_in_the_others(cx: &mut TestAppContext) {
    let repo = commits_repo();
    git(&repo.path, &["remote", "add", "origin", &repo.path.display().to_string()]);
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    let second = ws.update_in(cx, |w, window, cx| {
        let tab = w.make_review(first.read(cx).tab_spec(cx), true, window, cx);
        w.tabs.push(tab.clone());
        w.activate(1, window, cx);
        tab
    });
    cx.run_until_parked();
    second.read_with(cx, |r, _| assert_eq!(r.fetch_note(), "Never fetched"));
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    first.update(cx, |r, cx| r.fetch(cx));
    cx.run_until_parked();
    ws.update_in(cx, |w, window, cx| w.activate(1, window, cx));
    cx.run_until_parked();
    second.read_with(cx, |r, _| assert_eq!(r.fetch_note(), "Fetched just now"));
}

/// A remote's branch compared with a local one, or the working tree: Fetch fetches that remote.
#[gpui::test]
fn the_remote_fetched_is_that_of_a_base_it_has(cx: &mut TestAppContext) {
    let repo = commits_repo();
    for remote in ["origin", "fork"] {
        git(&repo.path, &["remote", "add", remote, &format!("../nowhere-{remote}")]);
        git(&repo.path, &["update-ref", &format!("refs/remotes/{remote}/main"), "main"]);
    }
    git(&repo.path, &["branch", "-q", "-u", "origin/main", "feature"]);
    let (ws, cx) = open(cx, &repo.path);
    for target in [None, Some("feature")] {
        let range = dv_cli::Compare::Range { base: "fork/main".into(), target: target.map(Into::into), direct: false };
        let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), compare: range, ..Default::default() };
        ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
        cx.run_until_parked();
        let review = active(&ws, cx);
        review.read_with(cx, |r, _| assert_eq!(r.fetch_remote().as_deref(), Some("fork"), "{target:?}"));
    }
}

/// A tab on `feature` with its uncommitted changes.
fn feature_with_its_changes(repo: &Fixture, cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Entity<Review> {
    let range = dv_cli::Compare::Range { base: "main".into(), target: None, direct: false };
    let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), branch: Some("feature".into()), compare: range, ..Default::default() };
    ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
    cx.run_until_parked();
    active(ws, cx)
}

/// Back to uncommitted changes of a branch that is checked out elsewhere by then: those of the
/// checkout there aren't the branch's.
#[gpui::test]
fn back_to_uncommitted_changes_of_a_branch_checked_out_no_more_isnt_taken(cx: &mut TestAppContext) {
    let repo = commits_repo();
    std::fs::write(repo.path.join("z.ts"), "uncommitted\n").unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let review = feature_with_its_changes(&repo, cx, &ws);
    let pick = |sel: Selection, cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| {
            cx.emit(crate::review::ReviewEvent::Jump(r.look()));
            r.select(sel, cx);
        });
        cx.run_until_parked();
    };
    pick(Selection::Wip, cx);
    assert_eq!(review.read_with(cx, |r, _| r.shown.sel.clone()), Selection::Wip);
    pick(Selection::All, cx);
    git(&repo.path, &["checkout", "-q", "main"]);
    refresh(&review, cx);
    cx.press("cmd-[");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_ne!(r.shown.sel, Selection::Wip));
}

/// The working tree picked for a branch checked out elsewhere since the picker opened isn't taken.
#[gpui::test]
fn the_working_tree_of_a_branch_checked_out_no_more_isnt_taken(cx: &mut TestAppContext) {
    use crate::ref_picker::{Item, PickSide};
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = feature_with_its_changes(&repo, cx, &ws);
    review.update_in(cx, |r, window, cx| r.open_ref_picker(PickSide::Target, window, cx));
    cx.run_until_parked();
    git(&repo.path, &["checkout", "-q", "main"]);
    refresh(&review, cx);
    let tree = review.read_with(cx, |r, _| r.ref_picker.as_ref().and_then(|p| p.items.iter().position(|i| matches!(i, Item::WorkingTree))));
    if let Some(ix) = tree {
        review.update_in(cx, |r, window, cx| r.confirm_picker(Some(ix), window, cx));
        cx.run_until_parked();
    }
    review.read_with(cx, |r, _| assert_ne!(r.spec().map(|s| s.target), Some(dv_core::Target::WorkingTree)));
}

#[gpui::test]
fn asking_for_the_comparison_shown_leaves_its_commit(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.pick_preset(Preset::LocalBase, cx));
    cx.run_until_parked();
    let preset = dv_cli::Compare::Preset { preset: Preset::LocalBase, direct: false, swapped: false, wip: false };
    for compare in [preset, dv_cli::Compare::Default] {
        review.update(cx, |r, cx| r.select(nth(r, 0), cx));
        cx.run_until_parked();
        let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("a.ts".into()), line: Some(4), compare, ..Default::default() };
        ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
        cx.run_until_parked();
        active(&ws, cx).read_with(cx, |r, _| assert!(r.shown.sel == Selection::All && contents(r).contains("needle")));
    }
}

#[gpui::test]
fn a_revision_checked_for_what_was_typed_before_changes_nothing(cx: &mut TestAppContext) {
    use crate::ref_picker::PickSide;
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let checking = hold("revision");
    review.update_in(cx, |r, window, cx| r.open_ref_picker(PickSide::Target, window, cx));
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| {
        r.set_picker_text("HEAD~1", window, cx);
        r.confirm_picker(None, window, cx);
    });
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| r.set_picker_text("HEAD~2", window, cx));
    release(checking, cx);
    review.read_with(cx, |r, _| assert!(r.ref_picker.is_some() && !contents(r).contains("temp")));
}

#[gpui::test]
fn a_revision_checked_for_a_closed_picker_changes_nothing(cx: &mut TestAppContext) {
    use crate::ref_picker::PickSide;
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let checking = hold("revision");
    review.update_in(cx, |r, window, cx| r.open_ref_picker(PickSide::Target, window, cx));
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| {
        r.set_picker_text("HEAD~1", window, cx);
        r.confirm_picker(None, window, cx);
    });
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| {
        r.close_ref_picker(window, cx);
        r.open_ref_picker(PickSide::Base, window, cx);
    });
    cx.run_until_parked();
    release(checking, cx);
    review.read_with(cx, |r, _| assert!(r.ref_picker.is_some() && !contents(r).contains("temp")));
}

#[gpui::test]
fn the_repositories_are_listed_when_the_first_tab_is_gone(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let dir = repo.path.join(".git/dv-state");
    crate::persist::TEST_DIR.set(Some(dir.clone()));
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::settings::init(cx);
        crate::actions::bind(cx);
    });
    let state = State {
        repos: vec![crate::persist::RepoState { path: repo.path.clone(), color: 1, collapsed: false }],
        tabs: vec![TabSpec { path: repo.path.join("gone"), last: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() }],
        ..State::default()
    };
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new(state, None, window, cx));
    cx.run_until_parked();
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(matches!(r.state, LoadState::Failed(_))));
    ws.read_with(cx, |w, _| assert!(!w.repos[0].features(0).is_empty()));
}

#[gpui::test]
fn one_file_at_a_time_is_the_same_file_after_a_commit(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    review.update(cx, |r, cx| r.show_file("src/c.ts".into(), Some(80), cx));
    cx.run_until_parked();
    let before = review.read_with(cx, |r, _| reading(r));
    for to in [nth_of(&review, cx, 0), Selection::All] {
        review.update(cx, |r, cx| r.select(to, cx));
        cx.run_until_parked();
    }
    review.read_with(cx, |r, _| assert_eq!((r.current_file(), reading(r)), (Some(file_index(r, "src/c.ts")), before)));
}

#[gpui::test]
fn a_file_open_already_is_read_again_when_it_is_opened(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.open_file(0, Some(4), cx));
    cx.run_until_parked();
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    write(&repo, "a.ts", "four\n");
    git(&repo.path, &["commit", "-q", "-am", "four"]);
    refresh(&review, cx);
    review.update(cx, |r, cx| r.open_file(0, Some(1), cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(contents(r), "four\n"));
}

#[gpui::test]
fn a_file_opened_is_as_the_diff_read_it_though_its_branch_moved_on(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    write(&repo, "a.ts", "moved on\n");
    git(&repo.path, &["commit", "-q", "-am", "later"]);
    review.update(cx, |r, cx| r.open_file(0, None, cx));
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(contents(r), "base\nfirst\nsecond\nneedle\n"));
}

/// Opened again from the diff, in the tab it has: as the diff read it, though its branch moved on.
#[gpui::test]
fn a_file_opened_again_is_as_the_diff_read_it_though_its_branch_moved_on(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.open_whole(0, None, true, cx));
    cx.run_until_parked();
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    write(&repo, "a.ts", "moved on\n");
    git(&repo.path, &["commit", "-q", "-am", "later"]);
    review.update(cx, |r, cx| r.open_whole(0, None, true, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 2, "the tab it has");
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(contents(r), "base\nfirst\nsecond\nneedle\n"));
}

/// Its tab restored and not shown yet: opened from the diff, it starts as the diff read it.
#[gpui::test]
fn a_file_opened_in_its_tab_not_shown_yet_is_as_the_diff_read_it(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let version = review.read_with(cx, |r, _| r.version(false).unwrap());
    let spec = TabSpec { path: repo.path.clone(), file: Some(crate::file_tab::FileRef { path: "a.ts".into(), version }), ..TabSpec::default() };
    let restored = ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    write(&repo, "a.ts", "moved on\n");
    git(&repo.path, &["commit", "-q", "-am", "later"]);
    review.update(cx, |r, cx| r.open_whole(0, None, true, cx));
    cx.run_until_parked();
    assert!(active(&ws, cx) == restored, "the tab it has");
    restored.read_with(cx, |r, _| assert_eq!(contents(r), "base\nfirst\nsecond\nneedle\n"));
}

/// Opened again from the diff while its tab reads the repository again: that read, coming
/// after, doesn't take it to where its branch is now.
#[gpui::test]
fn a_file_opened_again_while_its_tab_reads_the_repository_stays_as_the_diff_read_it(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.open_whole(0, None, true, cx));
    cx.run_until_parked();
    let file = active(&ws, cx);
    write(&repo, "a.ts", "moved on\n");
    git(&repo.path, &["commit", "-q", "-am", "later"]);
    let held = hold("info");
    refresh(&file, cx);
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.run_until_parked();
    review.update(cx, |r, cx| r.open_whole(0, None, true, cx));
    cx.run_until_parked();
    assert!(active(&ws, cx) == file, "the tab it has");
    release(held, cx);
    file.read_with(cx, |r, _| assert_eq!(contents(r), "base\nfirst\nsecond\nneedle\n"));
}

/// A file of a commit shown, opened while another comparison loads: of that commit.
#[gpui::test]
fn a_file_opened_from_a_commit_while_another_comparison_loads_is_of_that_commit(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    let held = hold("diff");
    review.update(cx, |r, cx| {
        r.load_doc(DiffSpec::direct("main", "main"), cx);
        r.open_file(0, None, cx);
    });
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(contents(r), "base\nfirst\n"));
    release(held, cx);
}

/// Lines hidden around a commit's change, shown while another comparison loads: of that commit.
#[gpui::test]
fn lines_shown_around_a_commit_while_another_comparison_loads_are_of_that_commit(cx: &mut TestAppContext) {
    let lines = |f: &dyn Fn(usize) -> String| (1..=200).map(|i| f(i) + "\n").collect::<String>();
    let changed = lines(&|i| if i == 100 { "changed100".into() } else { format!("l{i}") });
    let repo = Fixture::new(&[("b.ts", lines(&|i| format!("l{i}")), changed.clone())]);
    write(&repo, "b.ts", &changed.replace("\nl10\n", "\nmoved10\n"));
    git(&repo.path, &["commit", "-q", "-am", "later"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    let held = hold("diff");
    review.update(cx, |r, cx| {
        r.load_doc(DiffSpec::direct("main", "main"), cx);
        r.expand(0, 0, true, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let text = contents(r);
        assert!(text.contains("\nl10\n") && !text.contains("moved10"), "{text}");
    });
    release(held, cx);
}

/// Lines hidden around uncommitted changes, shown while another comparison loads: compared with
/// the commit the changes are on, not with the comparison's base.
#[gpui::test]
fn lines_shown_around_uncommitted_changes_while_another_comparison_loads_are_of_them(cx: &mut TestAppContext) {
    let base = (1..=150).map(|i| format!("line{i}\n")).collect::<String>();
    let feature = base.replace("line10\n", "committed10\n");
    let repo = Fixture::new(&[("a.ts", base, feature.clone())]);
    write(&repo, "a.ts", &feature.replace("line100\n", "wip100\n"));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    let held = hold("diff");
    review.update(cx, |r, cx| {
        r.set_explicit(DiffSpec::direct("main", "main"), cx);
        r.expand(file_index(r, "a.ts"), 0, true, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(contents(r).contains("committed10"), "{:?}", r.notice));
    release(held, cx);
}

#[gpui::test]
fn a_file_opened_while_another_comparison_loads_is_of_the_diff_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let held = hold("diff");
    review.update(cx, |r, cx| {
        r.load_doc(DiffSpec::direct("main", "main"), cx);
        r.open_file(0, None, cx);
    });
    cx.run_until_parked();
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(contents(r), "base\nfirst\nsecond\nneedle\n"));
    release(held, cx);
}

/// A file's text isn't kept: each click shows its lines as they are in the version of the diff.
#[gpui::test]
fn each_click_for_more_lines_reads_the_file_again(cx: &mut TestAppContext) {
    let base = lines(100, |i| format!("// line {i}"));
    let repo = Fixture::new(&[("a.ts", "a\n".into(), "b\n".into()), ("b.ts", base.clone(), base.clone())]);
    write(&repo, "b.ts", &base.replace("// line 5\n", "// new 5\n").replace("// line 95\n", "// new 95\n"));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    let more = |cx: &mut VisualTestContext| {
        review.update(cx, |r, cx| r.expand(0, 1, false, cx));
        cx.run_until_parked();
    };
    more(cx);
    review.read_with(cx, |r, _| assert_eq!((shown_line(r, 80).is_some(), shown_line(r, 60)), (true, None)));
    // Changed where nothing is shown yet: not shown as if it belonged to this diff.
    let now = std::fs::read_to_string(repo.path.join("b.ts")).unwrap().replace("// line 60\n", "// other 60\n");
    write(&repo, "b.ts", &now);
    more(cx);
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("// other 60"), "read again, it is part of the diff");
        assert_ne!(shown_line(r, 60).as_deref(), Some("// line 60"));
    });
}

#[gpui::test]
fn going_to_hidden_lines_again_and_again(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    for no in [12, 28, 12, 20, 400] {
        review.update(cx, |r, cx| r.go_to_line(file_index(r, "b.ts"), no, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| {
            assert_eq!(shown_line(r, no), (no <= 40).then(|| format!("// line {no}")));
            let (doc, b) = (r.shown.doc.as_ref().unwrap(), file_index(r, "b.ts"));
            let line = doc.lines_of(b).find(|&l| doc.diff.lines[l as usize].new_no == no);
            match line {
                Some(l) => assert!(on_screen(r, doc.line_row(l).unwrap() as usize), "{no}"),
                None => assert_eq!(r.current_file(), Some(b), "it has no such line"),
            }
        });
    }
}

#[gpui::test]
fn a_renamed_file_keeps_the_readers_place(cx: &mut TestAppContext) {
    let base = lines(3_000, |i| format!("// line {i}"));
    let edit = |t: &str| lines(3_000, |i| if i % 5 == 0 { format!("// {t} {i}") } else { format!("// line {i}") });
    let small = lines(30, |i| format!("const c{i} = {i};"));
    let repo = Fixture::new(&[("big.ts", base, edit("new")), ("c.ts", small.clone(), small.replace("c7 ", "seven "))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Long files are folded to a card: opened, and the other one folded.
    review.update(cx, |r, cx| {
        if r.shown.doc.as_ref().unwrap().display(file_index(r, "big.ts")) == dv_core::doc::FileDisplay::Card {
            r.toggle_card(file_index(r, "big.ts"), cx);
        }
        r.toggle_fold(file_index(r, "c.ts"), cx);
    });
    cx.run_until_parked();
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "big.ts", 2_000)) - 150.);
    let reading = |r: &Review| {
        let doc = r.shown.doc.as_ref().unwrap();
        (doc.row_text(&doc.rows[r.top_row()]).to_owned(), r.shown.layout.top(r.top_row()) - r.scroll_y())
    };
    let before = review.read_with(cx, |r, _| reading(r));
    assert!(before.0.contains("line") || before.0.contains("new"), "{before:?}");
    for (from, to) in [(["big.ts", "c.ts"], ["moved/large.ts", "d.ts"]), (["moved/large.ts", "d.ts"], ["big.ts", "e.ts"])] {
        std::fs::create_dir_all(repo.path.join("moved")).unwrap();
        git(&repo.path, &["mv", from[0], to[0]]);
        git(&repo.path, &["mv", from[1], to[1]]);
        git(&repo.path, &["commit", "-q", "-m", "renamed"]);
        refresh(&review, cx);
        review.read_with(cx, |r, _| {
            assert_eq!(r.shown.doc.as_ref().unwrap().diff.files[r.current_file().unwrap()].path(), to[0]);
            assert_eq!(reading(r), before);
            assert!(r.shown.doc.as_ref().unwrap().is_folded(file_index(r, to[1])));
        });
    }
}

/// The output of `git` in `dir`, trimmed.
fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[gpui::test]
fn the_working_tree_is_left_out_while_another_branch_is_checked_out(cx: &mut TestAppContext) {
    let repo = commits_repo();
    crate::persist::TEST_DIR.set(Some(repo.path.join(".git/dv-state")));
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::settings::init(cx);
        crate::actions::bind(cx);
    });
    let comparison = Comparison { include_wip: true, ..Comparison::new(Preset::LocalBase) };
    let spec = TabSpec { path: repo.path.clone(), branch: Some("feature".into()), comparison: Some(comparison), ..TabSpec::default() };
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new(State::default(), Some(spec), window, cx));
    cx.run_until_parked();
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(r.cmp.include_wip && r.cmp.can_include_wip(&r.subject.as_ref().unwrap().ref_context())));
    git(&repo.path, &["checkout", "-q", "main"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(!r.cmp.include_wip && r.cmp.can_swap(), "nothing to include, and it can be swapped"));
    git(&repo.path, &["checkout", "-q", "feature"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.cmp.include_wip && r.spec().unwrap().target == dv_core::Target::WorkingTree));
}

#[gpui::test]
fn fetch_takes_the_remote_of_the_branch_reviewed(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nmore\n".into())]);
    let remotes = tempfile::tempdir().unwrap();
    for name in ["origin", "fork"] {
        let bare = remotes.path().join(name);
        git(remotes.path(), &["clone", "-q", "--bare", repo.path.to_str().unwrap(), bare.to_str().unwrap()]);
        git(&repo.path, &["remote", "add", name, bare.to_str().unwrap()]);
        git(&repo.path, &["fetch", "-q", name]);
    }
    git(&repo.path, &["checkout", "-q", "main"]);
    git(&repo.path, &["branch", "-q", "-u", "origin/main", "main"]);
    git(&repo.path, &["branch", "-q", "-u", "fork/feature", "feature"]);
    // Both remotes move on.
    let moved: Vec<String> = ["origin", "fork"]
        .iter()
        .map(|name| {
            let bare = remotes.path().join(name);
            let sha = git_out(&bare, &["commit-tree", "-p", "feature", "-m", name, "feature^{tree}"]);
            git(&bare, &["update-ref", "refs/heads/feature", &sha]);
            sha
        })
        .collect();
    crate::persist::TEST_DIR.set(Some(repo.path.join(".git/dv-state")));
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::settings::init(cx);
        crate::actions::bind(cx);
    });
    let spec = TabSpec { path: repo.path.clone(), branch: Some("feature".into()), ..TabSpec::default() };
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new(State::default(), Some(spec), window, cx));
    cx.run_until_parked();
    let review = active(&ws, cx);
    assert_eq!(review.read_with(cx, |r, _| r.subject.as_ref().map(|s| s.remote.clone())).as_deref(), Some("fork"));
    review.update(cx, |r, cx| r.fetch(cx));
    cx.run_until_parked();
    assert_eq!(git_out(&repo.path, &["rev-parse", "refs/remotes/fork/feature"]), moved[1], "fork fetched");
    assert_ne!(git_out(&repo.path, &["rev-parse", "refs/remotes/origin/feature"]), moved[0], "origin left alone");
}

/// Read again with nothing changed, only the repository is: not the diff, nor what goes with it.
#[gpui::test]
fn what_has_not_changed_is_not_read_again(cx: &mut TestAppContext) {
    let repo = commits_repo();
    write(&repo, "a.ts", "base\nuncommitted\n");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let diffs = |cx: &mut VisualTestContext| {
        refresh(&review, cx);
        review.read_with(cx, |r, _| (r.diff_reads, contents(r).contains("uncommitted"), r.is_reading()))
    };
    // The first was read beside the repository.
    let (first, ..) = diffs(cx);
    assert_eq!([diffs(cx), diffs(cx)], [(first, true, false); 2]);
    // Its comments can be others all the same.
    comments::store(&repo).add(&dv_core::comments::NewThread {
        branch: "feature",
        commit: &dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "HEAD").unwrap().unwrap(),
        uncommitted: false,
        path: "a.ts",
        side: dv_core::comments::Side::New,
        start: 1,
        end: 1,
        text: "Why?",
        content: b"base\nuncommitted\n",
    }).unwrap();
    assert_eq!(diffs(cx), (first, true, false));
    review.read_with(cx, |r, _| assert_eq!(r.comments.shown.len(), 1));
    write(&repo, "a.ts", "base\nuncommitted, too\n");
    assert_eq!(diffs(cx), (first + 1, true, false));
    review.read_with(cx, |r, _| assert!(contents(r).contains("too\n")));
    // A file written while its diff is read is looked at again.
    write(&repo, "a.ts", "base\nfirst uncommitted\n");
    let held = hold("refresh");
    refresh(&review, cx);
    write(&repo, "a.ts", "base\nsecond uncommitted\n");
    release(held, cx);
    assert_eq!(diffs(cx), (first + 3, true, false));
    review.read_with(cx, |r, _| assert!(contents(r).contains("second")));
}

/// The base changes a line that the branch doesn't, and the branch is moved onto it: the patch is the
/// same one, the lines around it aren't.
fn rebase(repo: &Fixture) {
    let now = std::fs::read_to_string(repo.path.join("b.ts")).unwrap();
    git(&repo.path, &["checkout", "-q", "main"]);
    let base = String::from_utf8(std::process::Command::new("git").arg("-C").arg(&repo.path).args(["show", "main:b.ts"]).output().unwrap().stdout).unwrap();
    assert!(now.contains("// line 20\n"));
    write(repo, "b.ts", &base.replace("// line 20\n", "// the base's\n"));
    git(&repo.path, &["commit", "-q", "-am", "the base's"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["rebase", "-q", "main"]);
}

#[gpui::test]
fn lines_asked_for_while_the_same_patch_is_read_are_of_the_files_now(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    rebase(&repo);
    let held = hold("refresh");
    refresh(&review, cx);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// line 20")));
    release(held, cx);
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// the base's")));
}

/// A file is still being read for the lines asked for: what changed is read again once it is there, not
/// again and again until then.
#[gpui::test]
fn a_changed_diff_waits_for_the_lines_asked_for(cx: &mut TestAppContext) {
    for moved in [false, true] {
        let repo = context_repo();
        let (ws, cx) = open(cx, &repo.path);
        let review = active(&ws, cx);
        let text = hold("text");
        review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
        cx.run_until_parked();
        if moved {
            rebase(&repo);
        } else {
            write(&repo, "c.ts", "one more\n");
            git(&repo.path, &["add", "-A"]);
            git(&repo.path, &["commit", "-q", "-m", "more"]);
        }
        let reads = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.diff_reads);
        let before = reads(cx);
        review.update(cx, |r, cx| r.refresh(cx));
        // Not until nothing is left to do: that may never be.
        for _ in 0..2000 {
            if !cx.executor().tick() {
                break;
            }
        }
        assert!(reads(cx) <= before + 1, "read {} times", reads(cx) - before);
        release(text, cx);
        assert!(reads(cx) <= before + 2, "read {} times", reads(cx) - before);
        review.read_with(cx, |r, _| {
            assert!(!r.is_reading() && r.shown.pending_reveals.is_empty());
            assert_eq!(shown_line(r, 20).as_deref(), Some(if moved { "// the base's" } else { "// line 20" }));
            assert_eq!(contents(r).contains("one more"), !moved);
        });
    }
}

/// A commit opened meanwhile doesn't do away with it.
#[gpui::test]
fn a_changed_diff_that_waits_is_read_once_it_is_gone_back_to(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let text = hold("text");
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    write(&repo, "c.ts", "one more\n");
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "more"]);
    refresh(&review, cx);
    review.update(cx, |r, cx| {
        assert!(r.shown.again_once_read);
        r.select(nth(r, 0), cx);
    });
    cx.run_until_parked();
    release(text, cx);
    review.update(cx, |r, cx| {
        assert_eq!(r.shown.sel, nth(r, 0));
        r.select(Selection::All, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(contents(r).contains("one more") && !r.is_reading()));
}

/// How many lines a file has isn't what it had in the version before.
#[gpui::test]
fn a_file_read_late_is_of_the_version_shown_by_then(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let lines_known = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| match r.shown.file_texts.get(&file_index(r, "b.ts")) {
            Some(&crate::context::FileText::Read { lines, .. }) => Some(lines),
            _ => None,
        })
    };
    let held = hold("text");
    review.update(cx, |r, cx| r.look_below(file_index(r, "b.ts"), cx));
    cx.run_until_parked();
    git(&repo.path, &["checkout", "-q", "main"]);
    write(&repo, "b.ts", &(lines(40, |i| format!("// line {i}")) + "more\nlines\n"));
    git(&repo.path, &["commit", "-q", "-am", "the base's"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["rebase", "-q", "main"]);
    let serial = review.read_with(cx, |r, _| r.shown.serial);
    refresh(&review, cx);
    release(held, cx);
    assert_eq!(review.read_with(cx, |r, _| r.shown.serial), serial, "the same patch");
    assert_ne!(lines_known(cx), Some(40));
    review.update(cx, |r, cx| r.look_below(file_index(r, "b.ts"), cx));
    cx.run_until_parked();
    assert_eq!(lines_known(cx), Some(42));
}

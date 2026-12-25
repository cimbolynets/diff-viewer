//! "Since your comments": what was changed after the user's comments, as one entry of the commits.

use super::comments::{comment_on, quit, repo, start_again, store, tell, threads};
use super::*;
use crate::commits_view::Selection;
use dv_core::comments::{NewThread, Reviewed, Side, now};
use dv_core::compare::Preset;
use dv_core::marks::View;

/// Changes line `no` of `path` to `text`, as an agent does; committed with `message`, if any.
fn change(repo: &Fixture, path: &str, no: usize, text: &str, message: Option<&str>) {
    let file = repo.path.join(path);
    let now: String = std::fs::read_to_string(&file).unwrap().lines().enumerate().map(|(i, l)| if i + 1 == no { format!("{text}\n") } else { format!("{l}\n") }).collect();
    std::fs::write(file, now).unwrap();
    if let Some(m) = message {
        git(&repo.path, &["commit", "-q", "-am", m]);
    }
}

fn tip(repo: &Fixture) -> String {
    dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "feature").unwrap().unwrap()
}

/// What the user wrote on feature, as it was then.
pub(super) fn leave(repo: &Fixture, path: &str, side: Side, (start, end): (u32, u32), text: &str) -> u32 {
    let content = dv_core::Repo::new(&repo.path).read_file(Some("feature"), path).unwrap().unwrap();
    let commit = tip(repo);
    let new = NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side, start, end, text, content: &content };
    store(repo).add_on(&new, Some(Reviewed { branch: "feature".into(), commit: commit.clone(), time: now() })).unwrap().id
}

/// The lines the diff shown adds, by file.
fn added(r: &Review) -> Vec<(String, Vec<String>)> {
    let d = &r.shown.doc.as_ref().unwrap().diff;
    let lines = |f: &dv_core::model::FileDiff| d.lines[f.line_range().start as usize..f.line_range().end as usize].iter().filter(|l| l.kind == dv_core::model::LineKind::Added).map(|l| d.line_text(l).to_owned()).collect();
    d.files.iter().map(|f| (f.path().to_owned(), lines(f))).collect()
}

fn one(path: &str, line: &str) -> Vec<(String, Vec<String>)> {
    vec![(path.into(), vec![line.into()])]
}

fn rows(r: &Review) -> Vec<Selection> {
    commit_list(r).rows.clone()
}

fn show_since(review: &Entity<Review>, cx: &mut VisualTestContext) {
    review.update(cx, |r, cx| r.select(Selection::Since, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, Selection::Since));
}

/// Writes `text` in the composer that is open, and sends it.
fn send(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
}

#[gpui::test]
fn what_an_agent_changed_after_the_comments_is_one_entry(cx: &mut TestAppContext) {
    let repo = repo();
    let start = tip(&repo);
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(rows(r), [Selection::All, nth(r, 0)], "nothing changed yet"));
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    change(&repo, "src/b.ts", 6, "fixed more", Some("fix more"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(rows(r), [Selection::All, Selection::Since, nth(r, 2), nth(r, 1), nth(r, 0)]));
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.sel, Selection::Since);
        assert_eq!(added(r), [("src/b.ts".to_owned(), vec!["fixed".to_owned(), "fixed more".to_owned()])]);
        assert_eq!(r.version(true).unwrap().rev.as_deref(), Some(&*start));
        assert_eq!(r.version(false).unwrap().rev.as_deref(), Some("feature"));
    });
    assert!(cx.debug_bounds("commit-bar").is_some());
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, nth(r, 2)));
    cx.simulate_keystrokes("alt-up alt-up");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, Selection::All));
}

/// What is written while reading a round leaves it; the next commit begins another one.
#[gpui::test]
fn the_next_round_begins_with_what_changes_after_the_last_comment(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (5, 5));
    send(cx, "Not like this");
    let read = tip(&repo);
    assert_eq!(threads(&repo)[1].commit, read);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), added(r)), (Selection::Since, one("src/b.ts", "fixed"))));
    change(&repo, "src/b.ts", 9, "better", Some("better"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), added(r)), (Selection::Since, one("src/b.ts", "better")));
        assert_eq!(r.shown.source.as_ref().unwrap().old.as_ref(), Some(&read));
    });
    // More of the same round.
    change(&repo, "src/a.ts", 1, "again", Some("again"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(added(r), [("src/a.ts".to_owned(), vec!["again".to_owned()]), ("src/b.ts".to_owned(), vec!["better".to_owned()])]));
}

/// What is committed while a comment is written comes after it.
#[gpui::test]
fn a_round_begins_where_its_comment_was_begun(cx: &mut TestAppContext) {
    let repo = repo();
    let start = tip(&repo);
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/a.ts", 1, "first", Some("first"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let begun = tip(&repo);
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.run_until_parked();
    change(&repo, "src/b.ts", 5, "meanwhile", Some("meanwhile"));
    refresh(&review, cx);
    send(cx, "And this?");
    let t = &threads(&repo)[0];
    assert_eq!((&t.commit, t.messages[1].reviewed.as_ref().map(|r| &r.commit)), (&start, Some(&begun)));
    refresh(&review, cx);
    show_since(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(added(r), one("src/b.ts", "meanwhile")));
}

/// A comment on one commit is on what all of them are.
#[gpui::test]
fn a_comment_on_one_commit_is_written_reviewing_them_all(cx: &mut TestAppContext) {
    let repo = repo();
    let first = tip(&repo);
    change(&repo, "src/b.ts", 5, "second", Some("second"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    send(cx, "Why?");
    let t = &threads(&repo)[0];
    assert_eq!((&t.commit, t.messages[0].reviewed.as_ref().map(|r| &r.commit)), (&first, Some(&tip(&repo))));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(!rows(r).contains(&Selection::Since), "nothing changed since"));
}

#[gpui::test]
fn a_round_that_is_undone_gives_way_to_the_whole(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    git(&repo.path, &["reset", "-q", "--hard", "HEAD~1"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::All, Selection::All));
        assert_eq!(rows(r), [Selection::All, nth(r, 0)]);
        assert!(!contents(r).contains("fixed"), "all changes are read again too");
    });
}

/// So it is once the comment it is counted from is deleted.
#[gpui::test]
fn a_round_goes_with_its_comment(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(rows(r).contains(&Selection::Since)));
    review.update(cx, |r, cx| {
        r.delete_message(id, 1, cx);
        r.delete_message(id, 1, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(!rows(r).contains(&Selection::Since)));
}

#[gpui::test]
fn a_round_has_what_isnt_committed_if_the_comparison_does(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    change(&repo, "src/b.ts", 9, "at work", None);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert_eq!(rows(r)[..3], [Selection::All, Selection::Since, Selection::Wip]));
    show_since(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(added(r), [("src/b.ts".to_owned(), vec!["fixed".to_owned(), "at work".to_owned()])]));
    // On disk, no commit is another one by that.
    change(&repo, "src/b.ts", 9, "still at work", None);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(contents(r).contains("still at work")));
    comment_on(&review, cx, "src/b.ts", Side::New, (9, 9));
    send(cx, "Is this done?");
    let t = &threads(&repo)[1];
    assert_eq!((&t.commit, t.uncommitted), (&tip(&repo), true));
}

/// Rebased, only what the agent changed is in it, also of a file that the base changed as well. It is
/// called by the commit reviewed, and its marks stay.
#[gpui::test]
fn a_rebased_round_leaves_out_what_the_base_changed(cx: &mut TestAppContext) {
    let repo = repo();
    let start = tip(&repo);
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    let on_main = |no: usize| {
        git(&repo.path, &["checkout", "-q", "main"]);
        change(&repo, "src/b.ts", no, "on main", Some("on main"));
        git(&repo.path, &["checkout", "-q", "feature"]);
        git(&repo.path, &["rebase", "-q", "main"]);
    };
    on_main(34);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(!rows(r).contains(&Selection::Since), "the same changes"));
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    refresh(&review, cx);
    show_since(&review, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("v");
    for again in [false, true] {
        if again {
            on_main(37);
            refresh(&review, cx);
        }
        review.read_with(cx, |r, _| {
            assert_eq!((r.shown.sel.clone(), added(r), r.view(0)), (Selection::Since, one("src/b.ts", "fixed"), View::Yes));
            let (part, version) = (r.shown.source.as_ref().unwrap(), r.version(true).unwrap());
            assert_eq!((part.from.as_ref(), &*version.label), (Some(&start), &start[..7]));
            assert!(part.old.as_ref() != Some(&start) && version.rev == part.old);
        });
    }
    // Its old side can be opened, and commented on.
    review.update(cx, |r, cx| r.toggle_viewed(0, cx));
    comment_on(&review, cx, "src/b.ts", Side::Old, (5, 5));
    send(cx, "Better before");
    let t = threads(&repo);
    assert_eq!((&t[1].commit, t[1].side), (&tip(&repo), Side::Old));
    review.update(cx, |r, cx| {
        let old = r.version(true).unwrap();
        cx.emit(crate::review::ReviewEvent::OpenFile { file: crate::file_tab::FileRef { path: "src/b.ts".into(), version: old }, line: Some(5), keep: false, preview: None });
    });
    cx.run_until_parked();
    let file = active(&ws, cx);
    assert!(file != review && file.read_with(cx, |r, _| contents(r).contains("on main") && !contents(r).contains("fixed")));
}

/// Counted from another commit with the same code, it is another round, with its own marks.
#[gpui::test]
fn a_round_from_another_commit_has_marks_of_its_own_at_once(cx: &mut TestAppContext) {
    let repo = repo();
    let on_main = |no: usize| {
        git(&repo.path, &["checkout", "-q", "main"]);
        change(&repo, "src/b.ts", no, "on main", Some("on main"));
        git(&repo.path, &["checkout", "-q", "feature"]);
        git(&repo.path, &["rebase", "-q", "main"]);
    };
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    let first = tip(&repo);
    on_main(34);
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "And this?");
    on_main(37);
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("v");
    let old = review.read_with(cx, |r, _| {
        assert_eq!(r.view(0), View::Yes);
        r.shown.source.as_ref().unwrap().old.clone()
    });
    review.update(cx, |r, cx| {
        r.delete_message(id, 1, cx);
        r.delete_message(id, 1, cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let part = r.shown.source.as_ref().unwrap();
        assert_eq!((part.from.as_ref(), &part.old), (Some(&first), &old));
        assert_eq!((r.view(0), r.shown.doc.as_ref().unwrap().is_folded(0)), (View::No, false));
    });
}

/// A file as it was reviewed is among its revisions once the base is merged in; and can be read
/// when the app hasn't kept what it made of it.
#[gpui::test]
fn a_file_of_the_older_side_of_a_round_is_that_of_the_commit_reviewed(cx: &mut TestAppContext) {
    let repo = repo();
    change(&repo, "src/b.ts", 5, "reviewed", Some("reviewed"));
    leave(&repo, "src/b.ts", Side::New, (5, 5), "Why?");
    let reviewed = tip(&repo);
    git(&repo.path, &["checkout", "-q", "main"]);
    change(&repo, "src/b.ts", 34, "on main", Some("on main"));
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["merge", "-q", "--no-edit", "main"]);
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    let old = review.read_with(cx, |r, _| r.version(true).unwrap());
    assert!(old.rev.as_ref() != Some(&reviewed) && *old.label == reviewed[..7]);
    super::explorer::open_file(&ws, cx, "src/b.ts", old.clone());
    let said = |cx: &mut VisualTestContext| active(&ws, cx).update(cx, |r, cx| (r.revision_chip_says(cx), contents(r).contains("on main"), contents(r).contains("reviewed")));
    assert_eq!(said(cx), (format!("{} reviewed", &reviewed[..7]), true, true));
    let steps = active(&ws, cx).read_with(cx, |r, cx| r.placed(cx).map(|p| p.steps.map(|s| s.is_some())));
    assert_eq!(steps, Some([true, true]));
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    assert!(!said(cx).2, "the one before");
    // Gone by now.
    super::explorer::open_file(&ws, cx, "src/b.ts", crate::file_tab::Version { rev: Some("1".repeat(40)), ..old });
    assert_eq!(said(cx), (format!("{} reviewed", &reviewed[..7]), false, true));
    assert_eq!(super::explorer::listed(cx, &["src/b.ts"]), ["src/b.ts"]);
}

/// Its files are marked viewed on their own, and again in each round.
#[gpui::test]
fn a_round_has_viewed_marks_of_its_own(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    focus_diff(&review, cx);
    let views = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (0..r.shown.doc.as_ref().unwrap().diff.files.len()).map(|f| r.view(f)).collect::<Vec<_>>());
    cx.simulate_keystrokes("v");
    cx.run_until_parked();
    assert_eq!(views(cx), [View::Yes]);
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    assert!(views(cx).iter().all(|v| *v == View::No));
    show_since(&review, cx);
    assert_eq!(views(cx), [View::Yes]);
    leave(&repo, "src/b.ts", Side::New, (5, 5), "No");
    change(&repo, "src/b.ts", 9, "better", Some("better"));
    refresh(&review, cx);
    assert_eq!(views(cx), [View::No]);
    review.read_with(cx, |r, _| assert!(!r.shown.doc.as_ref().unwrap().is_folded(0), "there is something to read"));
}

/// An answer that came with no change is read in the list, the round staying; and back returns to it
/// from where the comment is.
#[gpui::test]
fn an_answer_without_a_change_is_in_the_round_too(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    focus_diff(&review, cx);
    store(&repo).reply(id, Some("Claude"), "Because").unwrap();
    tell(&ws, cx, &repo);
    cx.simulate_keystrokes("u");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), r.is_opened_here(id)), (Selection::Since, true)));
    click(cx, &format!("comment-way-{id}"));
    review.read_with(cx, |r, cx| assert_eq!((r.shown.sel.clone(), r.comment_in_view(id, cx), r.is_opened_here(id)), (Selection::All, true, false)));
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), added(r)), (Selection::Since, one("src/b.ts", "fixed"))));
}

/// Which branch is compared can be known only after its commits are.
#[gpui::test]
fn a_round_is_found_once_the_branch_is_known(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let held = hold("info");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        assert!(r.subject.is_none() && r.shown.doc.is_some());
        assert!(!rows(r).contains(&Selection::Since));
    });
    release(held, cx);
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(rows(r).contains(&Selection::Since)));
}

/// The uncommitted changes that were commented on are committed, with what was made of the comments.
#[gpui::test]
fn a_round_is_listed_where_no_commit_is(cx: &mut TestAppContext) {
    let repo = repo();
    change(&repo, "src/b.ts", 5, "at work", None);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/b.ts", Side::New, (5, 5));
    send(cx, "Why?");
    review.read_with(cx, |r, _| assert!(rows(r).is_empty()));
    change(&repo, "src/b.ts", 5, "done", Some("done"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(rows(r), [Selection::All, Selection::Since]));
    show_since(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(added(r), one("src/b.ts", "done")));
}

/// What doesn't end where the branch commented on does has no rounds of its comments.
#[gpui::test]
fn only_the_branch_has_rounds(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let listed = |cx: &mut VisualTestContext, spec: DiffSpec| {
        review.update(cx, |r, cx| r.apply(&TabSpec { explicit: Some(spec), ..TabSpec::default() }, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| rows(r).contains(&Selection::Since))
    };
    assert!(listed(cx, DiffSpec::merge_base("main", "feature")));
    assert!(listed(cx, DiffSpec::merge_base("main", "HEAD")));
    assert!(listed(cx, DiffSpec::working_tree("main", true)));
    assert!(!listed(cx, DiffSpec::direct("feature", "main")), "swapped");
    assert!(!listed(cx, DiffSpec::merge_base("main", &tip(&repo))), "a commit");
    git(&repo.path, &["checkout", "-q", "--detach"]);
    change(&repo, "src/b.ts", 6, "detached", Some("detached"));
    refresh(&review, cx);
    assert!(!listed(cx, DiffSpec::merge_base("main", "HEAD")), "detached");
}

/// On its way as another commit comes, it is what there is to see then.
#[gpui::test]
fn a_round_on_its_way_is_the_latest(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let held = hold("select");
    review.update(cx, |r, cx| r.select(Selection::Since, cx));
    cx.run_until_parked();
    change(&repo, "src/b.ts", 6, "and more", Some("more"));
    refresh(&review, cx);
    release(held, cx);
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::Since, Selection::Since));
        assert!(contents(r).contains("and more"));
    });
}

/// Lines hidden around its changes are of the version it shows.
#[gpui::test]
fn a_round_shows_more_lines_of_its_own_files(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    show_since(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.new_side_of_shown(), Some(Some(tip(&repo))));
        assert_eq!(r.read_rev(&r.version(false).unwrap()), Some(tip(&repo)));
    });
}

/// A comment is shown on each branch that has its commit; what is written there is on that one.
#[gpui::test]
fn a_reply_on_a_branch_above_begins_a_round_there(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    git(&repo.path, &["checkout", "-q", "-b", "above"]);
    change(&repo, "src/b.ts", 5, "above", Some("above"));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "above"));
    let review = active(&ws, cx);
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.run_until_parked();
    send(cx, "Here too");
    let listed = |cx: &mut VisualTestContext, target: &str| {
        review.update(cx, |r, cx| r.apply(&TabSpec { explicit: Some(DiffSpec::merge_base("main", target)), ..TabSpec::default() }, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| rows(r).contains(&Selection::Since))
    };
    assert!(!listed(cx, "feature"), "nothing changed there");
    change(&repo, "src/b.ts", 6, "done", Some("done"));
    assert!(listed(cx, "above"));
    show_since(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(added(r), one("src/b.ts", "done")));
}

/// Written with the sides swapped, it is on the base: the round goes on.
#[gpui::test]
fn a_reply_with_the_sides_swapped_begins_no_round(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.pick_preset(Preset::LocalBase, cx);
        r.swap(cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.loaded_spec, Some(DiffSpec::merge_base("feature", "main"))));
    cx.update(|window, cx| review.update(cx, |r, cx| r.reply_to_comment(id, window, cx)));
    cx.run_until_parked();
    send(cx, "The other way");
    assert_eq!(threads(&repo)[0].messages.len(), 2);
    review.update(cx, |r, cx| r.swap(cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(rows(r).contains(&Selection::Since)));
}

/// Sent after the agent went on, a comment has its round at once.
#[gpui::test]
fn a_comment_sent_late_lists_its_round(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("Why");
    change(&repo, "src/b.ts", 5, "meanwhile", Some("meanwhile"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(!rows(r).contains(&Selection::Since)));
    send(cx, "?");
    review.read_with(cx, |r, _| assert!(rows(r).contains(&Selection::Since)));
}

/// The branch renamed while its round is shown: what is written then is on the new one.
#[gpui::test]
fn a_round_shown_follows_its_branch_renamed(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("main", "HEAD"));
    let review = active(&ws, cx);
    show_since(&review, cx);
    git(&repo.path, &["branch", "-m", "feature", "better"]);
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), r.shown.branch.as_deref()), (Selection::Since, Some("better"))));
    comment_on(&review, cx, "src/b.ts", Side::New, (5, 5));
    send(cx, "Hm");
    let found = threads(&repo);
    assert_eq!(found.iter().map(|t| t.branch.as_str()).collect::<Vec<_>>(), ["better", "better"]);
    assert_eq!(found[1].messages[0].reviewed.as_ref().unwrap().branch, "better");
}

/// What the comparison is with, and where the branch is pushed, are the repository's.
#[gpui::test]
fn a_round_knows_the_base_shown_and_what_is_pushed(cx: &mut TestAppContext) {
    let repo = repo();
    git(&repo.path, &["remote", "add", "origin", "https://example.invalid/r.git"]);
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    git(&repo.path, &["update-ref", "refs/remotes/origin/main", "feature"]);
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    git(&repo.path, &["update-ref", "refs/remotes/origin/feature", "feature"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let listed = |cx: &mut VisualTestContext, preset: Preset| {
        review.update(cx, |r, cx| r.pick_preset(preset, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| (r.loaded_spec.as_ref().unwrap().base.clone(), rows(r).contains(&Selection::Since)))
    };
    assert_eq!(listed(cx, Preset::LocalBase), ("main".into(), true), "merged, but not here");
    assert_eq!(listed(cx, Preset::RemoteBase), ("origin/main".into(), false), "merged");
    // Commented on as it is pushed, and one behind here.
    leave(&repo, "src/b.ts", Side::New, (5, 5), "Hm");
    git(&repo.path, &["reset", "-q", "--hard", "HEAD~1"]);
    refresh(&review, cx);
    assert_eq!(listed(cx, Preset::LocalBase), ("main".into(), false), "not pulled yet");
}

/// Finding what changed since the comments takes a while, and so does counting what each commit
/// changed: the commits don't wait for that.
#[gpui::test]
fn commits_are_listed_before_what_changed_is_found(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert_eq!(rows(r), [Selection::All, Selection::Since, nth(r, 1), nth(r, 0)]));
    // The comments were read once, with the commits listed.
    review.read_with(cx, |r, _| assert_eq!((r.comments.shown.len(), r.comments.reads()), (1, 1)));
    let found = hold("commits-found");
    review.update(cx, |r, cx| r.load_doc(DiffSpec::merge_base("main", "feature"), cx));
    cx.run_until_parked();
    let last = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (rows(r), commit_list(r).stats(commit_list(r).list.last().unwrap())));
    assert_eq!(last(cx), (vec![Selection::All, nth_of(&review, cx, 1), nth_of(&review, cx, 0)], None));
    release(found, cx);
    assert_eq!(last(cx), (vec![Selection::All, Selection::Since, nth_of(&review, cx, 1), nth_of(&review, cx, 0)], Some((1, 1))));
    // Another commit: it is counted too.
    change(&repo, "src/b.ts", 6, "more", Some("more"));
    refresh(&review, cx);
    assert_eq!(last(cx), (vec![Selection::All, Selection::Since, nth_of(&review, cx, 2), nth_of(&review, cx, 1), nth_of(&review, cx, 0)], Some((1, 1))));
}

/// Not committed, it is of what is on disk by the time it is shown.
#[gpui::test]
fn a_round_on_its_way_has_what_is_on_disk_by_then(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    change(&repo, "src/b.ts", 9, "at work", None);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", true));
    let review = active(&ws, cx);
    let held = hold("select");
    review.update(cx, |r, cx| r.select(Selection::Since, cx));
    cx.run_until_parked();
    change(&repo, "src/b.ts", 9, "still at work", None);
    refresh(&review, cx);
    held.send(()).ok();
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown.sel.clone(), r.selection.clone()), (Selection::Since, Selection::Since));
        assert!(contents(r).contains("still at work"));
    });
}

/// Which changes it has is known only after the commits are listed.
#[gpui::test]
fn a_round_is_shown_again_by_the_app_started_again(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    let (ws, cx) = open(cx, &repo.path);
    show_since(&active(&ws, cx), cx);
    let state = quit(&repo, &ws, cx);
    let (first, all) = (hold("commits"), hold("commits-found"));
    let (ws, cx) = start_again(state, cx);
    let review = active(&ws, cx);
    release(first, cx);
    review.read_with(cx, |r, _| assert_eq!((r.shown.sel.clone(), rows(r).contains(&Selection::Since)), (Selection::All, false)));
    release(all, cx);
    review.read_with(cx, |r, _| assert_eq!(r.shown.sel, Selection::Since));
}

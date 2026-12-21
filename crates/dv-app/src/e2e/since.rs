//! "Since your comments": what was changed after the user's comments, as one entry of the commits.

use super::comments::{comment_on, repo, store, tell, threads};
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
fn leave(repo: &Fixture, path: &str, side: Side, (start, end): (u32, u32), text: &str) -> u32 {
    let content = dv_core::Repo::new(&repo.path).read_file(Some("feature"), path).unwrap().unwrap();
    let commit = tip(repo);
    let new = NewThread { branch: "feature", commit: &commit, uncommitted: false, path, side, start, end, text, content: &content };
    store(repo).add_on(&new, Some(Reviewed { branch: "feature".into(), commit: commit.clone(), time: now() })).unwrap().id
}

/// The lines the diff shown adds, by file.
fn added(r: &Review) -> Vec<(String, Vec<String>)> {
    let d = &r.doc.as_ref().unwrap().diff;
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
    review.read_with(cx, |r, _| assert_eq!(r.shown, Selection::Since));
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
    review.read_with(cx, |r, _| assert_eq!(rows(r), [Selection::All, Selection::Commit(0)], "nothing changed yet"));
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    change(&repo, "src/b.ts", 6, "fixed more", Some("fix more"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(rows(r), [Selection::All, Selection::Since, Selection::Commit(2), Selection::Commit(1), Selection::Commit(0)]));
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown, Selection::Since);
        assert_eq!(added(r), [("src/b.ts".to_owned(), vec!["fixed".to_owned(), "fixed more".to_owned()])]);
        assert_eq!(r.version(true).unwrap().rev.as_deref(), Some(&*start));
        assert_eq!(r.version(false).unwrap().rev.as_deref(), Some("feature"));
    });
    assert!(cx.debug_bounds("commit-bar").is_some());
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown, Selection::Commit(2)));
    cx.simulate_keystrokes("alt-up alt-up");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown, Selection::All));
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
    review.read_with(cx, |r, _| assert_eq!((r.shown, added(r)), (Selection::Since, one("src/b.ts", "fixed"))));
    change(&repo, "src/b.ts", 9, "better", Some("better"));
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((r.shown, added(r)), (Selection::Since, one("src/b.ts", "better")));
        assert_eq!(r.part(Selection::Since).unwrap().old, read);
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
    review.update(cx, |r, cx| r.select(Selection::Commit(0), cx));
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
        assert_eq!((r.shown, r.selection), (Selection::All, Selection::All));
        assert_eq!(rows(r), [Selection::All, Selection::Commit(0)]);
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

/// Rebased, the files that only the base changed aren't the agent's.
#[gpui::test]
fn a_rebased_round_leaves_out_what_the_base_changed(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "Why?");
    git(&repo.path, &["checkout", "-q", "main"]);
    std::fs::write(repo.path.join("src/base.ts"), "base\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "on main"]);
    git(&repo.path, &["checkout", "-q", "feature"]);
    git(&repo.path, &["rebase", "-q", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(!rows(r).contains(&Selection::Since), "the same changes"));
    change(&repo, "src/b.ts", 5, "fixed", Some("fix"));
    refresh(&review, cx);
    show_since(&review, cx);
    review.read_with(cx, |r, _| assert_eq!(added(r), one("src/b.ts", "fixed")));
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
    let views = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (0..r.doc.as_ref().unwrap().diff.files.len()).map(|f| r.view(f)).collect::<Vec<_>>());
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
    review.read_with(cx, |r, _| assert!(!r.doc.as_ref().unwrap().is_folded(0), "there is something to read"));
}

/// An answer that came with no change is at the round's end; and back returns to the round.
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
    review.read_with(cx, |r, _| assert_eq!((r.shown, r.comments.end.as_slice()), (Selection::Since, [crate::comments::CardId::Thread(id)].as_slice())));
    click(cx, "commit-back");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.shown, Selection::All));
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((r.shown, added(r)), (Selection::Since, one("src/b.ts", "fixed"))));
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
        assert!(r.subject.is_none() && r.doc.is_some());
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
        assert_eq!((r.shown, r.selection), (Selection::Since, Selection::Since));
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
    review.read_with(cx, |r, _| assert_eq!((r.shown, r.branch_shown.as_deref()), (Selection::Since, Some("better"))));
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

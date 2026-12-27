//! What is read in the background can end after something else is shown: the tab is then as if it
//! had ended in its turn, or had never begun.

use super::comments::{leave, tell, write};
use super::state::{Reading, check, listed, reading};
use super::*;
use crate::commits_view::Selection;
use dv_core::comments::Side;

/// Files of code and of text, changed by `first`; `second` changes some of them again and adds one.
fn repo() -> Fixture {
    let code = |to: &str| lines(120, |i| if i % 40 == 20 { format!("const c{i} = {to};") } else { format!("const c{i} = {i};") });
    let text = |to: &str| (1..=60).map(|i| format!("## Part {i}\n\nWhat part {i} is about{}.\n\n", if i % 9 == 0 { to } else { "" })).collect::<String>();
    let repo = Fixture::new(&[("a.md", text(""), text(", in short")), ("b.ts", code("0"), code("1")), ("c.ts", code("0"), code("1"))]);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "first"]);
    write(&repo, "b.ts", &code("2"));
    write(&repo, "a.md", &text(", in other words"));
    write(&repo, "d.ts", &code("3"));
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "second"]);
    repo
}

/// A read, and where it is held up.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Read {
    /// Lines around the hunks are asked for.
    Text,
    /// A file is to be shown as it reads.
    Preview,
    /// The one that is shown so is laid out where it isn't in view.
    Laying,
    /// The lines out of view are coloured.
    Colours,
    /// The diff is searched.
    Search,
    /// A comment came.
    Comments,
    /// Files changed.
    Refresh,
    /// A commit is opened.
    Part,
}

/// What is shown next.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Next {
    Commit,
    CommitAndBack,
    /// The same comparison, whose files changed.
    Changed,
    Comparison,
}

impl Read {
    fn held_at(self) -> &'static str {
        match self {
            Read::Text => "text",
            Read::Preview => "preview",
            Read::Laying => "laying",
            Read::Colours => "colours",
            Read::Search => "search",
            Read::Comments => "read-comments",
            Read::Refresh => "refresh",
            Read::Part => "select",
        }
    }

    /// Whether it is to be done whatever comes next; else it is only for what was shown.
    fn stays(self) -> bool {
        !matches!(self, Read::Text)
    }

    fn begin(self, repo: &Fixture, ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
        let review = active(ws, cx);
        match self {
            Read::Text => review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, false, cx)),
            Read::Preview | Read::Laying => review.update(cx, |r, cx| r.toggle_preview(file_index(r, "a.md"), cx)),
            Read::Colours => review.update(cx, |r, cx| r.highlight(cx)),
            Read::Search => review.update_in(cx, |r, window, cx| {
                r.search_opts.regex = true;
                r.set_query_text("c[26]0 = [12]", window, cx);
            }),
            Read::Comments => {
                leave(repo, "b.ts", Side::New, (60, 60), "look at this");
                tell(ws, cx, repo);
            }
            Read::Refresh => {
                write(repo, "c.ts", "all of it is new\n");
                refresh(&review, cx);
            }
            Read::Part => review.update(cx, |r, cx| r.select(listed(r, "first"), cx)),
        }
        cx.run_until_parked();
    }
}

impl Next {
    fn show(self, repo: &Fixture, review: &Entity<Review>, cx: &mut VisualTestContext) {
        match self {
            Next::Commit | Next::CommitAndBack => review.update(cx, |r, cx| r.select(listed(r, "second"), cx)),
            Next::Changed => {
                let now = std::fs::read_to_string(repo.path.join("b.ts")).unwrap();
                write(repo, "b.ts", &now.replace("const c1 =", "const other ="));
                refresh(review, cx);
            }
            Next::Comparison => review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("feature~1", false), cx)),
        }
        cx.run_until_parked();
        if self == Next::CommitAndBack {
            review.update(cx, |r, cx| r.select(Selection::All, cx));
            cx.run_until_parked();
        }
    }
}

/// What is there to see after `read`, if any, and `next`; and which lines are in colour.
fn after(cx: &mut TestAppContext, read: Option<Read>, held: bool, next: Next) -> (Reading, Vec<bool>) {
    let repo = repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    let held = read.filter(|_| held).map(|read| hold(read.held_at()));
    if let Some(read) = read {
        read.begin(&repo, &ws, cx);
    }
    next.show(&repo, &review, cx);
    review.read_with(cx, |r, _| check(r, false));
    if let Some(held) = held {
        // What waits for it can be given up by then.
        held.send(()).ok();
        cx.run_until_parked();
    }
    // As the window's next frame does.
    review.update(cx, |r, cx| r.highlight(cx));
    cx.run_until_parked();
    let now = review.read_with(cx, |r, _| {
        check(r, true);
        let doc = r.shown.doc.as_ref().unwrap();
        assert!(!r.shown.hl_running && !doc.highlight_pending(), "all of it is coloured");
        (reading(r), (0..doc.diff.lines.len()).map(|l| !doc.highlights.line(l).is_empty()).collect())
    });
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    now
}

fn ends_late(cx: &mut TestAppContext, read: Read) {
    for next in [Next::Commit, Next::CommitAndBack, Next::Changed, Next::Comparison] {
        let (now, in_turn) = (after(cx, Some(read), true, next), after(cx, Some(read), false, next));
        if read.stays() {
            assert_eq!(now, in_turn, "{read:?}, then {next:?}");
        } else if now != in_turn {
            assert_eq!(now, after(cx, None, false, next), "{read:?}, then {next:?}");
        }
    }
}

#[gpui::test]
fn lines_around_the_hunks_that_come_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Text);
}

#[gpui::test]
fn a_preview_that_comes_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Preview);
}

#[gpui::test]
fn a_preview_laid_out_late(cx: &mut TestAppContext) {
    crate::previews::UNMEASURED.set(true);
    ends_late(cx, Read::Laying);
    crate::previews::UNMEASURED.set(false);
}

#[gpui::test]
fn colours_that_come_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Colours);
}

/// Those of the next diff begin after its first frame, whenever the others end.
#[gpui::test]
fn colours_that_come_late_leave_those_of_the_next_diff_to_it(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let held = hold("colours");
    review.update(cx, |r, cx| r.highlight(cx));
    Next::Commit.show(&repo, &review, cx);
    let goes_on = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.hl_running, r.shown.doc.as_ref().unwrap().highlight_pending()));
    assert_eq!(goes_on(cx), (true, true));
    release(held, cx);
    assert_eq!(goes_on(cx), (true, true));
}

#[gpui::test]
fn a_search_that_ends_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Search);
}

#[gpui::test]
fn comments_that_come_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Comments);
}

#[gpui::test]
fn a_refresh_that_ends_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Refresh);
}

#[gpui::test]
fn a_commit_that_comes_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Part);
}

/// A part of a comparison that is there before it has its comments, and then the comparison has its own.
#[gpui::test]
fn a_part_shown_before_the_comparison_has_its_comments(cx: &mut TestAppContext) {
    let repo = commits_repo();
    std::fs::write(repo.path.join("a.ts"), "not committed\n").unwrap();
    leave(&repo, "a.ts", Side::New, (1, 1), "Why?");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "feature"));
    let review = active(&ws, cx);
    let held = hold("diff");
    review.update(cx, |r, cx| {
        r.set_explicit(DiffSpec::working_tree("feature~1", false), cx);
        r.select(Selection::Wip, cx);
    });
    cx.run_until_parked();
    let commented = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.shown.sel.clone(), r.comments.placed, r.comments.slots.len()));
    assert_eq!(commented(cx), (Selection::Wip, true, 1));
    release(held, cx);
    assert_eq!(commented(cx), (Selection::Wip, true, 1));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    assert_eq!(commented(cx), (Selection::All, true, 1));
}

/// The uncommitted changes are picked while another comparison is on its way, and are there first. Gone
/// back to before that is, or after, it is that one, not the one before.
#[gpui::test]
fn a_comparison_that_comes_after_a_part_of_it(cx: &mut TestAppContext) {
    for back_first in [false, true] {
        let repo = commits_repo();
        std::fs::write(repo.path.join("a.ts"), "not committed\n").unwrap();
        git(&repo.path, &["branch", "other", "feature~1"]);
        let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "other"));
        let review = active(&ws, cx);
        assert_eq!(review.read_with(cx, |r, _| r.shown.branch.clone()).as_deref(), Some("other"));
        let held = hold("diff");
        review.update(cx, |r, cx| {
            r.set_explicit(DiffSpec::working_tree("feature~1", false), cx);
            r.select(Selection::Wip, cx);
        });
        cx.run_until_parked();
        let back = |cx: &mut VisualTestContext| {
            review.update(cx, |r, cx| {
                check(r, false);
                assert_eq!((&r.shown.sel, r.shown.branch.as_deref()), (&Selection::Wip, Some("feature")));
                r.select(Selection::All, cx);
            });
            cx.run_until_parked();
        };
        if back_first {
            back(cx);
            assert_eq!(review.read_with(cx, |r, _| r.shown.sel.clone()), Selection::Wip, "there is nothing else of it yet");
        }
        release(held, cx);
        if !back_first {
            back(cx);
        }
        review.read_with(cx, |r, _| {
            check(r, true);
            assert_eq!((&r.shown.sel, r.version(true).unwrap().label), (&Selection::All, "feature~1".into()), "back first: {back_first}");
        });
        cx.update(|window, _| window.remove_window());
    }
}

/// The uncommitted changes are on screen, and picked again in another comparison before that is there:
/// they are what is shown of the new one, and it is what is gone back to.
#[gpui::test]
fn what_is_on_screen_is_picked_again_in_a_comparison_on_its_way(cx: &mut TestAppContext) {
    let repo = commits_repo();
    std::fs::write(repo.path.join("a.ts"), "not committed\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(Selection::Wip, cx));
    cx.run_until_parked();
    let held = hold("diff");
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::working_tree("feature~1", false), cx));
    cx.run_until_parked();
    let shown = |r: &Review| (r.shown.sel.clone(), r.in_commit(), r.shown.source.as_ref().unwrap().spec.as_ref().unwrap().base.clone());
    review.update(cx, |r, cx| {
        assert_eq!(shown(r), (Selection::Wip, false, "main".into()), "of the one before");
        r.select(Selection::Wip, cx);
    });
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| shown(r)), (Selection::Wip, true, "feature~1".into()));
    release(held, cx);
    assert_eq!(review.read_with(cx, |r, _| shown(r)), (Selection::Wip, true, "feature~1".into()));
    review.update(cx, |r, cx| r.select(Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        check(r, true);
        assert_eq!((shown(r), r.version(true).unwrap().label), ((Selection::All, false, "feature~1".into()), "feature~1".into()));
    });
}

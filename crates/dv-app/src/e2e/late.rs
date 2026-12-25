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
        let doc = r.doc.as_ref().unwrap();
        assert!(!r.hl_running && !doc.highlight_pending(), "all of it is coloured");
        (reading(r), (0..doc.diff.lines.len()).map(|l| !doc.highlights.line(l).is_empty()).collect())
    });
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    now
}

const ALL: [Next; 4] = [Next::Commit, Next::CommitAndBack, Next::Changed, Next::Comparison];

fn ends_late(cx: &mut TestAppContext, read: Read, before: &[Next]) {
    for &next in before {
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
    ends_late(cx, Read::Text, &[Next::Commit, Next::CommitAndBack, Next::Comparison]);
}

#[gpui::test]
fn a_preview_that_comes_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Preview, &ALL);
}

#[gpui::test]
fn a_preview_laid_out_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Laying, &ALL);
}

#[gpui::test]
fn colours_that_come_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Colours, &ALL);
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
    let goes_on = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.hl_running, r.doc.as_ref().unwrap().highlight_pending()));
    assert_eq!(goes_on(cx), (true, true));
    release(held, cx);
    assert_eq!(goes_on(cx), (true, true));
}

#[gpui::test]
fn a_search_that_ends_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Search, &ALL);
}

#[gpui::test]
fn comments_that_come_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Comments, &ALL);
}

#[gpui::test]
fn a_refresh_that_ends_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Refresh, &ALL);
}

#[gpui::test]
fn a_commit_that_comes_late(cx: &mut TestAppContext) {
    ends_late(cx, Read::Part, &ALL);
}

//! The commits compared become others while one of them is read, or on its way: it is that commit
//! wherever it is listed by then, and never another one.

use super::state::{ask, check, commit_shown, listed, reading};
use super::*;
use crate::commits_view::Selection;

/// `zero` on `main`, and `first` to `fourth` on `feature`, each adding a file of its name.
fn four() -> Fixture {
    let repo = Fixture::new(&[("a.ts", "a\n".into(), "b\n".into())]);
    git(&repo.path, &["checkout", "-q", "main"]);
    add(&repo, "zero");
    git(&repo.path, &["checkout", "-q", "-B", "feature", "main"]);
    ["first", "second", "third", "fourth"].iter().for_each(|name| add(&repo, name));
    repo
}

fn add(repo: &Fixture, name: &str) {
    std::fs::write(repo.path.join(format!("{name}.ts")), lines(100, |i| format!("{name} {i}"))).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", name]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    /// The base has the first of them by now: each one's place is one less.
    BaseOn,
    /// It has the second one too.
    BaseFurtherOn,
    /// It has one less: each one's place is one more.
    BaseBack,
    Added,
    /// The last one is another.
    Amended,
    /// Each of them is another, with the same subject at the same place.
    Rewritten,
    /// The last two are gone, and nothing is at their place.
    Dropped,
}

const CHANGES: [Change; 7] = [Change::BaseOn, Change::BaseFurtherOn, Change::BaseBack, Change::Added, Change::Amended, Change::Rewritten, Change::Dropped];

impl Change {
    fn make(self, repo: &Fixture) {
        let git = |args: &[&str]| git(&repo.path, args);
        match self {
            Change::BaseOn => git(&["branch", "-q", "-f", "main", "feature~3"]),
            Change::BaseFurtherOn => git(&["branch", "-q", "-f", "main", "feature~2"]),
            Change::BaseBack => git(&["branch", "-q", "-f", "main", "main~1"]),
            Change::Added => add(repo, "fifth"),
            Change::Amended => git(&["commit", "-q", "--amend", "-m", "fourth, in other words"]),
            Change::Rewritten => {
                git(&["branch", "-q", "was", "feature"]);
                git(&["reset", "-q", "--hard", "feature~3"]);
                git(&["commit", "-q", "--amend", "--no-edit", "--date", "2001-01-01T00:00:00"]);
                git(&["cherry-pick", "was~3..was"]);
            }
            Change::Dropped => git(&["reset", "-q", "--hard", "feature~2"]),
        }
    }
}

/// Whether `sha`, which was the `was`th commit listed, is another one now.
fn moved(was: usize, sha: &str, repo: &Fixture) -> bool {
    let now = ask(repo, &["rev-list", "--reverse", "main..feature"]);
    let at = now.lines().position(|l| l == sha);
    at.is_some_and(|at| was != at)
}

/// How the reader gets to `third`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// It is shown, and read far down.
    Shown,
    /// It is on its way, with all of the changes shown.
    Opened,
    /// It is on its way, with `second` shown and read far down.
    OpenedInAnother,
    /// It is on its way for what was found in it.
    Found,
    /// It was read far down, and is on its way to be read on.
    GoneBackTo,
}

fn follow(cx: &mut TestAppContext, way: Way) {
    let mut others = 0;
    for change in CHANGES {
        // What is read of the commit comes first, or the list.
        for list_last in [false, true] {
            let repo = four();
            let sha = |rev: &str| ask(&repo, &["rev-parse", rev]);
            let (second, third) = (sha("feature~2"), sha("feature~1"));
            let (ws, cx) = open(cx, &repo.path);
            let review = active(&ws, cx);
            let told = format!("{change:?}, the list {}", if list_last { "last" } else { "first" });
            let at = review.read_with(cx, |r, _| commit_list(r).list.iter().position(|c| c.subject == "third")).unwrap();
            let read_down = |cx: &mut VisualTestContext, name: &str| {
                review.update(cx, |r, cx| r.select(listed(r, name), cx));
                cx.run_until_parked();
                scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, &format!("{name}.ts"), 70)) - 60.);
                review.read_with(cx, |r, _| reading(r))
            };
            let was = match way {
                Way::Shown => Some(read_down(cx, "third")),
                Way::OpenedInAnother => Some(read_down(cx, "second")),
                Way::GoneBackTo => {
                    let was = read_down(cx, "third");
                    ws.update(cx, |w, cx| w.leave(cx));
                    review.update(cx, |r, cx| r.select(Selection::All, cx));
                    cx.run_until_parked();
                    Some(was)
                }
                Way::Found => {
                    search_commits(&review, cx, "third 90");
                    cx.run_until_parked();
                    None
                }
                Way::Opened => None,
            };
            let held = (way != Way::Shown).then(|| hold("select"));
            match way {
                Way::Shown => {}
                Way::Opened | Way::OpenedInAnother => review.update(cx, |r, cx| r.select(listed(r, "third"), cx)),
                Way::Found => review.update(cx, |r, cx| r.step_hit(true, cx)),
                Way::GoneBackTo => cx.simulate_keystrokes("cmd-["),
            }
            cx.run_until_parked();
            change.make(&repo);
            let listing = list_last.then(|| hold("commits"));
            refresh(&review, cx);
            review.read_with(cx, |r, _| check(r, false));
            if let Some(held) = held {
                release(held, cx);
                review.read_with(cx, |r, _| check(r, false));
            }
            if let Some(listing) = listing {
                release(listing, cx);
            }
            let range = ask(&repo, &["rev-list", "main..feature"]);
            let there = |sha: &str| range.lines().any(|l| l == sha);
            others += usize::from(moved(at, &third, &repo));
            review.read_with(cx, |r, _| {
                check(r, true);
                let now = reading(r);
                let shown = commit_shown(r);
                if there(&third) {
                    assert_eq!(shown.as_ref(), Some(&third), "{told}");
                    assert!(contents(r).lines().all(|l| l.starts_with("third ")), "{told}");
                    match way {
                        Way::Shown | Way::GoneBackTo => assert_eq!(Some(now), was, "{told}"),
                        Way::Found => {
                            assert_eq!(current_text(r).as_deref(), Some("third 90"), "{told}");
                            assert!(on_screen(r, row_of(r, "third.ts", 90)), "{told}");
                        }
                        _ => assert_eq!(r.scroll_y(), 0., "{told}"),
                    }
                } else if way == Way::OpenedInAnother && there(&second) && !list_last {
                    assert_eq!((shown.as_ref(), Some(now)), (Some(&second), was), "{told}");
                } else {
                    assert_eq!((shown, now.of.as_str()), (None, "All"), "{told}");
                    let all = ask(&repo, &["diff", "--name-only", "main...feature"]);
                    let files: Vec<&str> = r.shown.doc.as_ref().unwrap().diff.files.iter().map(|f| f.path()).collect();
                    assert_eq!(files, all.lines().collect::<Vec<_>>(), "{told}");
                }
            });
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
    }
    assert_eq!(others, 6, "it is listed elsewhere after three of the changes, in both orders");
}

#[gpui::test]
fn a_commit_that_is_read_stays_where_it_is_read(cx: &mut TestAppContext) {
    follow(cx, Way::Shown);
}

#[gpui::test]
fn a_commit_on_its_way_is_shown_if_it_is_still_one_of_them(cx: &mut TestAppContext) {
    follow(cx, Way::Opened);
}

#[gpui::test]
fn a_commit_on_its_way_leaves_the_one_read_only_for_itself(cx: &mut TestAppContext) {
    follow(cx, Way::OpenedInAnother);
}

#[gpui::test]
fn what_was_found_is_gone_to_in_its_commit(cx: &mut TestAppContext) {
    follow(cx, Way::Found);
}

#[gpui::test]
fn a_commit_gone_back_to_is_where_it_was_read(cx: &mut TestAppContext) {
    follow(cx, Way::GoneBackTo);
}

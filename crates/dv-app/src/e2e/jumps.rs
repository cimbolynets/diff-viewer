//! Going somewhere: the view stays as it is until the line gone to is there, and is seen where it
//! stays and in colour from its first frame on, whatever is still being read.

use super::comments::leave;
use super::navigation::{cmd_click, find, wait};
use super::*;
use dv_core::comments::Side;
use gpui::{Pixels, Point};

fn notes(end: &str) -> String {
    let part = |i: usize| format!("## Part {i}\n\nWhat part {i} says is told in some words here{}.\n\n| a | b |\n|---|---|\n| {i} | x |\n\n", if i == 3 { end } else { "" });
    (1..=60).map(part).collect()
}

/// `far` is defined in an unchanged file (`old.ts` is another one), and used far from the changes of `a.ts` and `z.ts`, which
/// both have a comment; `late.ts` came with a second commit.
fn repo() -> Fixture {
    let caller = |name: &str| format!("import {{ far }} from './far'\n{}far('{name}')\n{}", lines(300, |i| format!("// {name} {i}")), lines(100, |i| format!("// after {i}")));
    let far = format!("{}export function far(name: string) {{\n  return name\n}}\n{}", lines(400, |i| format!("// far {i}")), lines(200, |i| format!("// under {i}")));
    let repo = Fixture::new(&[
        ("src/a.ts", caller("a"), caller("a").replace("// a 9\n", "far('nine')\n")),
        ("src/far.ts", far.clone(), far.clone()),
        ("src/old.ts", far.replace("far", "old"), far.replace("far", "old")),
        ("src/m.ts", String::new(), lines(200, |i| format!("// m {i}"))),
        ("src/notes.md", notes(""), notes(" and more")),
        ("src/z.ts", caller("z"), caller("z").replace("// z 250\n", "// z two hundred and fifty\n")),
    ]);
    std::fs::write(repo.path.join("src/late.ts"), lines(300, |i| format!("// late {i}"))).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "late"]);
    leave(&repo, "src/z.ts", Side::New, (251, 251), "Why?");
    leave(&repo, "src/far.ts", Side::New, (402, 402), "And this?");
    repo
}

type Goes = fn(&Entity<Workspace>, &mut VisualTestContext);

/// What is read on the way, that one of them is held up at.
const READS: [&str; 8] = ["none", "info", "file", "read-comments", "colours", "explorer", "text", "select"];

/// After `ready`, `goes` leads to `target`, in the file `path`: each frame meanwhile is of where the
/// view was, or of where it is in the end.
fn goes_at_once(cx: &mut TestAppContext, settings: &str, ready: Goes, goes: Goes, (path, target): (&str, &str)) {
    let repo = repo();
    let state = repo.path.join(".git/dv-state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("settings.json"), settings).unwrap();
    for read in READS {
        let (ws, cx) = open(cx, &repo.path);
        ready(&ws, cx);
        // All that was begun is done, and everything in colour.
        for _ in 0..3 {
            wait(cx, 1000);
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        let was = active(&ws, cx).read_with(cx, |r, _| seen_so_far(r));
        let held = (read != "none").then(|| hold(read));
        let mut soon = None;
        let frames = frames_of(|| {
            goes(&ws, cx);
            cx.run_until_parked();
            wait(cx, 100);
            if read == "none" {
                soon = Some(active(&ws, cx).read_with(cx, |r, _| seen_so_far(r)));
            }
            if let Some(held) = held {
                // What waits for it can have been given up, or nothing did.
                held.send(()).ok();
                cx.run_until_parked();
            }
            for _ in 0..12 {
                wait(cx, 100);
            }
        });
        HELD.with_borrow_mut(|h| h.remove(read));
        let there = active(&ws, cx).read_with(cx, |r, _| seen_so_far(r));
        let start = |f: &Seen| f.iter().take(3).cloned().collect::<Vec<_>>();
        assert!(there != was && there.iter().any(|(row, _)| row.starts_with(path) && row.contains(target)), "{read}: at {:?}", start(&there));
        assert!(soon.is_none_or(|soon| soon == there), "with nothing held up it is there at once");
        for (i, f) in frames.iter().enumerate() {
            assert!(*f == was || *f == there, "with {read} held up, frame {i} of {}: {:?}\nfrom {:?}\nto {:?}", frames.len(), start(f), start(&was), start(&there));
        }
        cx.update(|window, _| window.remove_window());
    }
}

/// Both are read before the tab has been drawn at all.
#[gpui::test]
fn a_tab_that_is_read_early_comes_at_once(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    diff.update(cx, |r, cx| r.open_file(file_index(r, "src/a.ts"), None, cx));
    wait(cx, 1000);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    wait(cx, 1000);
    let tab = active(&ws, cx);
    tab.update(cx, |r, cx| {
        (r.in_place_of, r.pending_target) = (Some(diff.clone()), Some(("src/a.ts".into(), Some(250))));
        cx.notify();
    });
    cx.run_until_parked();
    wait(cx, 100);
    tab.read_with(cx, |r, _| assert_eq!((r.in_place_of.is_none(), r.pending_target.clone(), r.scroll_y() > 0.), (true, None, true)));
}

const PLAIN: &str = r#"{"markdown_preview":false}"#;
const WRAPPED: &str = r#"{"markdown_preview":true,"word_wrap":true}"#;

fn still(_: &Entity<Workspace>, _: &mut VisualTestContext) {}

fn search_for(ws: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    active(ws, cx).update_in(cx, |r, window, cx| r.search_repository_for(Some(text.to_owned()), window, cx));
    cx.run_until_parked();
    wait(cx, 1000);
}

#[gpui::test]
fn to_what_was_found_in_a_file_that_is_not_in_the_diff(cx: &mut TestAppContext) {
    for settings in [PLAIN, WRAPPED] {
        goes_at_once(cx, settings, |ws, cx| search_for(ws, cx, "export function far"), |_, cx| click(cx, "found-0"), ("src/far.ts", "export function far"));
    }
}

#[gpui::test]
fn from_one_file_that_was_found_to_the_next(cx: &mut TestAppContext) {
    let first: Goes = |ws, cx| {
        search_for(ws, cx, "// under 150");
        click(cx, "found-0");
    };
    goes_at_once(cx, PLAIN, first, |_, cx| click(cx, "found-1"), ("src/old.ts", "// under 150"));
}

#[gpui::test]
fn to_a_line_left_out_of_the_diff(cx: &mut TestAppContext) {
    for settings in [PLAIN, WRAPPED] {
        goes_at_once(cx, settings, |ws, cx| search_for(ws, cx, "far('z')"), |_, cx| click(cx, "found-0"), ("src/z.ts", "far('z')"));
    }
}

#[gpui::test]
fn to_a_passage_left_out_of_the_diff(cx: &mut TestAppContext) {
    for settings in [PLAIN, WRAPPED] {
        goes_at_once(cx, settings, |ws, cx| search_for(ws, cx, "What part 50 says"), |_, cx| click(cx, "found-0"), ("src/notes.md", "What part 50 says"));
    }
}

#[gpui::test]
fn to_a_line_of_a_whole_file(cx: &mut TestAppContext) {
    let opens: Goes = |ws, cx| active(ws, cx).update(cx, |r, cx| r.open_file(file_index(r, "src/a.ts"), Some(250), cx));
    goes_at_once(cx, PLAIN, still, opens, ("src/a.ts", "// a 249"));
}

#[gpui::test]
fn to_a_comment(cx: &mut TestAppContext) {
    let goes: Goes = |ws, cx| {
        active(ws, cx).update(cx, |r, cx| {
            let message = r.comments.thread(1).unwrap().thread.messages[0].id;
            r.go_to_message(1, message, cx);
        });
    };
    for settings in [PLAIN, WRAPPED] {
        goes_at_once(cx, settings, still, goes, ("src/z.ts", "two hundred and fifty"));
    }
}

/// The call that `a.ts` got.
fn call(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Point<Pixels> {
    find(&active(ws, cx), cx, ("src/a.ts", false), "far('nine')", "far")
}

fn to_the_call(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    call(ws, cx);
}

#[gpui::test]
fn to_a_definition_and_back(cx: &mut TestAppContext) {
    let goes: Goes = |ws, cx| {
        let at = call(ws, cx);
        cmd_click(cx, at);
    };
    goes_at_once(cx, PLAIN, to_the_call, goes, ("src/far.ts", "export function far"));
    let went: Goes = |ws, cx| {
        let at = call(ws, cx);
        cmd_click(cx, at);
    };
    goes_at_once(cx, PLAIN, went, |_, cx| cx.press("cmd-["), ("src/a.ts", "far('nine')"));
}

#[gpui::test]
fn to_a_reference(cx: &mut TestAppContext) {
    let listed: Goes = |ws, cx| {
        let at = call(ws, cx);
        let review = active(ws, cx);
        review.update(cx, |r, cx| r.find_references(r.name_at(at).unwrap(), cx));
        cx.run_until_parked();
        wait(cx, 1000);
    };
    let last: Goes = |ws, cx| {
        let n = active(ws, cx).read_with(cx, |r, cx| r.list_beside(cx).as_ref().map_or(0, |l| l.read(cx).found().unwrap().hits.len()).max(r.found().map_or(0, |f| f.hits.len())));
        click(cx, &format!("found-{}", n - 1));
    };
    goes_at_once(cx, PLAIN, listed, last, ("src/z.ts", "far('z')"));
}

#[gpui::test]
fn to_a_match_in_another_commit(cx: &mut TestAppContext) {
    let searched: Goes = |ws, cx| {
        let review = active(ws, cx);
        search_commits(&review, cx, "late 280");
        cx.run_until_parked();
    };
    goes_at_once(cx, PLAIN, searched, |ws, cx| active(ws, cx).update(cx, |r, cx| r.step_hit(true, cx)), ("src/late.ts", "// late 280"));
}

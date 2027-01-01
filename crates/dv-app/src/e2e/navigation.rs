//! Going to definitions and references, searching the repository, and back.

use super::*;
use crate::settings::Section;
use crate::found::Scope;
use crate::navigation::{Shows, Spot};
use crate::selection::{SelSide, row_text};
use dv_navigation::Server;
use gpui::{Modifiers, MouseButton, Pixels, Point, point};
use std::time::Duration;

const QUEUE: &str = "export class Queue {\n  ids = new Set<string>()\n\n  /** Drops a client. */\n  drop(id: string): void {\n    this.ids.delete(id)\n  }\n}\n";

fn filler(p: &str, n: usize) -> String {
    lines(n, |i| format!("// {p} {i}"))
}

/// On `feature`, `queue.ts` got `drop`, which `main.ts` and the unchanged `worker.ts` and `tail.ts`
/// call; `legacy.ts` was deleted, and `old.ts` renamed to `new.ts`.
fn clients() -> Fixture {
    let main = |calls: &str| format!("{}{calls}", filler("main", 100));
    let caller = |name: &str| format!("import {{ Queue }} from './queue'\n{}export const {name} = () => new Queue().drop('{name}')\n", filler(name, 120));
    let moved = |tail: &str| format!("export const moved = 1\n{}{tail}", filler("moved", 20));
    let repo = Fixture::new(&[
        ("src/legacy.ts", "export function legacy() {\n  return 1\n}\n".into(), String::new()),
        (
            "src/main.ts",
            main("import { legacy } from './legacy'\nimport { moved } from './old'\nlegacy()\nmoved\n"),
            main("import { Queue } from './queue'\nimport { moved } from './new'\nconst queue = new Queue() // drop\nqueue.drop('a')\nmoved\n"),
        ),
        ("src/old.ts", moved("// old\n"), String::new()),
        ("src/queue.ts", format!("{}export class Queue {{}}\n", filler("queue", 100)), format!("{}{QUEUE}", filler("queue", 100))),
        ("src/tail.ts", caller("tail"), caller("tail")),
        ("src/worker.ts", caller("worker"), caller("worker")),
    ]);
    git(&repo.path, &["rm", "-q", "-f", "src/legacy.ts", "src/old.ts"]);
    std::fs::write(repo.path.join("src/new.ts"), moved("// new\n")).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "--amend", "-m", "change"]);
    repo
}

/// `long` is defined in 42 lines with its comment and `short` in 3, in a file the diff doesn't
/// change; `main.ts` calls both.
fn definitions() -> Fixture {
    let lib = format!(
        "/** Does it all. */\nexport function long() {{\n{}}}\n\nexport function short() {{\n  return 1\n}}\n\nexport function wide() {{\n  return '{}'\n{}}}\n",
        lines(40, |i| format!("  step({i})")),
        "x".repeat(400),
        lines(20, |i| format!("  step({i})")),
    );
    let main = |calls: &str| format!("import {{ long, short, wide }} from './lib'\n{}{calls}", filler("main", 30));
    Fixture::new(&[("src/lib.ts", lib.clone(), lib), ("src/main.ts", main(""), main("long()\nshort()\nwide()\n"))])
}

/// Scrolls to `word` in the line of `path` (of the new side, or the `base`) that contains `line`,
/// and where it is then.
pub(super) fn find(review: &Entity<Review>, cx: &mut VisualTestContext, (path, base): (&str, bool), line: &str, word: &str) -> Point<Pixels> {
    let (row, side) = review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let file = r.file_of(path, base).expect("the file");
        let no = |l: u32| if base { doc.diff.lines[l as usize].old_no } else { doc.diff.lines[l as usize].new_no };
        let at = doc.lines_of(file).find(|&l| no(l) > 0 && doc.diff.line_text(&doc.diff.lines[l as usize]).contains(line)).expect("the line");
        let side = if !doc.split_file(file) { SelSide::Unified } else if base { SelSide::Old } else { SelSide::New };
        (doc.line_row(at).expect("shown") as usize, side)
    });
    scroll_to(review, cx, |r| r.shown.layout.top(row) - 300.);
    review.read_with(cx, |r, _| {
        let start = row_text(r.shown.doc.as_ref().unwrap(), row, side).unwrap().find(line).unwrap() + line.find(word).unwrap();
        let at = r.boxes(row, side, &(start..start + word.len()))[0];
        r.diff_scroll.bounds().origin + point(px(at.x + at.w / 2.), px(at.y - r.scroll_y() + 5.))
    })
}

pub(super) fn cmd_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, command());
    cx.run_until_parked();
}

/// Moves the pointer to `at`, and waits until what is known about a name there shows.
fn hover(cx: &mut VisualTestContext, at: Point<Pixels>, modifiers: Modifiers) {
    cx.simulate_mouse_move(at, None, modifiers);
    cx.run_until_parked();
    wait(cx, 500);
}

pub(super) fn wait(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// What is shown: the tab's file (or `diff`), and where the name gone to is.
fn place(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, Option<String>) {
    active(ws, cx).read_with(cx, |r, _| {
        let file = r.file.as_ref().map_or("diff".to_owned(), |f| f.path.clone());
        let landed = r.nav.landed.as_ref().map(|s: &Spot| {
            let (row, _) = r.row_of_spot(s).expect("in what is shown");
            assert!(on_screen(r, row), "{s:?} is in view");
            format!("{}:{}", s.path, s.line)
        });
        (file, landed)
    })
}

fn at(tab: &str, landed: &str) -> (String, Option<String>) {
    (tab.into(), Some(landed.into()))
}

/// The hits listed, as `path:line`.
pub(super) fn listed(review: &Entity<Review>, cx: &mut VisualTestContext) -> Vec<String> {
    review.read_with(cx, |r, _| r.found().expect("a list").hits.iter().map(|h| format!("{}:{}", h.path, h.line)).collect())
}

fn summary(review: &Entity<Review>, cx: &mut VisualTestContext) -> String {
    review.read_with(cx, |r, _| r.found_summary().to_string())
}

/// Keeps the tab shown.
fn keep(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |w, cx| w.keep_tab(w.active, cx));
    cx.run_until_parked();
}

/// The tabs: a file's name, `~` before a temporary one; and the one shown.
fn tabs(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<String>, usize) {
    ws.read_with(cx, |w, cx| {
        let name = |r: &Review| format!("{}{}", if r.temporary { "~" } else { "" }, r.file.as_ref().map_or("diff", |f| f.name()));
        (w.tabs.iter().map(|t| name(t.read(cx))).collect(), w.active)
    })
}

fn double_click(cx: &mut VisualTestContext, name: &'static str) {
    let position = cx.debug_bounds(name).unwrap().center();
    for click_count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent { position, click_count, button: gpui::MouseButton::Left, ..Default::default() });
        cx.simulate_event(gpui::MouseUpEvent { position, click_count, button: gpui::MouseButton::Left, ..Default::default() });
    }
    cx.run_until_parked();
}

fn has(cx: &mut VisualTestContext, name: &'static str) -> bool {
    cx.debug_bounds(name).is_some()
}

#[gpui::test]
fn a_click_with_cmd_goes_to_the_definition_and_back(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    let y = diff.read_with(cx, |r, _| r.scroll_y());
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), at("src/queue.ts", "src/queue.ts:105"));
    assert!(has(cx, "landed") && !has(cx, "peek"));
    let file = active(&ws, cx);
    let there = file.read_with(cx, |r, _| r.scroll_y());
    assert_eq!(diff.read_with(cx, |r, _| r.scroll_y()), y);

    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(diff.read_with(cx, |r, _| (r.scroll_y(), r.nav.landed.is_none())), (y, true));
    cx.press("cmd-]");
    cx.run_until_parked();
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| r.scroll_y()), there);
    assert_eq!(place(&ws, cx), at("src/queue.ts", "src/queue.ts:105"));
    // By the buttons too; there is nothing further.
    click(cx, "go-back");
    assert_eq!(diff.read_with(cx, |r, _| r.scroll_y()), y);
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(diff.read_with(cx, |r, _| r.scroll_y()), y);
    click(cx, "go-forward");
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| r.scroll_y()), there);
    // And by those on the side of a mouse.
    for (way, to) in [(gpui::NavigationDirection::Back, y), (gpui::NavigationDirection::Forward, there)] {
        cx.simulate_mouse_down(call, gpui::MouseButton::Navigate(way), Modifiers::default());
        cx.simulate_mouse_up(call, gpui::MouseButton::Navigate(way), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(active(&ws, cx).read_with(cx, |r, _| r.scroll_y()), to, "{way:?}");
    }
}

#[gpui::test]
fn resting_on_a_name_shows_its_definition(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    // Passing over a name shows nothing; resting on it shows its definition, without ⌘, and the
    // name stays text.
    cx.simulate_mouse_move(call, None, Modifiers::default());
    cx.run_until_parked();
    wait(cx, 400);
    assert!(!has(cx, "peek"));
    wait(cx, 100);
    assert!(has(cx, "peek") && !has(cx, "link"));
    diff.read_with(cx, |r, _| {
        let Some(Shows::Answer(a)) = r.nav.beside.as_ref().map(|b| b.shows.clone()) else { panic!("an answer") };
        let peek = a.peek.expect("its lines");
        let lines: Vec<_> = peek.lines.map(|l| peek.doc.display_text(l as usize).to_owned()).collect();
        assert_eq!(lines, ["  /** Drops a client. */", "  drop(id: string): void {", "    this.ids.delete(id)", "  }"]);
    });
    // ⌘ makes it a link to click, and leaves the card as it is.
    cx.simulate_modifiers_change(command());
    cx.run_until_parked();
    assert!(has(cx, "link") && has(cx, "peek"));
    cx.simulate_modifiers_change(Modifiers::default());
    cx.run_until_parked();
    assert!(!has(cx, "link") && has(cx, "peek"));
    // Another name waits its own time.
    let class = find(&diff, cx, ("src/main.ts", false), "const queue = new Queue()", "Queue");
    cx.simulate_mouse_move(class, None, Modifiers::default());
    cx.run_until_parked();
    wait(cx, 400);
    assert!(!has(cx, "peek"));
    wait(cx, 100);
    assert!(has(cx, "peek"));
    // The same while the keys go to the search field.
    cx.press("cmd-shift-f");
    hover(cx, call, Modifiers::default());
    assert!(has(cx, "peek"));
    // A keyword, a comment, and beside the text show nothing, with ⌘ too.
    let keyword = find(&diff, cx, ("src/main.ts", false), "const queue", "const");
    hover(cx, keyword, Modifiers::default());
    assert!(!has(cx, "peek"));
    let comment = find(&diff, cx, ("src/main.ts", false), "// drop", "drop");
    hover(cx, comment, command());
    assert!(!has(cx, "link") && !has(cx, "peek"));
    hover(cx, comment + point(px(300.), px(0.)), command());
    assert!(!has(cx, "link") && !has(cx, "peek"));
}

/// The name whose card shows.
fn peeked(review: &Entity<Review>, cx: &mut VisualTestContext) -> Option<String> {
    let shown = has(cx, "peek");
    review.read_with(cx, |r, _| r.nav.beside.as_ref().filter(|_| shown).map(|b| b.name.symbol().to_owned()))
}

#[gpui::test]
fn the_card_beside_a_name_holds_its_definition_and_the_pointer_can_go_in(cx: &mut TestAppContext) {
    let repo = definitions();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let long = find(&diff, cx, ("src/main.ts", false), "long()", "long");
    hover(cx, long, Modifiers::default());
    // All of it, its comment with it, as high as its lines are up to a limit: the rest scrolls.
    let lines = diff.read_with(cx, |r, _| match r.nav.beside.as_ref().map(|b| &b.shows) {
        Some(Shows::Answer(a)) => a.peek.as_ref().expect("its lines").lines.len(),
        _ => panic!("an answer"),
    });
    assert_eq!(lines, 43);
    let line_h = cx.debug_bounds("peek-line-0").unwrap().size.height;
    assert_eq!(cx.debug_bounds("peek-code").unwrap().size.height, line_h * 16.);
    // On the way from the name to it, over another name in between, and on it, it stays.
    let card = cx.debug_bounds("peek").unwrap();
    assert!(card.top() > long.y, "under the name");
    for at in [point(long.x, card.top() - px(1.)), card.center(), point(card.right() - px(8.), card.bottom() - px(8.))] {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
        wait(cx, 1000);
        assert_eq!(peeked(&diff, cx).as_deref(), Some("long"), "{at:?}");
    }
    // Its text is selected there and copied, and the diff's isn't; it stays.
    let text = cx.debug_bounds("peek-text-1").unwrap();
    let col = |c: f32| text.left() + text.size.width * (c / 24.);
    let first = cx.debug_bounds("peek-text-0").unwrap();
    cx.simulate_mouse_down(point(first.left() + text.size.width * (4. / 24.), first.center().y), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(col(6.), text.center().y), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(point(col(6.), text.center().y), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.press("cmd-c");
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some("Does it all. */\nexport"));
    assert_eq!(diff.read_with(cx, |r, _| r.selection_text()), None);
    assert_eq!(peeked(&diff, cx).as_deref(), Some("long"));
    // Its lines scroll, and the diff stays where it is.
    let (top, code) = (diff.read_with(cx, |r, _| r.scroll_y()), cx.debug_bounds("peek-code").unwrap());
    cx.simulate_event(gpui::ScrollEvent { position: code.center(), delta: gpui::ScrollDelta::Pixels(point(px(0.), -line_h * 10.)), ..Default::default() });
    cx.run_until_parked();
    assert!(!has(cx, "peek-line-0") && has(cx, "peek-line-20"));
    assert_eq!(diff.read_with(cx, |r, _| r.scroll_y()), top);
    // Off it and its name, it goes in a moment: the pointer may be on its way back.
    cx.simulate_mouse_move(point(card.right() + px(30.), card.center().y), None, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(peeked(&diff, cx).as_deref(), Some("long"));
    wait(cx, 400);
    assert_eq!(peeked(&diff, cx), None);
    // A short one is as high as its lines.
    let short = find(&diff, cx, ("src/main.ts", false), "short()", "short");
    hover(cx, short, Modifiers::default());
    assert_eq!(cx.debug_bounds("peek-code").unwrap().size.height, line_h * 3.);
}

/// A pointer that misses the card by a little has time to get to it, whatever it crosses.
#[gpui::test]
fn the_card_waits_for_a_pointer_that_strays(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let other = find(&diff, cx, ("src/main.ts", false), "const queue = new Queue()", "Queue");
    let name = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    let other = point(other.x, name.y - px(crate::theme::metrics().line_h));
    let stray = |cx: &mut VisualTestContext, at: Point<Pixels>, ms: u64| {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
        wait(cx, ms);
    };
    hover(cx, name, Modifiers::default());
    let card = cx.debug_bounds("peek").unwrap().center();
    let outside = point(px(3.), px(3.));
    // Over another name or outside the code, from the name as from the card.
    for from in [name, card] {
        for at in [other, outside] {
            stray(cx, from, 1000);
            stray(cx, at, 150);
            assert_eq!(peeked(&diff, cx).as_deref(), Some("drop"), "{from:?} to {at:?}");
            // Back in time, it has all of its time again.
            stray(cx, card, 50);
            stray(cx, at, 150);
            assert_eq!(peeked(&diff, cx).as_deref(), Some("drop"), "{from:?} to {at:?} again");
        }
    }
    wait(cx, 100);
    assert_eq!(peeked(&diff, cx), None);
    // Another name that is rested on shows its own card, as soon as from anywhere else.
    hover(cx, name, Modifiers::default());
    stray(cx, other, 400);
    assert_eq!(peeked(&diff, cx), None);
    wait(cx, 100);
    assert_eq!(peeked(&diff, cx).as_deref(), Some("Queue"));
    // A press in the code is about the code.
    stray(cx, name, 100);
    assert_eq!(peeked(&diff, cx).as_deref(), Some("Queue"));
    cx.simulate_mouse_down(name, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(peeked(&diff, cx), None);
}

#[gpui::test]
fn a_long_line_in_the_card_scrolls_sideways(cx: &mut TestAppContext) {
    let repo = definitions();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let wide = find(&diff, cx, ("src/main.ts", false), "wide()", "wide");
    hover(cx, wide, Modifiers::default());
    assert_eq!(peeked(&diff, cx).as_deref(), Some("wide"));
    // Wider than the card: a bar tells, and a swipe moves the text, not its numbers or its lines.
    assert!(has(cx, "peek-hbar"), "a bar for what is out of view");
    let code = cx.debug_bounds("peek-code").unwrap();
    let (number, text, first) = (cx.debug_bounds("peek-number-1").unwrap(), cx.debug_bounds("peek-text-1").unwrap(), cx.debug_bounds("peek-line-0").unwrap());
    let swipe = |cx: &mut VisualTestContext, delta: gpui::ScrollDelta, modifiers: Modifiers| {
        cx.simulate_event(gpui::ScrollEvent { position: code.center(), delta, modifiers, ..Default::default() });
        cx.run_until_parked();
    };
    swipe(cx, gpui::ScrollDelta::Pixels(point(px(-200.), px(0.))), Modifiers::default());
    assert_eq!(cx.debug_bounds("peek-text-1").unwrap().left(), text.left() - px(200.));
    assert_eq!(cx.debug_bounds("peek-number-1").unwrap(), number);
    assert_eq!(cx.debug_bounds("peek-line-0").unwrap().top(), first.top(), "it didn't scroll down");
    // As far as the line's end, and no further.
    swipe(cx, gpui::ScrollDelta::Pixels(point(px(-100_000.), px(0.))), Modifiers::default());
    let end = cx.debug_bounds("peek-text-1").unwrap();
    assert!(end.right() <= code.right() && end.right() > code.right() - px(40.), "{end:?} in {code:?}");
    // A wheel with shift goes sideways too, and only sideways: down for the list is right here.
    swipe(cx, gpui::ScrollDelta::Lines(point(0., 1.)), Modifiers::shift());
    let back = cx.debug_bounds("peek-text-1").unwrap();
    assert!(back.left() > end.left());
    swipe(cx, gpui::ScrollDelta::Lines(point(0., -1.)), Modifiers::shift());
    assert!(cx.debug_bounds("peek-text-1").unwrap().left() < back.left());
    assert_eq!(cx.debug_bounds("peek-line-0").unwrap().top(), first.top(), "it didn't scroll down");
    // What is selected is what the pointer went over.
    swipe(cx, gpui::ScrollDelta::Pixels(point(px(-100_000.), px(0.))), Modifiers::default());
    let char_w = end.size.width / 411.;
    let y = end.center().y;
    cx.simulate_mouse_down(point(end.left() + char_w * 408.2, y), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(end.right() + px(2.), y), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(point(end.right() + px(2.), y), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.press("cmd-c");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("xx'"));
    // A wheel without shift scrolls it down.
    swipe(cx, gpui::ScrollDelta::Lines(point(0., -2.)), Modifiers::default());
    assert!(cx.debug_bounds("peek-line-0").is_none_or(|b| b.top() < first.top()), "down");
    // Held on it, a press keeps it however far the pointer goes; let go there, it goes.
    let bar = cx.debug_bounds("peek-hbar").unwrap();
    cx.simulate_mouse_down(bar.center(), MouseButton::Left, Modifiers::default());
    let away = point(px(3.), px(3.));
    cx.simulate_mouse_move(away, Some(MouseButton::Left), Modifiers::default());
    cx.run_until_parked();
    wait(cx, 1000);
    assert_eq!(peeked(&diff, cx).as_deref(), Some("wide"), "held");
    cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    wait(cx, 400);
    assert_eq!(peeked(&diff, cx), None);
    // One that fits has no bar.
    let short = find(&diff, cx, ("src/main.ts", false), "short()", "short");
    hover(cx, short, Modifiers::default());
    assert_eq!(peeked(&diff, cx).as_deref(), Some("short"));
    assert!(!has(cx, "peek-hbar"));
}

#[gpui::test]
fn resting_on_a_definition_says_so_and_offers_its_references(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let definition = find(&diff, cx, ("src/queue.ts", false), "drop(id: string)", "drop");
    hover(cx, definition, Modifiers::default());
    assert!(has(cx, "note-references") && !has(cx, "peek"), "its own lines are there already");
    // It is a link all the same: a click there lists where it is used, as the note does.
    cx.simulate_modifiers_change(command());
    cx.run_until_parked();
    assert!(has(cx, "link") && !has(cx, "peek"));
    click(cx, "note-references");
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| (r.scope(), r.query.clone())), (Scope::References, "drop".into()));
}

#[gpui::test]
fn a_name_on_the_old_side_is_looked_up_there(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    for split in [false, true] {
        if split {
            cx.dispatch_action(crate::actions::ViewSplit);
            cx.run_until_parked();
        }
        assert_eq!(diff.read_with(cx, |r, _| r.split), split);
        let call = find(&diff, cx, ("src/main.ts", true), "legacy()", "legacy");
        cmd_click(cx, call);
        assert_eq!(place(&ws, cx), at("src/legacy.ts", "src/legacy.ts:1"), "in the deleted file");
        click(cx, "go-back");
        let use_of = find(&diff, cx, ("src/main.ts", true), "moved } from './old'", "moved");
        cmd_click(cx, use_of);
        let landed = active(&ws, cx).read_with(cx, |r, _| r.nav.landed.clone()).unwrap();
        assert_eq!((landed.path.as_str(), landed.line, landed.version.base), ("src/old.ts", 1, true), "under its old name");
        click(cx, "go-back");
    }
}

#[gpui::test]
fn cmd_r_over_a_name_lists_its_references(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    focus_diff(&diff, cx);
    hover(cx, call, command());
    cx.press("cmd-r");
    cx.run_until_parked();
    assert_eq!(active(&ws, cx).read_with(cx, |r, _| (r.scope(), r.query.clone())), (Scope::References, "drop".into()));
}

#[gpui::test]
fn references_are_listed_and_open_beside_their_list(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    hover(cx, call, Modifiers::default());
    focus_diff(&diff, cx);
    cx.press("r");
    cx.run_until_parked();
    let results = active(&ws, cx);
    assert_ne!(results, diff);
    assert_eq!(diff.read_with(cx, |r, _| (r.scope(), r.query.clone())), (Scope::Diff, String::new()));
    assert_eq!(place(&ws, cx), at("src/main.ts", "src/main.ts:104"));
    assert_eq!(results.read_with(cx, |r, _| (r.scope(), r.query.clone())), (Scope::References, "drop".into()));
    // The definition, uses in this file, then the others. Not the word in a comment.
    let all = ["src/queue.ts:105", "src/main.ts:104", "src/tail.ts:122", "src/worker.ts:122"];
    assert_eq!(listed(&results, cx), all);
    assert_eq!(summary(&results, cx), "3 in 3 files");
    results.read_with(cx, |r, _| assert_eq!(r.highlights().0.matches.len(), 1, "only this file is marked"));

    // One in another file: in the same tab, with the list beside it.
    click(cx, "found-2");
    assert_eq!(place(&ws, cx), at("src/tail.ts", "src/tail.ts:122"));
    assert_eq!(summary(&results, cx), "2 / 3");
    assert!(has(cx, "found-3"), "the list is still there");
    cx.press("n");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/worker.ts", "src/worker.ts:122"));
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 2);
    // The source is in the results tab, leaving the diff alone.
    click(cx, "found-1");
    assert_eq!(place(&ws, cx), at("src/main.ts", "src/main.ts:104"));
    // Back through them, the tab's earlier file too.
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/worker.ts", "src/worker.ts:122"));
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/tail.ts", "src/tail.ts:122"));
    assert!(has(cx, "found-3"), "with their list");
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 2);
    cx.press("cmd-] cmd-]");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/main.ts", "src/main.ts:104"));
}

#[gpui::test]
fn the_definition_itself_leads_to_its_references(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let own = find(&diff, cx, ("src/queue.ts", false), "drop(id", "drop");
    cmd_click(cx, own);
    let results = active(&ws, cx);
    assert_ne!(diff, results);
    assert_eq!(results.read_with(cx, |r, _| r.scope()), Scope::References);
    assert_eq!(listed(&results, cx).len(), 4);
    // Typing looks for another text; that isn't a reference.
    results.update_in(cx, |r, window, cx| r.set_query_text("Queue", window, cx));
    cx.run_until_parked();
    assert_eq!(results.read_with(cx, |r, _| r.scope()), Scope::Repository);
}

#[gpui::test]
fn a_name_without_a_definition_says_so(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "export {}\n".into(), "export {}\nmissing()\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("a.ts", false), "missing()", "missing");
    // Pointed at, too; and the pointer can go to what is said.
    hover(cx, call, command());
    assert!(!has(cx, "link") && has(cx, "note"), "nothing to go to");
    let note = cx.debug_bounds("note-search").unwrap().center();
    cx.simulate_mouse_move(note, None, Modifiers::default());
    cx.run_until_parked();
    wait(cx, 1000);
    assert!(has(cx, "note"));
    hover(cx, point(px(2.), px(2.)), Modifiers::default());
    assert!(!has(cx, "note"));
    cmd_click(cx, call);
    assert!(has(cx, "note"));
    cx.press("escape");
    cx.run_until_parked();
    assert!(!has(cx, "note"));
    // It can be searched for as text.
    cmd_click(cx, call);
    click(cx, "note-search");
    wait(cx, 200);
    assert!(!has(cx, "note"));
    assert_eq!(diff.read_with(cx, |r, _| (r.scope(), r.query.clone())), (Scope::Repository, "missing".into()));
    assert_eq!(listed(&diff, cx), ["a.ts:2"]);
}

#[gpui::test]
fn the_search_covers_the_repository_on_request(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    assert!(!has(cx, "scope-repository"), "nothing is searched");
    cx.press("cmd-shift-f");
    cx.simulate_input("drop");
    cx.run_until_parked();
    assert!(has(cx, "scope-repository") && diff.read_with(cx, |r, _| r.found().is_none()));
    click(cx, "scope-repository");
    wait(cx, 200);
    // Files in the diff first, then the others; the old side isn't what is searched.
    assert_eq!(listed(&diff, cx), ["src/main.ts:103", "src/main.ts:104", "src/queue.ts:104", "src/queue.ts:105", "src/tail.ts:122", "src/worker.ts:122"]);
    assert_eq!(summary(&diff, cx), "6 in 4 files");
    diff.read_with(cx, |r, _| assert_eq!(r.highlights().0.matches.len(), 4, "those in the diff are marked"));
    // Enter goes through them, and leaves the keys in the field.
    cx.press("enter enter enter enter enter");
    cx.run_until_parked();
    assert_eq!((place(&ws, cx), summary(&diff, cx)), (at("src/tail.ts", "src/tail.ts:122"), "5 / 6".into()));
    cx.press("enter");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/worker.ts", "src/worker.ts:122"));
    // The same options as for the diff.
    diff.update_in(cx, |r, window, cx| {
        r.set_query_text("^\\s+DROP\\(", window, cx);
        r.toggle_search_opt(|o| o.regex = true, cx);
    });
    wait(cx, 200);
    assert_eq!(listed(&diff, cx), ["src/queue.ts:105"]);
    diff.update(cx, |r, cx| r.toggle_search_opt(|o| o.case_sensitive = true, cx));
    wait(cx, 200);
    assert!(listed(&diff, cx).is_empty());
    diff.update_in(cx, |r, window, cx| r.set_query_text("(", window, cx));
    wait(cx, 200);
    assert!(listed(&diff, cx).is_empty(), "not a regex");
    diff.update_in(cx, |r, window, cx| r.set_query_text("", window, cx));
    cx.run_until_parked();
    assert_eq!(diff.read_with(cx, |r, _| r.scope()), Scope::Diff);
}

#[gpui::test]
fn the_repository_is_searched_again_when_its_files_changed(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let diff = active(&ws, cx);
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("needle".into()), window, cx));
    wait(cx, 200);
    assert!(listed(&diff, cx).is_empty());
    come_back(cx, || std::fs::write(repo.path.join("d.ts"), "// needle\n").unwrap());
    wait(cx, 200);
    assert_eq!(listed(&diff, cx), ["d.ts:1"], "an untracked file too");
}

/// Of a comparison that couldn't be read, the repository search has nothing to show: not what it
/// found before.
#[gpui::test]
fn a_repository_search_without_a_diff_shows_nothing_found_before(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("second".into()), window, cx));
    wait(cx, 200);
    assert_eq!(listed(&diff, cx).len(), 1);
    diff.update(cx, |r, cx| r.load_doc(DiffSpec::direct("main", "no-such-branch"), cx));
    cx.run_until_parked();
    assert!(diff.read_with(cx, |r, _| matches!(r.state, crate::review::LoadState::Failed(_))));
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("notfound".into()), window, cx));
    wait(cx, 200);
    assert!(diff.read_with(cx, |r, _| r.found().is_none()));
    assert_eq!(diff.read_with(cx, |r, _| r.found_summary()), "");
}

#[gpui::test]
fn a_file_on_its_own_searches_the_repository(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    diff.update(cx, |r, cx| {
        let f = file_index(r, "src/main.ts");
        r.open_file(f, None, cx)
    });
    cx.run_until_parked();
    let file = active(&ws, cx);
    ws.update_in(cx, |w, window, cx| w.close_tab(0, window, cx));
    cx.run_until_parked();
    assert_eq!(active(&ws, cx), file);
    assert!(!has(cx, "scope-repository"));
    cx.press("cmd-shift-f");
    cx.simulate_input("Queue().drop");
    wait(cx, 200);
    assert_eq!(listed(&file, cx), ["src/tail.ts:122", "src/worker.ts:122"]);
    cx.press("enter");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/tail.ts", "src/tail.ts:122"));
    assert!(has(cx, "found-1"), "beside it");
}

#[gpui::test]
fn files_opened_from_each_other_are_of_one_diff(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let open_from_shown = |cx: &mut VisualTestContext, path: &str| {
        let file = crate::file_tab::FileRef { path: path.into(), version: active(&ws, cx).read_with(cx, |r, _| r.version(false)).unwrap() };
        active(&ws, cx).update(cx, |_, cx| cx.emit(crate::review::ReviewEvent::OpenFile { file, line: None, keep: false, preview: None }));
        cx.run_until_parked();
        active(&ws, cx)
    };
    let tail = open_from_shown(cx, "src/tail.ts");
    keep(&ws, cx);
    let worker = open_from_shown(cx, "src/worker.ts");
    assert_eq!(open_from_shown(cx, "src/tail.ts"), tail);
    let diff = ws.read_with(cx, |w, _| w.tabs[0].clone());
    for file in [tail, worker] {
        assert_eq!(file.read_with(cx, |r, cx| r.diff_of(cx)), Some(diff.clone()));
    }
}

#[gpui::test]
fn back_opens_a_file_again_that_was_closed(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("Queue().drop".into()), window, cx));
    wait(cx, 200);
    click(cx, "found-0");
    let tail = at("src/tail.ts", "src/tail.ts:122");
    assert_eq!(place(&ws, cx), tail);
    // To the definition, which takes its tab, and that is closed.
    let file = active(&ws, cx);
    let call = find(&file, cx, ("src/tail.ts", false), "new Queue().drop", "drop");
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), at("src/queue.ts", "src/queue.ts:105"));
    ws.update_in(cx, |w, window, cx| w.close_tab(1, window, cx));
    cx.run_until_parked();
    assert_eq!(active(&ws, cx), diff, "what the files were opened from");
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx).0, "src/tail.ts");
    assert!(has(cx, "found-0"), "beside the search it is from");
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 2);
}

#[gpui::test]
fn a_language_turned_off_is_not_looked_up(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    cx.press("cmd-,");
    settings::go_to(cx, Section::Navigation);
    click(cx, "language-typescript");
    cx.press("escape");
    cx.run_until_parked();
    let off = cx.update(|_, _| crate::persist::Settings::load(&crate::persist::dir().join("settings.json")).navigation.off);
    assert_eq!(off, ["typescript"], "kept");
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    hover(cx, call, command());
    assert!(!has(cx, "link"));
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), ("diff".into(), None));
}

/// Types a command of the menu that is open, by its place.
fn pick(cx: &mut VisualTestContext, place: usize) {
    for _ in 0..place {
        cx.press("down");
    }
    cx.press("enter");
    cx.run_until_parked();
}

fn servers(cx: &mut VisualTestContext) -> Vec<Server> {
    cx.update(|_, cx| crate::settings::settings(cx).navigation.servers)
}

#[gpui::test]
fn a_server_of_the_users_is_set_up_in_the_settings(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    settings::scroll_to(&ws, cx, "add-language");
    click(cx, "add-language");
    // The last one is any other.
    pick(cx, dv_navigation::servers::OFFERS.len() + 1);
    let next = |cx: &mut VisualTestContext, text: &str| {
        cx.update(|window, cx| window.focus_next(cx));
        cx.simulate_input(text);
        cx.run_until_parked();
    };
    cx.simulate_input("Zig");
    next(cx, ".zig, zon");
    next(cx, "/bin/nothing-there");
    assert!(servers(cx).is_empty(), "there is no such program");
    cx.press("cmd-a");
    cx.simulate_input("/bin/cat");
    next(cx, "--log 'a b'");
    next(cx, "{\"a\": ");
    cx.simulate_input("1}");
    cx.run_until_parked();
    let [server] = &servers(cx)[..] else { panic!("one server") };
    assert_eq!((server.language.as_str(), server.command.as_str()), ("zig", "/bin/cat"));
    assert_eq!((&server.extensions[..], &server.args[..]), (&["zig".to_owned(), "zon".into()][..], &["--log".to_owned(), "a b".into()][..]));
    assert_eq!(server.settings, serde_json::json!({"a": 1}));
    settings::scroll_to(&ws, cx, "remove-server-0");
    click(cx, "remove-server-0");
    assert!(servers(cx).is_empty() && !has(cx, "remove-server-0"));
}

#[gpui::test]
fn a_server_offered_is_filled_in(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    settings::scroll_to(&ws, cx, "add-language");
    let below = cx.debug_bounds("add-language").unwrap();
    click(cx, "add-language");
    pick(cx, 1);
    let offer = dv_navigation::servers::OFFERS[0];
    // It is in effect if it is on this machine; if it isn't, the row says so.
    let there = dv_navigation::executable(offer.name).is_some();
    assert_eq!(servers(cx), if there { vec![offer.server(&crate::language_servers::cache())] } else { Vec::new() });
    assert!(has(cx, "remove-server-0") && cx.debug_bounds("add-language").unwrap().top() > below.top(), "its details are open");
    // Escape closes the menu, and the settings only after that.
    settings::scroll_to(&ws, cx, "add-language");
    click(cx, "add-language");
    cx.press("escape");
    cx.run_until_parked();
    assert!(has(cx, "settings-close"));
}

#[gpui::test]
fn a_server_the_app_knows_is_tuned_in_the_settings(cx: &mut TestAppContext) {
    use crate::language_servers::{Found, State, set};
    use dv_navigation::servers::Known;
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    settings::go_to(cx, Section::Navigation);
    let found = Found { program: "/bin/cat".into(), version: "1".into(), ours: None };
    cx.update(|_, cx| set(Known::RustAnalyzer, State::Ready(found), cx));
    cx.run_until_parked();
    let row = cx.debug_bounds("details-rust").unwrap();
    assert!(!has(cx, "program-rust"));
    click(cx, "details-rust");
    assert!(has(cx, "program-rust"));
    assert_eq!(cx.debug_bounds("details-rust").unwrap().origin, row.origin, "the row stays where it is");
    let at = cx.debug_bounds("program-rust").unwrap().center();
    // The fields are under the program.
    let type_in = |cx: &mut VisualTestContext, below: f32, text: &str| {
        cx.simulate_click(at + gpui::point(px(0.), px(below)), Modifiers::default());
        cx.simulate_input(text);
        cx.run_until_parked();
    };
    type_in(cx, 36., "-v --log-file 'a b'");
    type_in(cx, 72., "{\"cargo\": {\"features\": \"all\"}, \"lru\": 1}");
    let server = cx.update(|_, cx| crate::language_servers::server(Known::RustAnalyzer, cx)).unwrap();
    assert_eq!(server.args, ["-v", "--log-file", "a b"]);
    assert_eq!((&server.settings["cargo"]["features"], &server.settings["lru"]), (&serde_json::json!("all"), &serde_json::json!(1)));
    assert!(server.settings["cargo"]["targetDir"].is_string(), "the app's own are kept");
    // What isn't JSON changes nothing.
    cx.simulate_input(",");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| crate::language_servers::server(Known::RustAnalyzer, cx)), Some(server));
    click(cx, "details-rust");
    assert!(!has(cx, "program-rust"));
    let _ = ws;
}

#[gpui::test]
fn what_runs_is_shown_with_its_language(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    settings::go_to(cx, Section::Navigation);
    let pane = ws.read_with(cx, |w, cx| w.settings().unwrap().read(cx).navigation.clone());
    let runs = |cx: &mut VisualTestContext, languages: &[Option<&str>]| {
        let of = |l: &Option<&str>| dv_navigation::Running { language: l.map(str::to_owned), root: repo.path.clone(), memory: 1_234_567_890, busy: Some("Indexing 43%".into()) };
        let running = languages.iter().map(of).collect();
        pane.update(cx, |p, cx| p.take_running(running, cx));
        cx.run_until_parked();
    };
    let can_stop = |cx: &mut VisualTestContext| (has(cx, "stop-typescript"), has(cx, "stop-rust"));
    click(cx, "details-typescript");
    click(cx, "details-rust");
    let below = cx.debug_bounds("details-python").unwrap();
    for (languages, shows) in [(&[None][..], (true, false)), (&[None, Some("rust")], (true, true)), (&[Some("rust"), Some("zig")], (false, true)), (&[], (false, false))] {
        runs(cx, languages);
        assert_eq!(can_stop(cx), shows, "{languages:?}");
        assert_eq!((has(cx, "restart-typescript"), has(cx, "restart-rust")), shows);
        assert_eq!(cx.debug_bounds("details-python").unwrap(), below, "nothing moves");
    }
}

/// A repository with Python in its working tree, and a server for it that finds `greet` in
/// `lib.py`.
fn python() -> (Fixture, Server) {
    let repo = Fixture::new(&[
        ("lib.py", "def greet():\n    return 1\n".into(), "def greet():\n    return 1\n".into()),
        ("main.py", "import lib\n".into(), "import lib\nlib.greet()\n".into()),
    ]);
    let state = repo.path.join(".git/fake");
    std::fs::create_dir_all(&state).unwrap();
    let script = state.join("fake_server.py");
    std::fs::write(&script, include_str!("../../../dv-navigation/src/lsp/fake_server.py")).unwrap();
    let uri = format!("file://{}", repo.path.join("lib.py").display());
    let range = serde_json::json!({"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 9}});
    let table = serde_json::json!({"textDocument/definition": [{"uri": uri, "range": range}], "textDocument/references": []});
    std::fs::write(state.join("table"), table.to_string()).unwrap();
    let arg = |p: PathBuf| p.display().to_string();
    let server = Server {
        language: "python".into(),
        extensions: vec!["py".into()],
        command: dv_navigation::executable("python3").expect("python3").display().to_string(),
        args: vec![arg(script), arg(state.join("table")), arg(state.join("log")), "fake".into(), "utf-8".into()],
        settings: serde_json::Value::Null,
        project_files: Vec::new(),
    };
    (repo, server)
}

fn serve(cx: &mut VisualTestContext, server: Server) {
    cx.update(|_, cx| crate::settings::update(cx, |s| s.navigation.servers.push(server)));
}

/// What the server of [`python`] answers.
fn answers(repo: &Fixture, table: serde_json::Value) {
    std::fs::write(repo.path.join(".git/fake/table"), table.to_string()).unwrap();
}

#[gpui::test]
fn a_language_server_is_asked_unless_it_is_off_in_the_repository(cx: &mut TestAppContext) {
    let (repo, server) = python();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    serve(cx, server);
    let log = repo.path.join(".git/fake/log");
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    assert!(!log.exists(), "it starts once it is asked something");
    hover(cx, call, Modifiers::default());
    assert_eq!(peeked(&diff, cx).as_deref(), Some("greet"));
    cmd_click(cx, call);
    // lib.py isn't in the diff.
    assert_eq!(place(&ws, cx), at("lib.py", "lib.py:1"));
    let turn = |cx: &mut VisualTestContext| {
        cx.press("cmd-,");
        settings::go_to(cx, Section::Navigation);
        settings::scroll_to(&ws, cx, "repository-0");
        click(cx, "repository-0");
        cx.press("escape");
        cx.run_until_parked();
        click(cx, "tab-0");
    };
    let runs = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::settings::settings(cx).navigation.runs_in(&repo.path));
    turn(cx);
    assert!(!runs(cx));
    // It is no link there, and a key says why.
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    hover(cx, call, command());
    assert!(!has(cx, "link") && !has(cx, "note"));
    diff.update_in(cx, |r, window, cx| r.go_to_definition(r.name_at(call).unwrap(), window, cx));
    cx.run_until_parked();
    assert!(has(cx, "note"));
    cx.press("escape");
    turn(cx);
    assert!(runs(cx));
    hover(cx, call, Modifiers::default());
    assert_eq!(peeked(&diff, cx).as_deref(), Some("greet"));
    // Its tabs are still there, and it can be added again.
    turn(cx);
    ws.update(cx, |w, cx| w.remove_repo(0, cx));
    assert!(!runs(cx));
}

/// However long it takes, and also where a click asks: what is pointed at is never silent.
#[gpui::test]
fn a_lookup_on_its_way_says_so(cx: &mut TestAppContext) {
    let (repo, server) = python();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    serve(cx, server);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    let held = hold("lookup");
    cx.simulate_mouse_move(call, None, Modifiers::default());
    cx.run_until_parked();
    wait(cx, 400);
    assert!(!has(cx, "looking"), "passing over a name shows nothing");
    wait(cx, 100);
    assert!(has(cx, "looking"));
    wait(cx, 60_000);
    assert!(has(cx, "looking"));
    // A click meanwhile goes there once it is found.
    cmd_click(cx, call);
    assert!(has(cx, "looking"), "it stays as it is");
    release(held, cx);
    assert_eq!(place(&ws, cx), at("lib.py", "lib.py:1"));
    assert!(!has(cx, "looking"));
}

/// The diff can be there before the repository was read.
#[gpui::test]
fn a_name_pointed_at_early_is_looked_up_once_the_repository_is_read(cx: &mut TestAppContext) {
    let (repo, server) = python();
    let held = hold("info");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    serve(cx, server);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    hover(cx, call, Modifiers::default());
    assert!(has(cx, "looking"));
    release(held, cx);
    wait(cx, 100);
    assert_eq!(peeked(&diff, cx).as_deref(), Some("greet"));
}

#[gpui::test]
fn a_lookup_that_fails_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (repo, server) = python();
    let table = std::fs::read_to_string(repo.path.join(".git/fake/table")).unwrap();
    answers(&repo, serde_json::json!({"textDocument/definition": null, "crash": true}));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    serve(cx, server);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    let failure = |cx: &mut VisualTestContext| diff.read_with(cx, |r, _| match r.nav.beside.as_ref().map(|b| &b.shows) {
        Some(Shows::Failed(f)) => Some((f.failure.why.clone(), f.failure.said.clone())),
        _ => None,
    });
    let stopped = Some(("The language server stopped".to_owned(), Some("reading\npanicked at src/main.rs:1".to_owned())));
    hover(cx, call, command());
    assert!(has(cx, "failed") && has(cx, "failed-said") && !has(cx, "link"));
    assert_eq!(failure(cx), stopped);
    // Asked again from there: it still fails, then it answers. The card stays, though the pointer
    // is where the button was, and nothing is gone to.
    click(cx, "failed-again");
    assert_eq!(failure(cx), stopped);
    std::fs::write(repo.path.join(".git/fake/table"), table).unwrap();
    click(cx, "failed-again");
    assert_eq!(peeked(&diff, cx).as_deref(), Some("greet"));
    let away = cx.debug_bounds("peek").unwrap().bottom_right() + point(px(60.), px(60.));
    cx.simulate_mouse_move(away, None, Modifiers::default());
    cx.run_until_parked();
    wait(cx, 1000);
    assert_eq!(peeked(&diff, cx).as_deref(), Some("greet"));
    assert!(active(&ws, cx) == diff);
    cx.press("escape");
    cx.run_until_parked();
    assert_eq!(peeked(&diff, cx), None);
    // After a click, it goes there.
    answers(&repo, serde_json::json!({"textDocument/definition": null, "crash": true}));
    cmd_click(cx, call);
    assert_eq!(failure(cx), stopped);
    click(cx, "failed-settings");
    assert!(ws.read_with(cx, |w, cx| w.settings().is_some_and(|s| s.read(cx).shown() == Section::Navigation)));
}

#[gpui::test]
fn words_in_a_string_are_not_said_to_be_undefined(cx: &mut TestAppContext) {
    let (repo, server) = python();
    std::fs::write(repo.path.join("main.py"), "import lib\nlib.greet('some words')\n").unwrap();
    answers(&repo, serde_json::json!({"textDocument/definition": null}));
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    serve(cx, server);
    let word = find(&diff, cx, ("main.py", false), "lib.greet('some words')", "words");
    hover(cx, word, Modifiers::default());
    assert!(!has(cx, "note") && !has(cx, "looking"));
    let call = find(&diff, cx, ("main.py", false), "lib.greet(", "greet");
    hover(cx, call, Modifiers::default());
    assert!(has(cx, "note-search"));
    // Asked with a click, that is said of any word.
    cmd_click(cx, word);
    assert!(has(cx, "note-search"));
}

#[gpui::test]
fn the_definition_shows_when_the_settings_say(cx: &mut TestAppContext) {
    use crate::persist::Definitions;
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    let away = gpui::point(px(2.), px(2.));
    // Without ⌘ and with it: whether the card shows, and whether the name is a link.
    for (when, resting, held) in [(Definitions::Hover, (true, false), (true, true)), (Definitions::Command, (false, false), (true, true)), (Definitions::Never, (false, false), (false, true))] {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.navigation.definitions = when));
        for (modifiers, shows) in [(Modifiers::default(), resting), (command(), held)] {
            hover(cx, away, Modifiers::default());
            wait(cx, 400);
            hover(cx, call, modifiers);
            assert_eq!((has(cx, "peek"), has(cx, "link")), shows, "{when:?}, {modifiers:?}");
        }
    }
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), at("src/queue.ts", "src/queue.ts:105"), "it is gone to all the same");
}

#[gpui::test]
fn a_language_server_isnt_asked_about_another_version(cx: &mut TestAppContext) {
    let (repo, server) = python();
    git(&repo.path, &["checkout", "-q", "main"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    serve(cx, server);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    hover(cx, call, Modifiers::default());
    assert!(has(cx, "note"));
    cmd_click(cx, call);
    assert!(has(cx, "note") && !repo.path.join(".git/fake/log").exists());
    // Once it is checked out, the server reads the same files.
    git(&repo.path, &["checkout", "-q", "feature"]);
    cx.press("escape");
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), at("lib.py", "lib.py:1"));
}

#[gpui::test]
fn a_lookup_waits_for_a_server_to_be_installed(cx: &mut TestAppContext) {
    use crate::language_servers::{Found, State, set};
    use dv_navigation::servers::Known;
    use std::os::unix::fs::PermissionsExt;
    let (repo, server) = python();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    let state = |cx: &mut VisualTestContext, state: State| {
        cx.update(|_, cx| set(Known::Ty, state, cx));
        cx.run_until_parked();
    };
    state(cx, State::Missing);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    // Resting on a name offers it as a click does.
    hover(cx, call, Modifiers::default());
    click(cx, "need-later");
    assert!(!has(cx, "need"));
    cmd_click(cx, call);
    assert!(has(cx, "need-install"));
    state(cx, State::Installing);
    assert!(has(cx, "need") && !has(cx, "need-install"), "nothing to press meanwhile");
    state(cx, State::Failed("No connection".into()));
    assert!(has(cx, "need-install"), "it can be tried again");
    // The one installed is a program of its own.
    let program = repo.path.join(".git/fake/ty");
    let quoted: Vec<String> = [&server.command].into_iter().chain(&server.args).map(|a| format!("'{a}'")).collect();
    std::fs::write(&program, format!("#!/bin/sh\nexec {}\n", quoted.join(" "))).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ready = State::Ready(Found { program, version: "1".into(), ours: Some(1) });
    state(cx, ready.clone());
    assert_eq!(place(&ws, cx), at("lib.py", "lib.py:1"), "and the lookup goes on");

    // On the first hover, discovery may still be running. No need to move the pointer again.
    click(cx, "go-back");
    state(cx, State::Unknown);
    hover(cx, call, command());
    assert!(!has(cx, "peek") && has(cx, "looking"));
    state(cx, ready);
    assert!(has(cx, "peek"));
}

#[gpui::test]
fn the_outline_goes_when_its_line_is_edited(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let diff = active(&ws, cx);
    diff.update_in(cx, |r, window, cx| r.search_repository_for(Some("b7 = 7".into()), window, cx));
    wait(cx, 200);
    click(cx, "found-0");
    assert_eq!(place(&ws, cx), at("diff", "b.ts:27"));
    let write = |f: &dyn Fn(String) -> String| {
        let path = repo.path.join("b.ts");
        std::fs::write(&path, f(std::fs::read_to_string(&path).unwrap())).unwrap();
    };
    come_back(cx, || write(&|s| s.replace("b9 = 9", "b9 = 99")));
    assert!(diff.read_with(cx, |r, _| r.nav.landed.is_some()), "another line changed");
    come_back(cx, || write(&|s| format!("// first\n{s}")));
    assert!(diff.read_with(cx, |r, _| r.nav.landed.is_none()), "another line is there now");
}

#[gpui::test]
fn a_name_gone_to_is_in_view_sideways_too(cx: &mut TestAppContext) {
    let far = |name: &str| format!("{}/* {} */ export const {name} = 1\n{}", filler("above", 60), "x".repeat(400), filler("below", 60));
    let uses = "import { other } from './other'\nimport { hidden } from './hidden'\nother\nhidden\n";
    let repo = Fixture::new(&[
        ("hidden.ts", far("hidden"), far("hidden") + "// changed\n"),
        ("main.ts", String::new(), uses.into()),
        ("other.ts", far("other"), far("other")),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    for name in ["hidden", "other"] {
        let call = find(&diff, cx, ("main.ts", false), &format!("import {{ {name}"), name);
        cmd_click(cx, call);
        let path = format!("{name}.ts");
        assert_eq!(place(&ws, cx), at(&path, &format!("{path}:61")));
        active(&ws, cx).read_with(cx, |r, _| {
            let spot = r.nav.landed.clone().unwrap();
            let (row, side) = r.row_of_spot(&spot).unwrap();
            let shown = r.boxes(row, side, &spot.range)[0];
            let width = r.code_width(r.file_of(&path, false).unwrap());
            assert!(shown.w > 10. && shown.x + shown.w <= r.code_x0(side) + width, "{name}: {shown:?} of {width}");
        });
        click(cx, "go-back");
    }
}

fn search(review: &Entity<Review>, cx: &mut VisualTestContext, query: &str) {
    review.update_in(cx, |r, window, cx| r.search_repository_for(Some(query.into()), window, cx));
    wait(cx, 200);
}

fn references(review: &Entity<Review>, cx: &mut VisualTestContext, file: &str, line: &str, word: &str) {
    let at = find(review, cx, (file, false), line, word);
    review.update(cx, |r, cx| r.find_references(r.name_at(at).unwrap(), cx));
    cx.run_until_parked();
}

#[gpui::test]
fn converted_lines_dont_take_raw_offsets(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[
        (".gitattributes", "*.b diff=body\n".into(), "*.b diff=body\n".into()),
        ("a.b", "title\nbefore\n".into(), "title\nabcde needle\n// 😀 body\n".into()),
        ("b.b", "title\nabcde needle\n// 😀 body\n".into(), "title\nabcde needle\n// 😀 body\n".into()),
    ]);
    git(&repo.path, &["config", "diff.body.textconv", "sed 1d"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    search(&diff, cx, "needle");
    for id in ["found-0", "found-1"] {
        click(cx, id);
        active(&ws, cx).read_with(cx, |r, _| {
            assert!(r.nav.landed.is_none());
            assert_eq!(r.notice.as_deref(), Some("This line has changed"));
        });
    }
}

#[gpui::test]
fn a_preview_doesnt_show_a_different_line(cx: &mut TestAppContext) {
    let attrs = "*.ts diff=body\n";
    let lib = "// title\nexport function used() {}\nexport const other = 1;\n";
    let repo = Fixture::new(&[
        (".gitattributes", attrs.into(), attrs.into()),
        ("lib.ts", lib.into(), lib.into()),
        ("main.ts", String::new(), "import { used } from './lib';\nused();\n".into()),
    ]);
    git(&repo.path, &["config", "diff.body.textconv", "sed '/^\\/\\/ title/d'"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("main.ts", false), "used();", "used");
    hover(cx, call, command());
    diff.read_with(cx, |r, _| {
        let Shows::Answer(a) = &r.nav.beside.as_ref().unwrap().shows else { panic!("no answer") };
        assert_eq!(a.results.definitions[0].line, 2);
        assert!(a.peek.is_none());
    });
}

#[gpui::test]
fn offsets_in_a_character_are_safe(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", String::new(), "\t😀 name\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).update(cx, |r, _| {
        let line = r.line_numbered(0, false, 1).unwrap();
        let row = r.shown.doc.as_ref().unwrap().line_row(line).unwrap() as usize;
        r.reveal_x(line, 2, u32::MAX);
        assert_eq!(r.boxes(row, SelSide::Unified, &(2..usize::MAX)), r.boxes(row, SelSide::Unified, &(1..10)));
    });
}

#[gpui::test]
fn the_destination_line_may_be_gone(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[
        (".gitattributes", "*.b diff=body\n".into(), "*.b diff=body\n".into()),
        ("a.b", "title\nbefore\n".into(), "title\nneedle\n".into()),
    ]);
    git(&repo.path, &["config", "diff.body.textconv", "sed 1d"]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    search(&diff, cx, "needle");
    click(cx, "found-0");
    diff.read_with(cx, |r, _| {
        assert!(r.nav.landed.is_none());
        assert_eq!(r.notice.as_deref(), Some("This line has changed"));
    });
}

#[gpui::test]
fn a_failed_context_read_drops_the_outline(cx: &mut TestAppContext) {
    let attrs = "*.ts diff=body\n";
    let text = filler("line", 50);
    let repo = Fixture::new(&[
        (".gitattributes", attrs.into(), attrs.into()),
        ("a.ts", text.clone(), text + "last\n"),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    search(&diff, cx, "line 20");
    git(&repo.path, &["config", "diff.body.textconv", "sed 1d"]);
    click(cx, "found-0");
    diff.read_with(cx, |r, _| {
        assert_eq!(r.notice.as_deref(), Some("a.ts changed since the diff was read"));
        assert!(r.nav.landed.is_none());
    });
}

fn uses() -> Fixture {
    Fixture::new(&[("a.ts", String::new(), "const used = 1;\nused;\n".into())])
}

#[gpui::test]
fn removed_references_go_away(cx: &mut TestAppContext) {
    let repo = uses();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    references(&diff, cx, "a.ts", "const used", "used");
    let results = active(&ws, cx);
    assert_eq!(listed(&results, cx).len(), 2);
    come_back(cx, || std::fs::write(repo.path.join("a.ts"), "// 😀 changed\n// no call\n").unwrap());
    assert!(listed(&results, cx).is_empty());
    assert_eq!(results.read_with(cx, |r, _| r.found_note()), Some("This line has changed".into()));
}

#[gpui::test]
fn back_drops_an_outline_on_a_changed_line(cx: &mut TestAppContext) {
    let repo = uses();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    search(&diff, cx, "used");
    click(cx, "found-0");
    click(cx, "found-1");
    come_back(cx, || std::fs::write(repo.path.join("a.ts"), "// 😀 changed\nused;\n").unwrap());
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), ("diff".into(), None));
}

#[gpui::test]
fn the_file_opens_at_the_commit_asked_about(cx: &mut TestAppContext) {
    let lib = "export function used() {}\n";
    let repo = Fixture::new(&[
        ("lib.ts", lib.into(), lib.into()),
        ("a.ts", String::new(), "import { used } from './lib';\nused();\n".into()),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("a.ts", false), "used();", "used");
    let held = hold("lookup");
    cmd_click(cx, call);
    std::fs::write(repo.path.join("lib.ts"), format!("// moved\n{lib}")).unwrap();
    git(&repo.path, &["commit", "-qam", "move"]);
    release(held, cx);
    let file = active(&ws, cx);
    file.read_with(cx, |r, _| {
        assert_eq!(r.file.as_ref().unwrap().version.rev.as_deref(), Some("feature"));
        assert!(!contents(r).contains("moved"));
    });
    assert_eq!(place(&ws, cx), at("lib.ts", "lib.ts:1"));
    refresh(&file, cx);
    assert!(file.read_with(cx, |r, _| contents(r).contains("moved") && r.nav.landed.is_none()));
}

#[gpui::test]
fn an_open_file_can_be_ahead_of_its_list(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    search(&diff, cx, "Queue().drop");
    click(cx, "found-0");
    let file = active(&ws, cx);
    come_back(cx, || {
        let path = repo.path.join("src/tail.ts");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(path, format!("// newer\n{text}")).unwrap();
        git(&repo.path, &["commit", "-qam", "move"]);
    });
    assert!(file.read_with(cx, |r, _| contents(r).contains("newer")));
    assert_eq!(listed(&diff, cx)[0], "src/tail.ts:122");
    click(cx, "found-0");
    assert_eq!(active(&ws, cx), file);
    assert_eq!(place(&ws, cx), at("src/tail.ts", "src/tail.ts:122"));
}

#[gpui::test]
fn the_base_of_uncommitted_changes_stays_put(cx: &mut TestAppContext) {
    let repo = uses();
    std::fs::write(repo.path.join("a.ts"), "const used = 1;\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    diff.update(cx, |r, cx| r.select(crate::commits_view::Selection::Wip, cx));
    cx.run_until_parked();
    git(&repo.path, &["commit", "-qam", "remove"]);
    diff.read_with(cx, |r, _| {
        let base = r.version(true).unwrap();
        assert_eq!(base.label, "HEAD");
        assert_eq!(base.rev, r.shown.source.as_ref().and_then(|s| s.old.clone()));
    });
}

#[gpui::test]
fn a_servers_destination_must_also_match_the_commit(cx: &mut TestAppContext) {
    let (repo, server) = python();
    std::fs::write(repo.path.join("func.inc"), "def greet():\n").unwrap();
    git(&repo.path, &["add", "func.inc"]);
    git(&repo.path, &["commit", "-qm", "include"]);
    std::fs::write(repo.path.join("func.inc"), "\ndef greet():\n").unwrap();
    let range = serde_json::json!({"start":{"line":1,"character":4},"end":{"line":1,"character":9}});
    let table = serde_json::json!({"textDocument/definition":{"uri":format!("file://{}/func.inc", repo.path.display()),"range":range}});
    std::fs::write(repo.path.join(".git/fake/table"), table.to_string()).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    serve(cx, server);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    cmd_click(cx, call);
    assert!(repo.path.join(".git/fake/log").exists());
    diff.read_with(cx, |r, _| assert!(matches!(r.nav.beside.as_ref().map(|b| &b.shows),
        Some(Shows::Note(note, _)) if note.as_ref() == "Only in the working tree")));
    cx.press("escape");
    git(&repo.path, &["update-index", "--assume-unchanged", "func.inc"]);
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), ("diff".into(), None));
    diff.read_with(cx, |r, _| assert!(matches!(r.nav.beside.as_ref().map(|b| &b.shows),
        Some(Shows::Note(note, _)) if note.as_ref() == "Only in the working tree")));
}

#[gpui::test]
fn references_follow_a_moving_branch(cx: &mut TestAppContext) {
    let repo = uses();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    references(&diff, cx, "a.ts", "const used", "used");
    let results = active(&ws, cx);
    let held = hold("lookup");
    come_back(cx, || {
        std::fs::write(repo.path.join("a.ts"), "const used = 1;\nused;\nused;\n").unwrap();
        git(&repo.path, &["commit", "-qam", "use again"]);
    });
    assert_eq!(listed(&results, cx).len(), 2);
    release(held, cx);
    assert_eq!(listed(&results, cx), ["a.ts:1", "a.ts:2", "a.ts:3"]);
}

#[gpui::test]
fn references_from_context_keep_the_old_side(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "function foo() {}\nfoo();\nfoo();\n".into(), "function foo() {}\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("a.ts", true), "foo();", "foo");
    cmd_click(cx, call);
    assert_eq!(place(&ws, cx), at("a.ts", "a.ts:1"));
    active(&ws, cx).update(cx, |r, cx| r.references_of_meant(cx));
    cx.run_until_parked();
    assert_eq!(listed(&active(&ws, cx), cx), ["a.ts:1", "a.ts:2", "a.ts:3"]);
}

#[gpui::test]
fn the_selected_hit_decides_which_references(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", String::new(), "function a() { const same = 1;\nsame; }\nfunction b() { const same = 2;\nsame; }\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    references(&diff, cx, "a.ts", "const same = 1", "same");
    let first = active(&ws, cx);
    assert_eq!(listed(&first, cx), ["a.ts:1", "a.ts:2"]);
    keep(&ws, cx);
    click(cx, "go-back");
    search(&diff, cx, "same");
    click(cx, "found-3");
    diff.update_in(cx, |r, w, cx| r.pick_scope(Scope::References, w, cx));
    cx.run_until_parked();
    assert_eq!(listed(&active(&ws, cx), cx), ["a.ts:3", "a.ts:4"]);
    assert_eq!(listed(&first, cx), ["a.ts:1", "a.ts:2"]);
}

#[gpui::test]
fn stepping_waits_for_the_new_query(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    search(&diff, cx, "drop");
    let held = hold("repository");
    diff.update_in(cx, |r, w, cx| {
        r.set_query_text("queue.drop", w, cx);
        r.step_found(true, cx);
    });
    wait(cx, 200);
    assert_eq!(place(&ws, cx), ("diff".into(), None));
    release(held, cx);
    assert_eq!(place(&ws, cx), at("diff", "src/main.ts:104"));
    diff.update_in(cx, |r, w, cx| {
        r.set_query_text("ids", w, cx);
        r.step_found(true, cx);
        r.set_query_text("moved", w, cx);
    });
    wait(cx, 200);
    assert_eq!(place(&ws, cx), at("diff", "src/main.ts:104"));
}

#[gpui::test]
fn leaving_the_tab_cancels_the_jump(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    let held = hold("lookup");
    cmd_click(cx, call);
    diff.update(cx, |r, cx| r.open_file(file_index(r, "src/main.ts"), None, cx));
    cx.run_until_parked();
    let file = active(&ws, cx);
    assert_ne!(file, diff);
    assert!(ws.read_with(cx, |w, _| w.history.can(false)), "opening the file is a jump");
    release(held, cx);
    assert_eq!(active(&ws, cx), file);
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(active(&ws, cx), diff);
    assert_eq!(place(&ws, cx), ("diff".into(), None));
    assert!(!ws.read_with(cx, |w, _| w.history.can(false)));
}

#[gpui::test]
fn a_step_doesnt_bring_back_a_panel_left_behind(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let held = hold("repository");
    diff.update_in(cx, |r, window, cx| {
        r.search_repository_for(Some("queue.drop".into()), window, cx);
        r.step_found(true, cx);
    });
    wait(cx, 200);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
    cx.run_until_parked();
    let other = active(&ws, cx);
    assert_ne!(other, diff);
    release(held, cx);
    assert_eq!(active(&ws, cx), other);
    assert!(!ws.read_with(cx, |w, _| w.history.can(false)));
    assert_eq!(summary(&diff, cx), "1 in 1 file", "the hidden list didn't advance");
}

#[gpui::test]
fn a_reused_file_takes_the_new_panel(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let first = active(&ws, cx);
    search(&first, cx, "Queue().drop");
    click(cx, "found-0");
    let file = active(&ws, cx);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.open(spec, None, true, false, window, cx));
    cx.run_until_parked();
    let second = active(&ws, cx);
    assert_ne!(first, second);
    search(&second, cx, "const tail");
    click(cx, "found-0");
    assert_eq!(active(&ws, cx), file);
    assert_eq!(file.read_with(cx, |r, cx| r.list_beside(cx)), Some(second));
}

#[gpui::test]
fn a_wrapped_hit_is_in_view_even_in_context_and_file_tabs(cx: &mut TestAppContext) {
    let text = lines(100, |i| if i == 50 { format!("{} needle", "\t".repeat(900)) } else { format!("ln {i}") });
    let repo = Fixture::new(&[
        ("a.ts", String::new(), text.clone()), ("b.ts", text.clone(), text.clone() + "last\n"), ("c.ts", text.clone(), text),
    ]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    cx.simulate_resize(size(px(960.), px(600.)));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    ws.update(cx, |w, cx| w.set_split(true, cx));
    search(&diff, cx, "needle");
    for id in ["found-0", "found-1", "found-2"] {
        click(cx, id);
        active(&ws, cx).read_with(cx, |r, _| {
            let spot = r.nav.landed.as_ref().unwrap();
            let (row, side) = r.row_of_spot(spot).unwrap();
            let y = r.boxes(row, side, &spot.range)[0].y - r.nav_y();
            assert!(y >= r.head_h() && y + crate::theme::metrics().line_h <= r.viewport_height(), "{id}: {y} of {}", r.viewport_height());
        });
    }
}

#[gpui::test]
fn a_preview_only_needs_its_own_lines(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("src/main.ts", false), "queue.drop('a')", "drop");
    hover(cx, call, command());
    let added = |r: &Review| {
        let b = r.nav.beside.as_ref().unwrap();
        let Shows::Answer(a) = &b.shows else { panic!("no answer") };
        a.peek.as_ref().unwrap().added.clone()
    };
    assert_eq!(diff.read_with(cx, |r, _| added(r)), [104, 105, 106, 107]);
    // Another diff comes under it, which adds none.
    diff.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("feature", "feature"), cx));
    cx.run_until_parked();
    assert_eq!(diff.read_with(cx, |r, _| added(r)), [0; 0]);
}

#[gpui::test]
fn a_file_search_refreshes_when_another_file_changes(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    active(&ws, cx).update(cx, |r, cx| r.open_file(file_index(r, "a.ts"), None, cx));
    cx.run_until_parked();
    let file = active(&ws, cx);
    ws.update_in(cx, |w, window, cx| w.close_tab(0, window, cx));
    cx.run_until_parked();
    search(&file, cx, "zzneedle");
    assert!(listed(&file, cx).is_empty());
    come_back(cx, || std::fs::write(repo.path.join("d.ts"), "// zzneedle\n").unwrap());
    wait(cx, 200);
    assert_eq!(listed(&file, cx), ["d.ts:1"]);
}

#[gpui::test]
fn no_matches_says_when_files_were_left_out(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("large.txt", String::new(), "needle".repeat(710_000))]);
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    search(&diff, cx, "needle");
    assert_eq!(diff.read_with(cx, |r, _| r.found_note()), Some("No matches, some files unread".into()));
}

#[gpui::test]
fn clicking_during_a_hover_uses_that_lookup_and_keeps_the_source(cx: &mut TestAppContext) {
    let repo = uses();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let call = find(&diff, cx, ("a.ts", false), "used;", "used");
    let held = hold("lookup");
    hover(cx, call, command());
    cmd_click(cx, call);
    assert_eq!(active(&ws, cx), diff, "no second request overtook the hover");
    release(held, cx);
    assert_eq!(place(&ws, cx), at("a.ts", "a.ts:1"));
    let file = active(&ws, cx);
    let call = find(&file, cx, ("a.ts", false), "used;", "used");
    cmd_click(cx, call);
    assert_eq!(active(&ws, cx), file, "a jump within a file stays in its tab");
    assert_eq!(place(&ws, cx), at("a.ts", "a.ts:1"));
    cx.press("cmd-w");
    cx.run_until_parked();
    assert_eq!(active(&ws, cx), diff);
}

#[gpui::test]
fn several_definitions_open_together_in_a_separate_tab(cx: &mut TestAppContext) {
    let (repo, server) = python();
    let location = |path: &str, line: usize| serde_json::json!({
        "uri": format!("file://{}/{path}", repo.path.display()),
        "range": { "start": {"line": line, "character": 4}, "end": {"line": line, "character": 9} }
    });
    std::fs::write(repo.path.join("other.py"), "def greet(): pass\n").unwrap();
    let table = serde_json::json!({"textDocument/definition": [location("lib.py", 0), location("other.py", 0)]});
    std::fs::write(repo.path.join(".git/fake/table"), table.to_string()).unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    serve(cx, server);
    let call = find(&diff, cx, ("main.py", false), "lib.greet()", "greet");
    cmd_click(cx, call);
    let definitions = active(&ws, cx);
    assert_ne!(definitions, diff);
    assert_eq!(place(&ws, cx), at("lib.py", "lib.py:1"));
    assert_eq!(listed(&definitions, cx), ["lib.py:1", "other.py:1"]);
    click(cx, "found-1");
    assert_eq!(place(&ws, cx), at("other.py", "other.py:1"));
    assert!(diff.read_with(cx, |r, _| r.nav.beside.is_none() && r.query.is_empty()));
}

#[gpui::test]
fn only_enabled_bundled_sources_are_prepared(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let what = diff.read_with(cx, |r, cx| r.preparation(cx)).unwrap();
    assert!(what.paths.contains(&"src/main.ts".to_owned()) && what.paths.iter().all(|p| dv_navigation::bundled(p)), "{:?}", what.paths);
    assert_eq!(what.rev.as_deref(), Some(dv_core::repo::resolve(&dv_core::Repo::new(&repo.path), "feature").unwrap().unwrap().as_str()));
    cx.update(|_, cx| crate::settings::update(cx, |s| s.navigation.off.push("typescript".to_owned())));
    assert!(diff.read_with(cx, |r, cx| r.preparation(cx)).is_none());
}

#[gpui::test]
fn files_gone_to_take_one_tab_until_it_is_kept(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let jump = |from: &Entity<Review>, cx: &mut VisualTestContext, file: &str, line: &str, word: &str| {
        let call = find(from, cx, (file, false), line, word);
        cmd_click(cx, call);
    };
    jump(&diff, cx, "src/main.ts", "queue.drop('a')", "drop");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~queue.ts".into()], 1));
    // The next one takes its place, from wherever it is gone to.
    click(cx, "tab-0");
    jump(&diff, cx, "src/main.ts", "\nmoved".trim(), "moved");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~new.ts".into()], 1));
    diff.update(cx, |r, cx| r.open_file(file_index(r, "src/main.ts"), None, cx));
    cx.run_until_parked();
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~main.ts".into()], 1));
    let main = active(&ws, cx);
    jump(&main, cx, "src/main.ts", "queue.drop('a')", "drop");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~queue.ts".into()], 1));
    // Kept, it stays, and the next one is beside it.
    let queue = active(&ws, cx);
    double_click(cx, "tab-1");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "queue.ts".into()], 1));
    // Its ring goes, so it is not shown again when the tab moves.
    assert!(has(cx, "kept-ring"));
    wait(cx, 1000);
    assert!(!has(cx, "kept-ring"));
    click(cx, "tab-0");
    jump(&diff, cx, "src/main.ts", "\nmoved".trim(), "moved");
    assert!(!has(cx, "kept-ring"));
    assert_eq!(tabs(&ws, cx).0.len(), 3);
    assert!(tabs(&ws, cx).0.contains(&"~new.ts".to_owned()));
    // What is in a kept tab is shown there.
    click(cx, "tab-0");
    jump(&diff, cx, "src/main.ts", "queue.drop('a')", "drop");
    assert_eq!(active(&ws, cx), queue);
    assert_eq!(tabs(&ws, cx).0.len(), 3);
}

#[gpui::test]
fn a_list_goes_through_its_files_in_its_own_tab(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    references(&diff, cx, "src/main.ts", "queue.drop('a')", "drop");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~main.ts".into()], 1));
    // Kept, it goes on doing so.
    double_click(cx, "tab-1");
    click(cx, "found-2");
    click(cx, "found-3");
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "worker.ts".into()], 1));
    assert!(has(cx, "found-0"));
    // From the code: in the temporary tab, without the list.
    let worker = active(&ws, cx);
    let call = find(&worker, cx, ("src/worker.ts", false), "new Queue().drop", "drop");
    cmd_click(cx, call);
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "worker.ts".into(), "~queue.ts".into()], 2));
    assert!(!has(cx, "found-0"));
    // Other references take the temporary tab; back, the list that was there before comes again.
    cx.press("cmd-[ cmd-w");
    cx.run_until_parked();
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~queue.ts".into()], 0), "closed onto what it was opened from");
    references(&diff, cx, "src/main.ts", "queue.drop('a')", "drop");
    click(cx, "found-2");
    click(cx, "tab-0");
    references(&diff, cx, "src/main.ts", "const queue", "queue");
    assert_eq!(tabs(&ws, cx).0.len(), 2);
    assert_eq!(listed(&active(&ws, cx), cx).len(), 2);
}

#[gpui::test]
fn back_returns_to_a_list_whose_tab_was_taken(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    references(&diff, cx, "src/main.ts", "queue.drop('a')", "drop");
    click(cx, "found-2");
    let tail = active(&ws, cx);
    let call = find(&tail, cx, ("src/tail.ts", false), "new Queue().drop", "drop");
    cmd_click(cx, call);
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~queue.ts".into()], 1));
    assert!(!has(cx, "found-0"));
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!((place(&ws, cx).0.as_str(), tabs(&ws, cx).0.len()), ("src/tail.ts", 2));
    assert!(has(cx, "found-3"), "with its list");
    cx.press("cmd-[");
    cx.run_until_parked();
    assert_eq!(place(&ws, cx), at("src/main.ts", "src/main.ts:104"));
    assert!(has(cx, "found-3"));
    click(cx, "found-3");
    assert_eq!((place(&ws, cx).0.as_str(), tabs(&ws, cx).0.len()), ("src/worker.ts", 2));
}

#[gpui::test]
fn a_list_beside_another_file_follows_the_repository(cx: &mut TestAppContext) {
    let repo = uses();
    std::fs::write(repo.path.join("b.ts"), "import { used } from './a';\nused;\n").unwrap();
    std::fs::write(repo.path.join("a.ts"), "export const used = 1;\nused;\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let diff = active(&ws, cx);
    references(&diff, cx, "a.ts", "const used", "used");
    let list = active(&ws, cx);
    let b = listed(&list, cx).iter().position(|h| h == "b.ts:2").unwrap();
    click(cx, &format!("found-{b}"));
    assert_eq!(tabs(&ws, cx), (vec!["diff".into(), "~b.ts".into()], 1));
    come_back(cx, || std::fs::write(repo.path.join("b.ts"), "import { used } from './a';\nused;\nused;\n").unwrap());
    assert!(listed(&list, cx).contains(&"b.ts:3".to_owned()), "{:?}", listed(&list, cx));
}

#[gpui::test]
fn a_moved_tab_is_kept_and_a_temporary_one_is_still_that_after_a_restart(cx: &mut TestAppContext) {
    let repo = clients();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    diff.update(cx, |r, cx| r.open_file(file_index(r, "src/main.ts"), None, cx));
    cx.run_until_parked();
    let state = ws.read_with(cx, |w, cx| w.state(cx));
    let state: crate::persist::State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    assert_eq!(state.tabs.iter().map(|t| t.temporary).collect::<Vec<_>>(), [false, true]);
    ws.update(cx, |w, cx| w.move_tab(1, 0, cx));
    assert_eq!(tabs(&ws, cx).0, ["main.ts", "diff"]);
    let (again, cx) = cx.add_window_view(|window, cx| Workspace::new(state, None, window, cx));
    cx.run_until_parked();
    assert_eq!(tabs(&again, cx), (vec!["diff".into(), "~main.ts".into()], 1));
}

/// What the row says changes, not where the next one is.
#[gpui::test]
fn what_a_server_has_built_is_cleared_in_place(cx: &mut TestAppContext) {
    let repo = clients();
    let (_, cx) = open(cx, &repo.path);
    let dir = crate::language_servers::cache_of("rust-analyzer").unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("built"), [0; 9000]).unwrap();
    cx.press("cmd-,");
    settings::go_to(cx, Section::Navigation);
    click(cx, "details-rust");
    let below = cx.debug_bounds("details-python").unwrap();
    click(cx, "clear-rust");
    assert!(!dir.exists());
    assert!(!has(cx, "clear-rust"));
    assert_eq!(cx.debug_bounds("details-python").unwrap(), below);
}

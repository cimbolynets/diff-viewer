//! End to end: the real workspace in a headless window (GPUI's test platform), driven by
//! keystrokes through the app's key bindings, over a throwaway repository.

use crate::persist::State;
use crate::persist::TabSpec;
use crate::review::Review;
use crate::workspace::Workspace;
use dv_core::git::DiffSpec;
use futures::channel::oneshot;
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

mod agents;
mod behind;
mod comments;
mod comments_menu;
mod commits;
mod elsewhere;
mod entrance;
mod explorer;
mod files;
mod filter;
mod fits;
mod frames;
mod kept;
mod keys;
mod late;
mod left;
mod live;
mod named;
mod navigation;
mod popups;
mod previews;
mod reader;
mod refresh;
mod relisted;
mod restart;
mod revisions;
mod searching;
mod settings;
mod since;
mod since_viewed;
mod state;
mod unseen;
mod view;
mod viewed;
mod walks;

/// Runs git in `dir` with a neutral config; panics on failure.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repository in a temporary directory: `main`, and `feature` with changes on top.
struct Fixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl Fixture {
    /// `files`: (path, content on main, content on feature).
    fn new(files: &[(&str, String, String)]) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        git(&path, &["init", "-q"]);
        let write = |name: &str, text: &str| {
            let p = path.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        for (name, old, _) in files {
            write(name, old);
        }
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-q", "-m", "base"]);
        git(&path, &["checkout", "-q", "-b", "feature"]);
        for (name, _, new) in files {
            write(name, new);
        }
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-q", "-m", "change"]);
        Fixture { _dir: dir, path }
    }
}

/// `n` numbered lines, `make(i)` for line `i` (1-based).
fn lines(n: usize, make: impl Fn(usize) -> String) -> String {
    (1..=n).map(|i| make(i) + "\n").collect()
}

/// Three files, each with a tall block of added lines (so each fills more than a screen):
/// `assistant` on a3, a97, b50 and c10; `submission` on b95 (near the end of b.ts), c30
/// and c60.
fn search_repo() -> Fixture {
    let base = |p: &str| lines(20, |i| format!("// {p} {i}"));
    let file = |p: &str, word: &dyn Fn(usize) -> Option<&'static str>| {
        let added = lines(100, |i| match word(i) {
            Some(w) => format!("const {p}{i} = '{w}';"),
            None => format!("const {p}{i} = {i};"),
        });
        let old = base(p);
        let (head, tail) = old.split_at(old.match_indices('\n').nth(9).unwrap().0 + 1);
        (old.clone(), format!("{head}{added}{tail}"))
    };
    let (a0, a1) = file("a", &|i| matches!(i, 3 | 97).then_some("assistant"));
    let (b0, b1) = file("b", &|i| match i {
        50 => Some("assistant"),
        95 => Some("submission"),
        _ => None,
    });
    let (c0, c1) = file("c", &|i| match i {
        10 => Some("assistant"),
        30 | 60 => Some("submission"),
        _ => None,
    });
    Fixture::new(&[("src/a.ts", a0, a1), ("src/b.ts", b0, b1), ("src/c.ts", c0, c1)])
}

/// The app on `feature` against `main`, in a 1440×900 window, the diff loaded.
fn open<'a>(cx: &'a mut TestAppContext, repo: &Path) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    open_spec(cx, repo, DiffSpec::merge_base("main", "feature"))
}

/// The app on `spec`, in a 1440×900 window, the diff loaded.
fn open_spec<'a>(cx: &'a mut TestAppContext, repo: &Path, spec: DiffSpec) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (ws, vcx) = start(cx, repo, spec);
    let review = active(&ws, vcx);
    assert!(review.read_with(vcx, |r, _| r.shown.doc.is_some()), "the diff loaded");
    (ws, vcx)
}

/// [`open_spec`], whatever has loaded by then.
fn start<'a>(cx: &'a mut TestAppContext, repo: &Path, spec: DiffSpec) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    // Settings and the workspace are kept in the repository's `.git`.
    let state = repo.join(".git/dv-state");
    // Markdown is by its lines, as other files are, unless a test saves settings of its own.
    if !state.join("settings.json").exists() {
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join("settings.json"), r#"{"markdown_preview":false}"#).unwrap();
    }
    crate::persist::TEST_DIR.set(Some(state));
    dv_core::git::keep_objects_in(std::env::temp_dir().join(format!("dv-objects-{}", std::process::id())));
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::settings::init(cx);
        // Whatever the Mac running the tests is set to.
        cx.set_reduce_motion(false);
        crate::actions::bind(cx);
    });
    let spec = TabSpec { path: repo.to_owned(), explicit: Some(spec), ..TabSpec::default() };
    let (ws, vcx) = cx.add_window_view(|window, cx| Workspace::new(State::default(), Some(spec), window, cx));
    vcx.simulate_resize(size(px(1440.), px(900.)));
    vcx.run_until_parked();
    (ws, vcx)
}

thread_local! {
    static HELD: RefCell<HashMap<&'static str, oneshot::Receiver<()>>> = RefCell::default();
}

/// Holds up the next read that ends at `at` ([`pause`]) until told (or dropped).
fn hold(at: &'static str) -> oneshot::Sender<()> {
    let (release, held) = oneshot::channel();
    assert!(HELD.with_borrow_mut(|h| h.insert(at, held)).is_none());
    release
}

pub(crate) async fn pause(at: &'static str) {
    if let Some(held) = HELD.with_borrow_mut(|h| h.remove(at)) {
        held.await.ok();
    }
}

/// What each row on screen says, and where it is.
type Seen = Vec<(String, i32)>;

thread_local! {
    static FRAMES: RefCell<Vec<Seen>> = RefCell::default();
    /// How many folders are pinned over the tree in each.
    static PINNED: RefCell<Vec<usize>> = RefCell::default();
}

/// What a frame shows of a tab with a diff, if any of that is seen ([`frames_of`]).
pub(crate) fn drawn(r: &Review, shows: f32) {
    if r.shown.doc.is_some() && shows > 0. {
        FRAMES.with_borrow_mut(|f| f.push(seen_so_far(r)));
        PINNED.with_borrow_mut(|p| p.push(crate::side_panel::pinned_dirs(&r.tree_scroll, &r.shown.tree_rows, &r.shown.tree_layout).0.len()));
    }
}

/// What each frame shows that is drawn during `what`, one that is as the one before left out; with
/// which lines are still to be colored.
fn frames_of(what: impl FnOnce()) -> Vec<Seen> {
    FRAMES.take();
    what();
    let mut frames = FRAMES.take();
    frames.dedup();
    frames
}

fn seen(r: &Review) -> Seen {
    rows_seen(r, |_| "")
}

fn seen_so_far(r: &Review) -> Seen {
    let doc = r.shown.doc.as_ref().unwrap();
    let plain = |r: dv_core::Row| r.kind == dv_core::RowKind::Line && [r.index, r.right].into_iter().any(|l| l != dv_core::doc::NO_ROW && doc.is_plain_yet(r.file as usize, l));
    rows_seen(r, |row| if plain(doc.rows[row]) { " (not colored yet)" } else { "" })
}

/// `more`: what else is to be told of a row.
fn rows_seen(r: &Review, more: impl Fn(usize) -> &'static str) -> Seen {
    let (doc, y) = (r.shown.doc.as_ref().unwrap(), r.scroll_y());
    let rows = r.shown.layout.visible(y, r.viewport_height(), 0).filter(|&row| r.shown.layout.height(row) > 0.);
    let says = |row: usize| match doc.said(row, true).or(doc.said(row, false)) {
        Some(said) => said.text.to_string(),
        None => doc.row_text(&doc.rows[row]).to_owned(),
    };
    rows.map(|row| (doc.diff.files[doc.rows[row].file as usize].path().to_owned() + ": " + &says(row) + more(row), (r.shown.layout.top(row) - y).round() as i32)).collect()
}

fn release(held: oneshot::Sender<()>, cx: &mut VisualTestContext) {
    held.send(()).unwrap();
    cx.run_until_parked();
}

fn active(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<Review> {
    ws.read_with(cx, |w, _| w.active_review().cloned()).expect("a tab")
}

/// The row of `path`'s `n`th line on the new side.
fn row_of(r: &Review, path: &str, new_no: u32) -> usize {
    let doc = r.shown.doc.as_ref().unwrap();
    let file = doc.diff.files.iter().position(|f| f.path() == path).unwrap();
    let line = doc.diff.files[file].line_range().find(|&l| doc.diff.lines[l as usize].new_no == new_no).unwrap();
    doc.line_row(line).unwrap() as usize
}

/// Clicks what is drawn under debug selector `name`.
fn click(cx: &mut VisualTestContext, name: &str) {
    let at = cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str())).unwrap_or_else(|| panic!("no {name}")).center();
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
}

fn file_index(r: &Review, path: &str) -> usize {
    r.shown.doc.as_ref().unwrap().diff.files.iter().position(|f| f.path() == path).unwrap()
}

/// The files in the side panel's tree.
fn files_listed(r: &Review) -> Vec<usize> {
    let file = |row: &dv_core::tree::TreeRow| if let dv_core::tree::TreeRowKind::File { file } = row.kind { Some(file) } else { None };
    r.shown.tree_rows.iter().filter_map(file).collect()
}

/// The text of the current match's line (diff-wide search, or the find bar's).
fn current_text(r: &Review) -> Option<String> {
    let doc = r.shown.doc.as_ref()?;
    let m = r.highlights().1?;
    Some(doc.diff.line_text(&doc.diff.lines[m.line as usize]).to_owned())
}

/// Whether `row` is on screen, below the sticky header.
fn on_screen(r: &Review, row: usize) -> bool {
    let (y, h) = (r.scroll_y() + r.head_h(), r.viewport_height() - r.head_h());
    r.shown.layout.top(row) >= y - 0.5 && r.shown.layout.top(row) + r.shown.layout.height(row) <= y + h + 0.5
}

/// Reads the repository and the diff again, as coming back to the app does.
/// Puts the repository of `other` in the place of the one of `here`, with the app's folder, which is in
/// it here.
fn replace_repository(here: &Fixture, other: &Fixture) {
    let (git, theirs, aside) = (here.path.join(".git"), other.path.join(".git"), other.path.join("aside.git"));
    std::fs::rename(&git, &aside).unwrap();
    std::fs::rename(&theirs, &git).unwrap();
    std::fs::rename(aside.join("dv-state"), git.join("dv-state")).unwrap();
}

/// Undoes [`replace_repository`].
fn put_back_repository(here: &Fixture, other: &Fixture) {
    let (git, theirs, aside) = (here.path.join(".git"), other.path.join(".git"), other.path.join("aside.git"));
    std::fs::rename(&git, &theirs).unwrap();
    std::fs::rename(&aside, &git).unwrap();
    std::fs::rename(theirs.join("dv-state"), git.join("dv-state")).unwrap();
}

fn refresh(review: &Entity<Review>, cx: &mut VisualTestContext) {
    review.update(cx, |r, cx| r.refresh(cx));
    cx.run_until_parked();
}

/// Every line of the diff shown.
fn contents(r: &Review) -> String {
    let d = &r.shown.doc.as_ref().unwrap().diff;
    d.lines.iter().map(|l| d.line_text(l).to_owned() + "\n").collect()
}

/// Puts the pointer on `row` of the diff, over its code.
fn point_at_row(review: &Entity<Review>, cx: &mut VisualTestContext, row: usize) {
    let at = review.read_with(cx, |r, _| {
        let area = r.diff_scroll.bounds();
        gpui::point(area.left() + px(300.), area.top() + px(r.shown.layout.top(row) - r.scroll_y() + 8.))
    });
    cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
    cx.run_until_parked();
}

fn scroll_to(review: &Entity<Review>, cx: &mut VisualTestContext, y: impl FnOnce(&Review) -> f32) {
    review.update(cx, |r, cx| {
        let y = y(r);
        r.set_scroll_y(y);
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn enter_in_the_diff_search_goes_to_the_first_match_wherever_the_view_is(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Reading the middle of b.ts.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 70)));
    let before = review.read_with(cx, |r, _| r.scroll_y());

    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("assistant");
    review.read_with(cx, |r, _| {
        assert_eq!(r.search.matches.len(), 4);
        assert_eq!(r.current_match, None, "typing picks no match");
        assert_eq!(r.scroll_y(), before, "typing doesn't move the diff");
    });

    let steps = [("enter", 0, "a3"), ("enter", 1, "a97"), ("enter", 2, "b50"), ("enter", 3, "c10"), ("enter", 0, "a3"), ("shift-enter", 3, "c10")];
    for (key, ix, line) in steps {
        cx.simulate_keystrokes(key);
        review.read_with(cx, |r, _| {
            assert_eq!(r.current_match, Some(ix), "{key} → match {ix}");
            assert!(current_text(r).unwrap().contains(&format!("{line} =")), "{key}: {:?}", current_text(r));
            let row = r.shown.doc.as_ref().unwrap().line_row(r.current().unwrap().line).unwrap() as usize;
            assert!(on_screen(r, row), "{key}: match {ix} is on screen");
        });
    }
}

#[gpui::test]
fn shift_enter_on_a_new_query_goes_to_the_last_match(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("submission");
    cx.simulate_keystrokes("shift-enter");
    review.read_with(cx, |r, _| {
        assert_eq!(r.search.matches.len(), 3);
        assert_eq!(r.current_match, Some(2));
        assert!(current_text(r).unwrap().contains("c60 ="));
    });
}

#[gpui::test]
fn n_in_the_diff_steps_through_the_search_from_the_first_match(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/c.ts", 50)));
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("assistant");
    cx.update(|window, cx| review.update(cx, |r, cx| window.focus(&r.diff_focus, cx)));
    cx.simulate_keystrokes("n");
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("a3 =")));
    cx.simulate_keystrokes("n n shift-n shift-n shift-n");
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("c10 ="), "{:?}", current_text(r)));
}

#[gpui::test]
fn find_searches_the_file_that_fills_the_view(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // b.ts's last rows at the top (b.ts has a match there too), c.ts filling the rest.
    scroll_to(&review, cx, |r| {
        let c = r.shown.doc.as_ref().unwrap().file_rows[file_index(r, "src/c.ts")] as usize;
        r.shown.layout.top(c) - 3. * r.shown.layout.height(c - 1) - crate::diff_pane::head_h()
    });
    let before = review.read_with(cx, |r, _| {
        assert_eq!(r.shown.doc.as_ref().unwrap().file_at_row(r.top_row()), file_index(r, "src/b.ts"), "the top row is still b.ts's");
        r.scroll_y()
    });

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("submission");
    review.read_with(cx, |r, _| {
        let f = r.find.as_ref().unwrap();
        assert_eq!(f.file, file_index(r, "src/c.ts"), "searches c.ts, which fills the view");
        assert_eq!(f.result.matches.len(), 2);
        assert_eq!(f.current, None);
        assert_eq!(r.scroll_y(), before, "typing doesn't move the diff");
    });
    for line in ["c30", "c60", "c30"] {
        cx.simulate_keystrokes("enter");
        review.read_with(cx, |r, _| {
            assert!(current_text(r).unwrap().contains(&format!("{line} =")), "{:?}", current_text(r));
            let row = r.shown.doc.as_ref().unwrap().line_row(r.highlights().1.unwrap().line).unwrap() as usize;
            assert!(on_screen(r, row));
            assert_eq!(r.shown.doc.as_ref().unwrap().file_at_row(row), file_index(r, "src/c.ts"));
        });
    }
}

#[gpui::test]
fn find_follows_the_view_once_it_left_the_current_match(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/c.ts", 12)));
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("submission");
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("c30 =")));
    // Scrolled up to the end of b.ts, which has its own match.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 70)));
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| {
        assert_eq!(r.find.as_ref().unwrap().file, file_index(r, "src/b.ts"));
        assert!(current_text(r).unwrap().contains("b95 ="), "{:?}", current_text(r));
    });
    // Stepping keeps to b.ts while its match is on screen.
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("b95 =")));
}

#[gpui::test]
fn the_diff_highlights_the_search_or_while_it_has_a_query_the_find_bar(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("assistant");
    review.read_with(cx, |r, _| assert_eq!(r.highlights().0.matches.len(), 4));
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/c.ts", 12)));
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("submission");
    review.read_with(cx, |r, _| assert_eq!(r.highlights().0.matches.len(), 2));
    cx.simulate_keystrokes("escape");
    review.read_with(cx, |r, _| {
        assert!(r.find.is_none(), "escape closes the find bar");
        assert_eq!(r.highlights().0.matches.len(), 4, "the search's highlights are back");
    });
}

/// Three 300-line files with 30 lines added at each of: a.ts 20, 120, 220; b.ts 50, 250;
/// c.ts 100 (one hunk each). `needle` is added once, in b.ts's second block.
fn nav_repo() -> Fixture {
    let base = |p: &str| lines(300, |i| format!("// {p} {i}"));
    let with_blocks = |p: &str, at: &[usize]| {
        let mut out = String::new();
        for i in 1..=300 {
            out += &format!("// {p} {i}\n");
            if let Some(k) = at.iter().position(|&a| a == i) {
                for j in 1..=30 {
                    let word = if p == "b" && k == 1 && j == 15 { "needle" } else { "added" };
                    out += &format!("const {p}{k}_{j} = '{word}';\n");
                }
            }
        }
        out
    };
    Fixture::new(&[
        ("src/a.ts", base("a"), with_blocks("a", &[20, 120, 220])),
        ("src/b.ts", base("b"), with_blocks("b", &[50, 250])),
        ("src/c.ts", base("c"), with_blocks("c", &[100])),
    ])
}

fn hunk_rows(r: &Review) -> Vec<usize> {
    let doc = r.shown.doc.as_ref().unwrap();
    (0..doc.rows.len()).filter(|&i| doc.rows[i].kind == dv_core::RowKind::HunkHeader).collect()
}

fn focus_diff(review: &Entity<Review>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| review.update(cx, |r, cx| window.focus(&r.diff_focus, cx)));
}

#[gpui::test]
fn j_and_k_step_through_hunks_across_files(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let hunks = review.read_with(cx, |r, _| hunk_rows(r));
    assert_eq!(hunks.len(), 6);
    // The first hunk starts at the top, under its file's header.
    review.read_with(cx, |r, _| assert_eq!(r.top_row(), hunks[0]));
    for (i, &h) in hunks.iter().enumerate().skip(1).take(4) {
        cx.simulate_keystrokes("j");
        review.read_with(cx, |r, _| assert_eq!(r.top_row(), h, "j → hunk {i} at the top"));
    }
    cx.simulate_keystrokes("k k");
    review.read_with(cx, |r, _| assert_eq!(r.top_row(), hunks[2]));
}

#[gpui::test]
fn j_passes_over_no_change(cx: &mut TestAppContext) {
    // Each file's hunk is taller than the window.
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    shows_every_change(&review, cx, 20);
}

/// With lines shown over a hunk too: J goes to its change, not to where they start.
#[gpui::test]
fn j_goes_to_the_change_under_lines_shown_over_it(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    // Of the first file's gaps, one in part and one whole.
    review.update(cx, |r, cx| {
        r.expand(0, 1, false, cx);
        r.expand(0, 1, false, cx);
        r.expand(0, 1, false, cx);
        r.expand(0, 2, true, cx);
    });
    cx.run_until_parked();
    let before = shows_every_change(&review, cx, 14);
    // And K goes back over the same, no press for nothing.
    for y in before.windows(2).rev().take(3).map(|w| w[0]) {
        let from = review.read_with(cx, |r, _| r.nav_y());
        cx.simulate_keystrokes("k");
        let to = review.read_with(cx, |r, _| r.nav_y());
        assert!(to < from, "K from {from} to {to} (J had been at {y})");
    }
}

/// A new file's first line, under more comment than the view has room for: J goes on through it,
/// and K back to it.
#[gpui::test]
fn j_and_k_step_over_a_first_line_taller_than_the_window(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", String::new(), lines(80, |i| format!("a {i}"))), ("b.ts", String::new(), lines(80, |i| format!("b {i}")))]);
    comments::leave(&repo, "a.ts", dv_core::comments::Side::New, (1, 1), &lines(120, |i| format!("Line {i} of a long comment.")));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    review.read_with(cx, |r, _| assert!(r.is_change(2) && r.shown.layout.height(2) > 2. * r.viewport_height()));
    let y = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| (r.nav_y(), r.viewport_height()));
    let (from, view) = y(cx);
    cx.simulate_keystrokes("j");
    assert!(y(cx).0 > from && y(cx).0 < from + view, "a page of it, from {from} to {}", y(cx).0);
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 1)) - r.head_h());
    cx.simulate_keystrokes("k k");
    review.read_with(cx, |r, _| assert!(r.top_row() <= 2, "K is back at the first hunk, not at row {}", r.top_row()));
}

/// With one file shown at a time too, a hunk of another file is gone to at its change.
#[gpui::test]
fn k_goes_to_the_change_of_another_file(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    focus_diff(&review, cx);
    let expand = |cx: &mut VisualTestContext, file: usize, gap: usize, times: usize| {
        review.update(cx, |r, cx| (0..times).for_each(|_| r.expand(file, gap, false, cx)));
        cx.run_until_parked();
    };
    // Lines over the last hunk of the first file, and over the first of the second.
    expand(cx, 0, 2, 3);
    expand(cx, 1, 0, 2);
    review.update(cx, |r, cx| r.go_to_file(1, cx));
    cx.run_until_parked();
    let on_change = |cx: &mut VisualTestContext, file: usize, what: &str| {
        review.read_with(cx, |r, _| {
            assert_eq!(r.shown.view_file, file, "{what}");
            assert!((0..r.shown.layout.len()).any(|i| r.is_change(i) && r.row_on_screen(i, crate::selection::SelSide::New)), "{what}: a change is on screen");
        })
    };
    cx.simulate_keystrokes("k");
    on_change(cx, 0, "K into the file before");
    while review.read_with(cx, |r, _| r.shown.view_file) == 0 {
        cx.simulate_keystrokes("j");
    }
    on_change(cx, 1, "J into the next file");
}

/// Presses J `n` times: every change was on screen, and each press but the last ones moved the
/// view. Where it was after each.
fn shows_every_change(review: &Entity<Review>, cx: &mut VisualTestContext, n: usize) -> Vec<f32> {
    let see = |r: &Review, seen: &mut std::collections::BTreeSet<usize>| {
        let (top, bottom) = (r.nav_y() + r.head_h(), r.nav_y() + r.viewport_height());
        seen.extend((0..r.shown.layout.len()).filter(|&i| r.shown.layout.top(i) >= top - 0.5 && r.shown.layout.top(i) + r.shown.layout.height(i) <= bottom + 0.5));
    };
    let mut seen = std::collections::BTreeSet::new();
    review.read_with(cx, |r, _| see(r, &mut seen));
    let mut at = Vec::new();
    for _ in 0..n {
        cx.simulate_keystrokes("j");
        review.read_with(cx, |r, _| {
            see(r, &mut seen);
            let changes = seen.iter().filter(|&&i| r.is_change(i)).count();
            assert!(at.last() != Some(&r.nav_y()) || changes == (0..r.shown.layout.len()).filter(|&i| r.is_change(i)).count(), "a press moved nothing");
            assert!((0..r.shown.layout.len()).any(|i| r.is_change(i) && r.row_on_screen(i, crate::selection::SelSide::New)), "a change is on screen");
            at.push(r.nav_y());
        });
    }
    review.read_with(cx, |r, _| {
        let missed: Vec<usize> = (0..r.shown.layout.len()).filter(|&i| r.is_change(i) && !seen.contains(&i)).collect();
        assert!(missed.is_empty(), "{} changed lines never on screen: {missed:?}", missed.len());
    });
    at
}

#[gpui::test]
fn shift_j_and_shift_k_step_through_files(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    for path in ["src/b.ts", "src/c.ts"] {
        cx.simulate_keystrokes("shift-j");
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, path)), "shift-j → {path}"));
    }
    cx.simulate_keystrokes("shift-k");
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/b.ts"))));
}

#[gpui::test]
fn go_to_file_opens_the_file_picked_in_the_palette(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("c.ts");
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/c.ts"))));
}

#[gpui::test]
fn a_file_found_opens_in_a_tab_that_stays_with_cmd(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let diff = active(&ws, cx);
    let tabs = |cx: &mut VisualTestContext| ws.read_with(cx, |w, cx| w.tabs.iter().skip(1).map(|t| (t.read(cx).file.as_ref().unwrap().path.clone(), t.read(cx).temporary)).collect::<Vec<_>>());
    let version = diff.read_with(cx, |r, _| r.version(false).unwrap());
    diff.update(cx, |_, cx| cx.emit(crate::review::ReviewEvent::OpenFile { file: crate::file_tab::FileRef { path: "src/b.ts".into(), version }, line: None, keep: false, preview: None }));
    cx.run_until_parked();
    assert_eq!(tabs(cx), [("src/b.ts".to_owned(), true)]);
    // A changed file, which ↵ would show in the diff; the temporary tab is left alone.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("c.ts");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(tabs(cx), [("src/c.ts".to_owned(), false), ("src/b.ts".to_owned(), true)]);
    assert_eq!(ws.read_with(cx, |w, _| w.active), 1);
    // The one shown already is kept.
    ws.update_in(cx, |w, window, cx| w.activate(0, window, cx));
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("b.ts");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert_eq!(tabs(cx), [("src/c.ts".to_owned(), false), ("src/b.ts".to_owned(), false)]);
}

#[gpui::test]
fn search_finds_and_opens_a_match_in_a_collapsed_file(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("alt-cmd-[");
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        assert!((0..doc.diff.files.len()).all(|f| doc.is_folded(f)), "all collapsed");
    });
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("needle");
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| {
        assert_eq!(r.search.matches.len(), 1);
        let m = r.current().expect("the match is current");
        let row = r.shown.doc.as_ref().unwrap().line_row(m.line).expect("its line is shown") as usize;
        assert!(on_screen(r, row), "and on screen");
        assert!(current_text(r).unwrap().contains("b1_15"));
    });
}

/// Selects `word` in the line of `path` that contains `line`.
fn select_word(review: &Entity<Review>, cx: &mut VisualTestContext, path: &str, line: &str, word: &str) {
    use crate::selection::{SelSide, TextPos, TextSelection, row_text};
    review.update(cx, |r, cx| {
        let doc = r.shown.doc.as_ref().unwrap();
        let (row, text) = crate::diff_pane::file_span(doc, file_index(r, path))
            .find_map(|row| Some((row, row_text(doc, row, SelSide::Unified).filter(|t| t.contains(line))?)))
            .expect("a line with it");
        let at = text.find(word).unwrap();
        let pos = |offset: usize| TextPos { row: row as u32, offset: offset as u32 };
        r.shown.text_sel = Some(TextSelection::new(doc, pos(at), pos(at + word.len()), SelSide::Unified));
        cx.notify();
    });
    focus_diff(review, cx);
}

#[gpui::test]
fn find_starts_with_the_selected_text_at_its_match(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // The end of b.ts over more of c.ts: the selection's file is searched, not the larger one.
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 101)));
    select_word(&review, cx, "src/b.ts", "b95 =", "submission");
    let before = review.read_with(cx, |r, _| {
        assert_eq!(r.current_file(), Some(file_index(r, "src/c.ts")));
        r.scroll_y()
    });
    cx.simulate_keystrokes("cmd-f");
    review.read_with(cx, |r, cx| {
        let f = r.find.as_ref().unwrap();
        assert_eq!((f.input.read(cx).value().as_ref(), f.query.as_str()), ("submission", "submission"));
        assert_eq!((f.file, f.result.matches.len()), (file_index(r, "src/b.ts"), 1));
        assert!(current_text(r).unwrap().contains("b95 ="), "{:?}", current_text(r));
        assert_eq!(r.scroll_y(), before, "the diff stays");
    });

    // Enter goes on from the selected one.
    cx.simulate_keystrokes("escape");
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/c.ts", 50)));
    select_word(&review, cx, "src/c.ts", "c60 =", "submission");
    cx.simulate_keystrokes("cmd-f");
    review.read_with(cx, |r, _| assert_eq!(r.find.as_ref().unwrap().current, Some(1)));
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("c30 ="), "{:?}", current_text(r)));

    // The text is selected whole: typing replaces it, and ⌘F again keeps what was typed.
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("c1");
    cx.simulate_keystrokes("cmd-f");
    review.read_with(cx, |r, _| assert_eq!(r.find.as_ref().unwrap().query, "c1"));
}

#[gpui::test]
fn the_search_starts_with_the_selected_text_at_its_match(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("submission");
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "src/b.ts", 45)));
    select_word(&review, cx, "src/b.ts", "b50 =", "assistant");
    let before = review.read_with(cx, |r, _| r.scroll_y());
    cx.simulate_keystrokes("cmd-shift-f");
    review.read_with(cx, |r, cx| {
        assert_eq!((r.search_input.read(cx).value().as_ref(), r.query.as_str()), ("assistant", "assistant"));
        assert_eq!((r.search.matches.len(), r.current_match), (4, Some(2)));
        assert_eq!(r.scroll_y(), before, "the diff stays");
    });
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("c10 ="), "{:?}", current_text(r)));
    // From the find bar it takes the selection along too.
    cx.simulate_input("c1");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-f cmd-shift-f");
    review.read_with(cx, |r, _| assert!(r.find.is_none() && r.query == "assistant"));
    // Typed there since, it stays.
    cx.simulate_input("c1");
    cx.simulate_keystrokes("cmd-shift-f");
    review.read_with(cx, |r, _| assert_eq!(r.query, "c1"));
}

#[gpui::test]
fn only_text_of_one_line_is_searched_and_a_regex_finds_it_as_it_is(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.ts", "x\n".into(), "x\ncall(a.b);\ncall(a_b);\n  \ncall(a.b);\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.toggle_search_opt(|o| o.regex = true, cx));
    select_word(&review, cx, "a.ts", "call(a.b)", "call(a.b)");
    cx.simulate_keystrokes("cmd-shift-f");
    review.read_with(cx, |r, _| {
        assert_eq!(r.query, r"call\(a\.b\)");
        assert_eq!((r.search.matches.len(), r.search_error), (2, false));
    });
    // Several lines, or only spaces: the fields stay as they are.
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-a cmd-shift-f");
    review.read_with(cx, |r, _| assert_eq!(r.query, r"call\(a\.b\)"));
    cx.simulate_keystrokes("cmd-f");
    review.read_with(cx, |r, _| assert_eq!(r.find.as_ref().unwrap().query, ""));
    cx.simulate_keystrokes("escape");
    select_word(&review, cx, "a.ts", "  ", "  ");
    cx.simulate_keystrokes("cmd-f");
    review.read_with(cx, |r, _| assert_eq!(r.find.as_ref().unwrap().query, ""));
}

#[gpui::test]
fn the_current_file_is_the_one_in_the_middle_of_the_view(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // c.ts's header this far down the view, b.ts above it.
    for (down, current) in [(0.7, "src/b.ts"), (0.55, "src/b.ts"), (0.45, "src/c.ts"), (0.25, "src/c.ts")] {
        scroll_to(&review, cx, |r| {
            let c = r.shown.doc.as_ref().unwrap().file_rows[file_index(r, "src/c.ts")] as usize;
            r.shown.layout.top(c) - down * r.viewport_height()
        });
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, current)), "{down}"));
    }
    // The next file is still the one that isn't at the top yet, and then the current one.
    focus_diff(&review, cx);
    cx.simulate_keystrokes("shift-j");
    review.read_with(cx, |r, _| {
        let c = file_index(r, "src/c.ts");
        assert_eq!((r.current_file(), r.nav_y()), (Some(c), r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[c] as usize)));
    });
}

#[gpui::test]
fn scrolling_passes_every_file_in_order_also_the_short_ones_at_the_ends(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..24).map(|i| format!("f{i:02}.txt")).collect();
    let files: Vec<_> = names.iter().map(|n| (n.as_str(), "old\n".to_owned(), lines(6, |i| format!("{n} {i}")))).collect();
    let repo = Fixture::new(&files);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let mut seen = Vec::new();
    let end = review.read_with(cx, |r, _| r.content_height() - r.viewport_height());
    let mut y = 0.;
    while y <= end + 20. {
        scroll_to(&review, cx, |_| y);
        let file = review.read_with(cx, |r, _| r.current_file().unwrap());
        if seen.last() != Some(&file) {
            seen.push(file);
        }
        y += 20.;
    }
    assert_eq!(seen, (0..24).collect::<Vec<_>>());
    // One gone to by name is current, also where it can't be scrolled to the top.
    for file in [23, 21, 3] {
        review.update(cx, |r, cx| r.go_to_file(file, cx));
        cx.run_until_parked();
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file)));
        // And ⌘F finds in it.
        focus_diff(&review, cx);
        cx.simulate_keystrokes("cmd-f");
        review.read_with(cx, |r, _| assert_eq!(r.find.as_ref().unwrap().file, file));
        cx.simulate_keystrokes("escape");
    }
}

#[gpui::test]
fn a_diff_that_fits_the_view_starts_at_its_first_file(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", "old\n".into(), "a\n".into()), ("b.txt", "old\n".into(), "b\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).read_with(cx, |r, _| assert_eq!(r.current_file(), Some(0)));
}

#[gpui::test]
fn a_file_gone_to_is_outlined_for_a_moment(cx: &mut TestAppContext) {
    use crate::flash::On;
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let outlined = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.flash.as_ref().map(|f| f.on));
    let path = |cx: &mut VisualTestContext, p: &str| review.read_with(cx, |r, _| file_index(r, p));
    assert_eq!(outlined(cx), None, "not when the diff opens");
    focus_diff(&review, cx);
    let (b, c) = (path(cx, "src/b.ts"), path(cx, "src/c.ts"));
    cx.simulate_keystrokes("shift-j");
    assert_eq!(outlined(cx), Some(On::File(b)));
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("c.ts");
    cx.simulate_keystrokes("enter");
    assert_eq!(outlined(cx), Some(On::File(c)));
    review.update(cx, |r, cx| r.show_file("src/b.ts".into(), Some(60), cx));
    cx.run_until_parked();
    assert_eq!(outlined(cx), Some(On::File(b)));
    // It goes by itself: nothing else draws the window.
    std::thread::sleep(crate::flash::LASTS);
    cx.executor().advance_clock(crate::flash::LASTS);
    cx.run_until_parked();
    assert_eq!(outlined(cx), None);
    // Staying on a file while the layout changes isn't going to one.
    cx.simulate_keystrokes("alt-cmd-[ alt-cmd-]");
    ws.update(cx, |w, cx| w.set_one_file(true, cx));
    cx.run_until_parked();
    assert_eq!(outlined(cx), None);
}

// ---- crashes on empty or filtered diffs ------------------------------------------------

/// No changes: `main` against itself.
fn empty() -> DiffSpec {
    DiffSpec::direct("main", "main")
}

fn set_filter(review: &Entity<Review>, cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| review.update(cx, |r, cx| r.set_filter_for_script(text, window, cx)));
    cx.run_until_parked();
}

#[gpui::test]
fn filtering_an_empty_comparison(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open_spec(cx, &repo.path, empty());
    let review = active(&ws, cx);
    set_filter(&review, cx, "src");
    review.read_with(cx, |r, _| assert!(r.shown.doc.as_ref().unwrap().rows.is_empty()));
}

#[gpui::test]
fn the_find_bar_survives_a_switch_to_an_empty_comparison(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("assistant");
    review.update(cx, |r, cx| r.load_doc(empty(), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(r.find.as_ref().unwrap().result.matches.is_empty()));
}

#[gpui::test]
fn hunk_keys_without_files_in_one_file_mode(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, _| {
        r.one_file = true;
        r.rows_changed();
    });
    // Every file filtered out.
    set_filter(&review, cx, "nothing-matches");
    focus_diff(&review, cx);
    cx.simulate_keystrokes("k j");
    // And no files at all.
    review.update(cx, |r, cx| r.load_doc(empty(), cx));
    cx.run_until_parked();
    focus_diff(&review, cx);
    cx.simulate_keystrokes("j k");
}

#[gpui::test]
fn a_filtered_out_file_leaves_the_commits_files(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    set_filter(&review, cx, "a.ts");
    review.read_with(cx, |r, _| {
        assert_eq!(files_listed(r), vec![file_index(r, "src/a.ts")]);
    });
    // Going to a hidden file does nothing.
    review.update(cx, |r, cx| {
        let b = file_index(r, "src/b.ts");
        r.go_to_file(b, cx);
    });
}

#[gpui::test]
fn a_request_for_a_filtered_out_file_clears_the_filter(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    set_filter(&review, cx, "a.ts");
    review.update(cx, |r, cx| r.show_file("src/c.ts".into(), Some(70), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, cx| {
        assert_eq!(r.filter.text, "");
        assert_eq!(r.filter_input.read(cx).value(), "");
        assert!(on_screen(r, row_of(r, "src/c.ts", 70)));
    });
}

#[gpui::test]
fn a_request_for_a_line_waits_for_the_comparison_it_opens(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open_spec(cx, &repo.path, empty());
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.load_doc(DiffSpec::merge_base("main", "feature"), cx);
        r.show_file("src/c.ts".into(), Some(70), cx);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(on_screen(r, row_of(r, "src/c.ts", 70))));
}

// ---- the current file -------------------------------------------------------------------

/// A long a.ts, then short b.ts and c.ts (whose headers can't reach the top of the view).
fn short_tail_repo() -> Fixture {
    let base = |p: &str| lines(10, |i| format!("// {p} {i}"));
    Fixture::new(&[
        ("src/a.ts", base("a"), base("a") + &lines(300, |i| format!("const a{i} = {i};"))),
        ("src/b.ts", base("b"), base("b") + "const b = 1;\n"),
        ("src/c.ts", base("c"), base("c") + "const c = 1;\n"),
    ])
}

#[gpui::test]
fn shift_j_reaches_short_files_at_the_end(cx: &mut TestAppContext) {
    let repo = short_tail_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    for path in ["src/b.ts", "src/c.ts"] {
        cx.simulate_keystrokes("shift-j");
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, path)), "shift-j → {path}"));
    }
    cx.simulate_keystrokes("shift-k");
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/b.ts"))));
}

#[gpui::test]
fn a_folded_file_at_the_top_is_the_current_one(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("alt-cmd-[");
    review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, "src/a.ts"))));
    for path in ["src/b.ts", "src/c.ts"] {
        cx.simulate_keystrokes("shift-j");
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file_index(r, path)), "shift-j → {path}"));
    }
}

#[gpui::test]
fn k_in_one_file_mode_stays_in_a_folded_file(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.one_file = true;
        r.rows_changed();
        let a = file_index(r, "src/a.ts");
        r.toggle_fold(a, cx);
    });
    focus_diff(&review, cx);
    cx.simulate_keystrokes("k");
    review.read_with(cx, |r, _| assert_eq!(r.shown.view_file, file_index(r, "src/a.ts")));
}

// ---- selection --------------------------------------------------------------------------

#[gpui::test]
fn copying_a_file_leaves_out_the_missing_newline_note(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", "one\n".into(), "one\ntwo".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select_file_at(0, cx));
    review.read_with(cx, |r, _| {
        let text = crate::selection::selected_text(r.shown.doc.as_ref().unwrap(), r.shown.text_sel.as_ref().unwrap());
        assert!(!text.contains("No newline"), "{text:?}");
    });
}

#[gpui::test]
fn filtering_out_a_selected_file_drops_the_selection(cx: &mut TestAppContext) {
    let repo = nav_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        let from = row_of(r, "src/a.ts", 25) as u32;
        let to = doc.file_rows[file_index(r, "src/b.ts")];
        let pos = |row| crate::selection::TextPos { row, offset: 0 };
        r.shown.text_sel = Some(crate::selection::TextSelection::new(doc, pos(from), pos(to), crate::selection::SelSide::Unified));
    });
    set_filter(&review, cx, "!b.ts");
    review.read_with(cx, |r, _| assert!(r.shown.text_sel.is_none()));
}

// ---- commits ------------------------------------------------------------------------------

/// `feature` has three commits on a.ts: `one` (adds "first"), `two` (adds "temp" and
/// "second") and `three` (removes "temp", adds "needle").
fn commits_repo() -> Fixture {
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into())]);
    let commit = |text: &str, msg: &str| {
        std::fs::write(repo.path.join("a.ts"), text).unwrap();
        git(&repo.path, &["commit", "-q", "-am", msg]);
    };
    commit("base\nfirst\ntemp\nsecond\n", "two");
    commit("base\nfirst\nsecond\nneedle\n", "three");
    repo
}

/// Searches every commit for `query` (the Commits panel).
fn search_commits(review: &Entity<Review>, cx: &mut VisualTestContext, query: &str) {
    review.update(cx, |r, _| {
        r.panel = crate::commits_view::Panel::Commits;
        r.commit_scope = crate::commit_search::CommitScope::All;
    });
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input(query);
}

/// The `i`th commit listed, from the oldest.
fn nth(r: &Review, i: usize) -> crate::commits_view::Selection {
    crate::commits_view::Selection::Commit(commit_list(r).list[i].sha.clone())
}

fn nth_of(review: &Entity<Review>, cx: &mut VisualTestContext, i: usize) -> crate::commits_view::Selection {
    review.read_with(cx, |r, _| nth(r, i))
}

fn commit_list(r: &Review) -> &crate::commits_view::Commits {
    match &r.commits {
        crate::commits_view::CommitsState::Ready(c) => c,
        _ => panic!("commits not loaded"),
    }
}

#[gpui::test]
fn shift_enter_in_the_commits_search_opens_the_last_hit(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "s");
    cx.run_until_parked();
    let last = review.read_with(cx, |r, _| {
        let all = r.all_hits.as_ref().expect("hits");
        let k = all.hits.len() - 1;
        (k, all.hits[k].result.matches.len() - 1)
    });
    review.update(cx, |r, cx| r.step_hit(false, cx));
    review.read_with(cx, |r, _| assert_eq!(r.all_hits.as_ref().unwrap().current, Some(last)));
}

#[gpui::test]
fn results_of_an_older_commits_search_cant_be_opened(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "first");
    cx.run_until_parked();
    review.update(cx, |r, cx| {
        // Another query, still searching: Enter can't open the old results.
        r.query = "second".into();
        r.rerun_commit_search(cx);
        r.step_hit(true, cx);
        assert_eq!(r.all_hits.as_ref().unwrap().current, None);
    });
    cx.run_until_parked();
    review.update(cx, |r, cx| r.step_hit(true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert!(current_text(r).unwrap().contains("second")));
}

/// `feature` has a commit changing a.ts, then one changing it again and adding 100 lines to
/// b.ts, the last `unique100`.
fn long_commit_repo() -> Fixture {
    let repo = Fixture::new(&[("a.ts", "base\n".into(), "base\nfirst\n".into())]);
    std::fs::write(repo.path.join("a.ts"), "base\nfirst\nsecond\n").unwrap();
    std::fs::write(repo.path.join("b.ts"), lines(100, |i| if i == 100 { "unique100".into() } else { format!("b{i}") })).unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "long"]);
    repo
}

#[gpui::test]
fn a_hit_on_its_way_isnt_looked_for_in_another_commit(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "unique100");
    cx.run_until_parked();
    let other = review.update(cx, |r, cx| {
        let hit = r.all_hits.as_ref().expect("hits").hits[0].commit.clone();
        let other = usize::from(commit_list(r).list[0].sha == hit);
        // The hit, then straight away another commit.
        r.step_hit(true, cx);
        r.select(nth(r, other), cx);
        other
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.sel, nth(r, other));
        assert!(r.pending_match.is_none());
    });
}

/// The list read again while a hit's commit is on its way: the commit is found at its new
/// place, and the hit with it.
#[gpui::test]
fn a_hit_on_its_way_is_shown_though_its_commit_moved_in_the_list(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "unique100");
    cx.run_until_parked();
    let held = hold("select");
    review.update(cx, |r, cx| r.step_hit(true, cx));
    std::fs::write(repo.path.join("c.ts"), "later\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "later"]);
    refresh(&review, cx);
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.sel, nth(r, 1));
        assert_eq!(commit_list(r).list[1].subject, "long");
        let m = r.highlights().1.expect("the hit");
        assert_eq!(r.shown.doc.as_ref().unwrap().diff.line_text(&r.shown.doc.as_ref().unwrap().diff.lines[m.line as usize]), "unique100");
        assert!(on_screen(r, row_of(r, "b.ts", 100)));
    });
}

/// The commit shown is none of the comparison's any more by the time the hit's one is there.
#[gpui::test]
fn a_hit_on_its_way_is_shown_though_the_commit_before_it_is_gone(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let (first, long) = (nth_of(&review, cx, 0), nth_of(&review, cx, 1));
    review.update(cx, |r, cx| r.select(first, cx));
    search_commits(&review, cx, "unique100");
    cx.run_until_parked();
    let held = hold("select");
    review.update(cx, |r, cx| r.step_hit(true, cx));
    git(&repo.path, &["branch", "-f", "main", "feature~1"]);
    refresh(&review, cx);
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!((&r.shown.sel, commit_list(r).list.len()), (&long, 1));
        assert!(r.highlights().1.is_some() && on_screen(r, row_of(r, "b.ts", 100)));
    });
}

/// None of a commit that isn't listed is, while they are searched again: nothing is gone to then.
#[gpui::test]
fn hits_are_of_the_commits_listed(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "unique100");
    cx.run_until_parked();
    assert_eq!(review.read_with(cx, |r, _| r.all_hits.as_ref().unwrap().hits.len()), 1);
    git(&repo.path, &["reset", "-q", "--hard", "feature~1"]);
    let held = hold("hits");
    refresh(&review, cx);
    review.update(cx, |r, cx| {
        assert!(r.all_hits.is_none());
        r.step_hit(true, cx);
        assert_eq!((&r.shown.sel, &r.selection, &r.pending_match), (&crate::commits_view::Selection::All, &crate::commits_view::Selection::All, &None));
    });
    release(held, cx);
    review.read_with(cx, |r, _| assert_eq!(r.all_hits.as_ref().unwrap().hits.len(), 0));
}

/// Nor once its commit is opened later, for itself.
#[gpui::test]
fn a_hit_given_up_for_another_comparison_isnt_gone_to_later(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "unique100");
    cx.run_until_parked();
    let held = hold("select");
    review.update(cx, |r, cx| r.step_hit(true, cx));
    review.update(cx, |r, cx| r.set_explicit(DiffSpec::direct("main", "feature"), cx));
    release(held, cx);
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!((&r.shown.sel, r.scroll_y(), r.current_match), (&nth(r, 1), 0., None)));
}

#[gpui::test]
fn a_hit_the_filter_hides_by_the_time_it_comes_isnt_shown(cx: &mut TestAppContext) {
    let repo = long_commit_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "unique100");
    cx.run_until_parked();
    let held = hold("select");
    let hit = review.update(cx, |r, cx| {
        r.step_hit(true, cx);
        crate::commits_view::Selection::Commit(r.all_hits.as_ref().expect("hits").hits[0].commit.clone())
    });
    set_filter(&review, cx, "a.ts");
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.sel, hit);
        let doc = r.shown.doc.as_ref().unwrap();
        assert_eq!(files_listed(r).iter().map(|&f| doc.diff.files[f].path()).collect::<Vec<_>>(), ["a.ts"]);
    });
}

#[gpui::test]
fn a_search_has_no_results_once_its_document_is_gone(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update_in(cx, |r, window, cx| r.set_query_text("needle", window, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.results_summary().as_ref(), "1 in 1 file"));
    review.update(cx, |r, cx| r.load_doc(DiffSpec::direct("main", "nowhere"), cx));
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| r.set_query_text("other", window, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert!(r.shown.doc.is_none());
        assert_eq!(r.results_summary().as_ref(), "0 matches");
    });
}

#[gpui::test]
fn a_commits_search_that_fails_says_so(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // The patches can't be read.
    std::fs::rename(repo.path.join(".git"), repo.path.join(".git-away")).unwrap();
    search_commits(&review, cx, "needle");
    cx.run_until_parked();
    std::fs::rename(repo.path.join(".git-away"), repo.path.join(".git")).unwrap();
    review.read_with(cx, |r, _| assert_eq!(r.all_hits_summary().as_deref(), Some("Search failed")));
}

#[gpui::test]
fn another_comparison_drops_a_running_commits_search(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    search_commits(&review, cx, "needle");
    review.update(cx, |r, cx| {
        // A search still running when the range changes: its results, of the old range's
        // commits, must not come in.
        r.rerun_commit_search(cx);
        let running = r.hits_generation;
        r.load_doc(DiffSpec::merge_base("main", "feature~2"), cx);
        assert_ne!(r.hits_generation, running);
    });
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        let list = &commit_list(r).list;
        assert_eq!(list.len(), 1);
        assert!(r.all_hits.as_ref().is_none_or(|a| a.hits.iter().all(|h| h.commit == list[0].sha)));
    });
}

#[gpui::test]
fn a_direct_comparison_shows_its_range_with_two_dots(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "feature"));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert_eq!(commit_list(r).range_label, "main..feature"));
}

#[gpui::test]
fn all_changes_counts_the_comparison_not_the_sum_of_its_commits(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // first, second and needle; temp came and went.
    review.read_with(cx, |r, _| assert_eq!(r.all_changes_counts(), Some((3, 0))));
    review.update(cx, |r, cx| r.select(nth(r, 1), cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(r.all_changes_counts(), Some((3, 0)), "while a commit is shown"));
}

// ---- comparisons, recents, the palette ---------------------------------------------------

#[gpui::test]
fn the_filter_files_command_leaves_the_filter_focused(cx: &mut TestAppContext) {
    use gpui::Focusable;
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-p");
    cx.simulate_input("Filter files");
    cx.simulate_keystrokes("enter");
    cx.update(|window, cx| assert!(review.read(cx).filter_input.focus_handle(cx).is_focused(window)));
}

#[gpui::test]
fn local_and_remote_leave_explicit_refs_alone(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        r.set_loc(true, dv_core::compare::Loc::Remote, cx);
        r.toggle_loc(false, cx);
        assert_eq!(r.explicit, Some(DiffSpec::merge_base("main", "feature")));
    });
}

#[gpui::test]
fn a_preset_replaces_the_refs_of_a_tab_not_read_yet(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    // A second tab, not shown (so not read), with explicit refs.
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::direct("main", "feature")), ..TabSpec::default() };
    let tab = cx.update(|window, cx| ws.update(cx, |w, cx| w.background_tab(spec, window, cx)));
    tab.update(cx, |r, cx| {
        let cmp = dv_core::compare::Comparison::new(dv_core::compare::Preset::LocalBase);
        r.apply(&TabSpec { path: repo.path.clone(), comparison: Some(cmp), ..TabSpec::default() }, cx);
        assert_eq!(r.explicit, None);
    });
}

#[gpui::test]
fn a_recent_comparison_reopens_with_its_refs(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::direct("main", "feature"));
    ws.read_with(cx, |w, _| {
        let recent = w.recents.first().expect("remembered");
        let spec = crate::workspace::recent_spec(recent);
        assert_eq!(spec.explicit, Some(DiffSpec::direct("main", "feature")));
    });
}

/// b.ts: 40 lines on main; `feature` changes lines 5 and 35, so lines 9–31 are hidden
/// between its two hunks. Above it, a.ts is long: b.ts isn't drawn (or read) at first.
fn context_repo() -> Fixture {
    let base = lines(40, |i| format!("// line {i}"));
    let changed = lines(40, |i| if i == 5 || i == 35 { format!("// changed {i}") } else { format!("// line {i}") });
    Fixture::new(&[("a.ts", String::new(), lines(300, |i| format!("const a{i} = {i};"))), ("b.ts", base, changed)])
}

/// The text of the shown line numbered `new_no` (new side) in b.ts, if it is shown.
fn shown_line(r: &Review, new_no: u32) -> Option<String> {
    let doc = r.shown.doc.as_ref()?;
    let b = file_index(r, "b.ts") as u32;
    doc.rows.iter().filter(|row| row.kind == dv_core::RowKind::Line && row.file == b).find_map(|row| {
        let l = row.line()?;
        let line = &doc.diff.lines[l as usize];
        (line.new_no == new_no).then(|| doc.diff.line_text(line).to_owned())
    })
}

#[gpui::test]
fn shown_context_comes_from_the_commit_the_diff_shows(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // The branch moves on after the diff was read.
    let moved = lines(40, |i| match i {
        5 | 35 => format!("// changed {i}"),
        20 => "// moved on".into(),
        _ => format!("// line {i}"),
    });
    std::fs::write(repo.path.join("b.ts"), moved).unwrap();
    git(&repo.path, &["commit", "-q", "-am", "later"]);
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20).as_deref(), Some("// line 20")));
}

#[gpui::test]
fn context_of_a_file_changed_since_is_not_shown(cx: &mut TestAppContext) {
    let repo = context_repo();
    // Uncommitted changes on main's working tree: lines 5 and 35.
    git(&repo.path, &["checkout", "-q", "main"]);
    let edited = lines(40, |i| if i == 5 || i == 35 { format!("// edited {i}") } else { format!("// line {i}") });
    std::fs::write(repo.path.join("b.ts"), &edited).unwrap();
    std::fs::write(repo.path.join("a.ts"), lines(300, |i| format!("const a{i} = {i};"))).unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    // Edited again since: a line added at the top shifts the rest.
    std::fs::write(repo.path.join("b.ts"), format!("// new first line\n{edited}")).unwrap();
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| assert_eq!(shown_line(r, 20), None, "nothing out of step with the diff"));
}

// ---- coming back to the app ---------------------------------------------------------------

/// `main` with uncommitted changes: a.ts (300 lines added), b.ts (30 added after line 20,
/// so lines 18–53 show), c.ts (one line changed).
fn worktree_repo() -> Fixture {
    let base = |p: &str, n| lines(n, |i| format!("// {p} {i}"));
    let repo = Fixture::new(&[("a.ts", base("a", 10), base("a", 10)), ("b.ts", base("b", 60), base("b", 60)), ("c.ts", base("c", 10), base("c", 10) + "// on feature\n")]);
    git(&repo.path, &["checkout", "-q", "main"]);
    let write = |name: &str, text: String| std::fs::write(repo.path.join(name), text).unwrap();
    write("a.ts", base("a", 10) + &lines(300, |i| format!("const a{i} = {i};")));
    let b = base("b", 60);
    let (head, tail) = b.split_at(b.match_indices('\n').nth(19).unwrap().0 + 1);
    write("b.ts", format!("{head}{}{tail}", lines(30, |i| format!("const b{i} = {i};"))));
    write("c.ts", base("c", 10).replace("// c 5", "// c five"));
    repo
}

/// Leaves the app and comes back (after `meanwhile`).
fn come_back(cx: &mut VisualTestContext, meanwhile: impl FnOnce()) {
    cx.deactivate_window();
    meanwhile();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

#[gpui::test]
fn coming_back_shows_the_files_as_they_are_now_where_you_were(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| {
        let c = file_index(r, "c.ts");
        r.toggle_fold(c, cx);
    });
    scroll_to(&review, cx, |r| r.shown.layout.top(row_of(r, "b.ts", 40)) - 100.);
    let on_screen_at = |r: &Review| r.shown.layout.top(row_of(r, "b.ts", 40)) - r.scroll_y();
    let before = review.read_with(cx, |r, _| on_screen_at(r));
    come_back(cx, || {
        // Ten more lines in a.ts, above what is being read.
        let a = std::fs::read_to_string(repo.path.join("a.ts")).unwrap();
        std::fs::write(repo.path.join("a.ts"), lines(10, |i| format!("// new {i}")) + &a).unwrap();
    });
    review.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        assert_eq!(doc.diff.files[file_index(r, "a.ts")].additions, 310, "the diff as it is now");
        assert!(doc.is_folded(file_index(r, "c.ts")), "folded files stay folded");
        assert!((on_screen_at(r) - before).abs() < 0.5, "b.ts line 40 stays where it was");
    });
}

#[gpui::test]
fn coming_back_to_an_unchanged_diff_changes_nothing(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select_file_at(0, cx));
    let serial = review.read_with(cx, |r, _| r.shown.serial);
    come_back(cx, || {});
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.serial, serial, "the same diff, not reloaded");
        assert!(r.shown.text_sel.is_some(), "the selection stays");
    });
}

#[gpui::test]
fn a_tab_in_the_background_is_refreshed_when_shown(cx: &mut TestAppContext) {
    let repo = worktree_repo();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let first = active(&ws, cx);
    // A second tab on top.
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    cx.update(|window, cx| ws.update(cx, |w, cx| w.open(spec, None, true, false, window, cx)));
    cx.run_until_parked();
    come_back(cx, || std::fs::write(repo.path.join("c.ts"), "changed\n").unwrap());
    cx.update(|window, cx| ws.update(cx, |w, cx| w.activate(0, window, cx)));
    cx.run_until_parked();
    first.read_with(cx, |r, _| {
        let doc = r.shown.doc.as_ref().unwrap();
        assert_eq!(doc.diff.files[file_index(r, "c.ts")].additions, 1);
        assert_eq!(doc.diff.files[file_index(r, "c.ts")].deletions, 10);
    });
}

#[gpui::test]
fn all_changes_catch_up_after_a_commit_was_shown(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.select(nth(r, 0), cx));
    cx.run_until_parked();
    come_back(cx, || {
        std::fs::write(repo.path.join("a.ts"), "base\nfirst\nsecond\nneedle\nlater\n").unwrap();
        git(&repo.path, &["commit", "-q", "-am", "four"]);
    });
    review.update(cx, |r, cx| r.select(crate::commits_view::Selection::All, cx));
    cx.run_until_parked();
    review.read_with(cx, |r, _| {
        assert_eq!(r.shown.doc.as_ref().unwrap().diff.files[0].additions, 4);
        assert_eq!(commit_list(r).list.len(), 4);
    });
}

// ---- cancelling a search ----------------------------------------------------------------

#[gpui::test]
fn escape_in_the_search_field_goes_to_the_diff_and_then_ends_the_search(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("assistant");
    cx.simulate_keystrokes("enter");
    review.read_with(cx, |r, _| assert_eq!((r.search.matches.len(), r.current_match), (4, Some(0))));
    // The keys are the diff's again, on the match, and go on from it.
    cx.simulate_keystrokes("escape");
    review.read_with(cx, |r, _| assert_eq!((r.query.as_str(), r.current_match), ("assistant", Some(0))));
    cx.simulate_keystrokes("n");
    review.read_with(cx, |r, cx| assert_eq!((r.search_input.read(cx).value().as_ref(), r.current_match), ("assistant", Some(1))));
    cx.simulate_keystrokes("escape");
    review.read_with(cx, |r, cx| {
        assert_eq!(r.search_input.read(cx).value(), "");
        assert_eq!(r.query, "");
        assert!(r.search.matches.is_empty() && r.current_match.is_none());
        assert!(!r.showing_results());
        assert!(r.highlights().0.matches.is_empty(), "no highlights left in the diff");
    });
}

/// The keys never stay with a field that is out of sight, or that there is nothing to do in.
#[gpui::test]
fn the_keys_come_back_from_the_fields_of_the_panel(cx: &mut TestAppContext) {
    let repo = search_repo();
    comments::leave(&repo, "src/a.ts", dv_core::comments::Side::New, (1, 1), "Why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let in_diff = |cx: &mut VisualTestContext| cx.update(|window, cx| review.read(cx).diff_focus.is_focused(window));
    // Esc in an empty field too, and in the comments' search.
    for keys in ["cmd-shift-f", "ctrl-3 ctrl-3"] {
        for leave in ["escape", "cmd-b"] {
            focus_diff(&review, cx);
            cx.simulate_keystrokes(keys);
            cx.run_until_parked();
            assert!(!in_diff(cx), "{keys}: in the field");
            cx.simulate_keystrokes(leave);
            cx.run_until_parked();
            assert!(in_diff(cx), "{keys}, then {leave}");
        }
        cx.simulate_keystrokes("cmd-b");
    }
    // What is written in a comment stays being written.
    cx.simulate_keystrokes("ctrl-1");
    review.update_in(cx, |r, window, cx| r.comment_on(0, dv_core::comments::Side::New, 1, 1, window, cx));
    cx.run_until_parked();
    assert!(!in_diff(cx));
    cx.simulate_keystrokes("cmd-b");
    cx.run_until_parked();
    assert!(!in_diff(cx), "still in the comment");
}

/// A press of the right button leaves the keys where the left one does, once a menu it opens is gone.
#[gpui::test]
fn a_right_click_leaves_the_keys_to_the_diff(cx: &mut TestAppContext) {
    let repo = search_repo();
    comments::leave(&repo, "src/a.ts", dv_core::comments::Side::New, (1, 1), "Why?");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("ctrl-3");
    cx.run_until_parked();
    for at in ["comment-row-1", "presets"] {
        focus_diff(&review, cx);
        let at_ = cx.debug_bounds(Box::leak(at.to_owned().into_boxed_str())).unwrap_or_else(|| panic!("no {at}")).center();
        cx.simulate_mouse_down(at_, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.simulate_mouse_up(at_, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
        if at == "comment-row-1" {
            assert!(cx.update(|window, cx| !review.read(cx).diff_focus.is_focused(window)), "its menu has them");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
        assert!(cx.update(|window, cx| review.read(cx).diff_focus.is_focused(window)), "on {at}");
    }
    // A field keeps them.
    cx.simulate_keystrokes("ctrl-3");
    cx.run_until_parked();
    let at = cx.debug_bounds("comment-row-1").unwrap();
    let field = gpui::point(at.center().x - px(40.), px(114.));
    cx.simulate_mouse_down(field, gpui::MouseButton::Right, gpui::Modifiers::default());
    cx.simulate_mouse_up(field, gpui::MouseButton::Right, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.update(|window, cx| gpui::Focusable::focus_handle(&review.read(cx).comments_input, cx).is_focused(window)));
}

#[gpui::test]
fn the_clear_button_ends_the_search(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("assistant");
    cx.run_until_parked();
    let button = cx.debug_bounds("clear-search").expect("the clear button is shown");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    review.read_with(cx, |r, cx| {
        assert_eq!(r.search_input.read(cx).value(), "");
        assert_eq!(r.query, "");
        assert!(r.search.matches.is_empty() && !r.showing_results());
    });
}

#[gpui::test]
fn escape_in_the_diff_ends_the_search_once_nothing_else_is_open(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    cx.simulate_keystrokes("cmd-shift-f");
    cx.simulate_input("assistant");
    cx.simulate_keystrokes("enter");
    // Reading on in the diff, a selection made.
    focus_diff(&review, cx);
    review.update(cx, |r, cx| r.select_file_at(0, cx));
    cx.simulate_keystrokes("escape");
    review.read_with(cx, |r, _| {
        assert!(r.shown.text_sel.is_none(), "first the selection");
        assert_eq!(r.search.matches.len(), 4);
    });
    cx.simulate_keystrokes("escape");
    review.read_with(cx, |r, cx| {
        assert_eq!((r.query.as_str(), r.search_input.read(cx).value().to_string()), ("", String::new()));
        assert!(r.highlights().0.matches.is_empty());
    });
}

#[gpui::test]
fn the_diff_follows_its_width_at_once(cx: &mut TestAppContext) {
    let long = |w: &str| lines(30, |i| format!("const {w}{i} = [{}];", "'a long line of words', ".repeat(12)));
    let repo = Fixture::new(&[("a.ts", long("old"), long("new"))]);
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    cx.run_until_parked();
    let review = active(&ws, cx);
    let laid_out = |cx: &mut VisualTestContext| {
        review.read_with(cx, |r, _| {
            let drawn = f32::from(r.diff_scroll.bounds().size.width);
            assert!((r.shown.wrapped_w - drawn).abs() < 0.5, "wrapped for {}, drawn {drawn} wide", r.shown.wrapped_w);
            (drawn, r.shown.layout.total())
        })
    };
    let both = laid_out(cx);
    // Nothing but the keys: no pointer move to draw the window again.
    cx.simulate_keystrokes("alt-cmd-b");
    let no_sidebar = laid_out(cx);
    assert!(no_sidebar.0 > both.0 && no_sidebar.1 < both.1, "{no_sidebar:?} after {both:?}");
    cx.simulate_keystrokes("cmd-b");
    let alone = laid_out(cx);
    assert!(alone.0 > no_sidebar.0 && alone.1 < no_sidebar.1, "{alone:?} after {no_sidebar:?}");
    cx.simulate_keystrokes("alt-cmd-b cmd-b");
    assert_eq!(laid_out(cx), both);
    cx.simulate_resize(size(px(1000.), px(900.)));
    assert!(laid_out(cx).0 < both.0);
}

#[gpui::test]
fn the_window_is_see_through_in_every_theme(cx: &mut TestAppContext) {
    use crate::{persist::Appearance, themes::ColorTheme};
    let repo = search_repo();
    let (_, cx) = open(cx, &repo.path);
    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        for theme in ColorTheme::ALL {
            cx.update(|_, cx| crate::settings::update(cx, |s| (s.appearance, s.theme) = (appearance, theme)));
            let root = cx.update(|_, cx| gpui_component::Theme::global(cx).tokens.background);
            assert_eq!(root, gpui::transparent_black().into(), "{theme:?} {appearance:?}: Kit paints nothing under the glass");
        }
    }
}

#[gpui::test]
fn find_covers_the_lines_shown_around_the_hunks(cx: &mut TestAppContext) {
    let repo = context_repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "b.ts"), cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("// line");
    let found = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.find.as_ref().unwrap().result.matches.len());
    let hunks = found(cx);
    cx.simulate_keystrokes("enter");
    let current = review.read_with(cx, |r, _| current_text(r));
    review.update(cx, |r, cx| r.expand(file_index(r, "b.ts"), 1, true, cx));
    cx.run_until_parked();
    assert_eq!(found(cx), hunks + 23, "lines 9 to 31 too");
    review.read_with(cx, |r, _| assert_eq!(current_text(r), current, "the same match"));
    // In the order they are read in.
    let mut seen = Vec::new();
    for _ in 0..hunks + 23 {
        seen.push(review.read_with(cx, |r, _| r.find.as_ref().unwrap().current_match().map(|m| r.shown.doc.as_ref().unwrap().line_row(m.line).unwrap())));
        cx.simulate_keystrokes("enter");
    }
    assert!(seen.is_sorted(), "{seen:?}");
}

#[gpui::test]
fn selecting_all_of_a_folded_file_selects_nothing(cx: &mut TestAppContext) {
    let repo = Fixture::new(&[("a.txt", "before\n".into(), "after\n".into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-a");
    review.read_with(cx, |r, _| assert_eq!(r.selection_text().as_deref(), Some("before\nafter")));
    review.update(cx, |r, cx| r.set_all_folded(true, cx));
    cx.simulate_keystrokes("cmd-a");
    review.read_with(cx, |r, _| assert_eq!(r.selection_text(), None));
}

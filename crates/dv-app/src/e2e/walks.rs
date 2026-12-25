//! Whatever is done in a tab and in its repository, in whatever order, and whatever ends late: what
//! is known of the diff is of that diff all along, and at the end it is what a tab opened then has.
//!
//! `DV_WALKS` says how many walks each test takes instead of [`WALKS`], `DV_WALK` the only one:
//!
//! `DV_WALKS=200 cargo test -p dv-app --features dev-tools e2e::walks -- --nocapture`

use super::comments::{comment_on, start_again, store, write};
use super::reader::change;
use super::state::{ask, check, commit_shown, part};
use super::*;
use crate::commits_view::{CommitsState, Selection};
use crate::selection::{SelSide, TextPos, TextSelection};
use dv_core::comments::{NewThread, Side};

const WALKS: u64 = 5;
const STEPS: usize = 24;

/// Where a read can be held up.
const READS: [&str; 10] = ["text", "select", "refresh", "commits", "read-comments", "preview", "laying", "colours", "news", "search"];

/// Numbers that look random, the same from the same start (xorshift).
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n.max(1)
    }

    fn of<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        (!all.is_empty()).then(|| all[self.below(all.len())].clone())
    }
}

/// The steps taken: said if the walk fails.
struct Steps(u64, Vec<String>);

impl Drop for Steps {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("walk {} (DV_WALK={}):\n  {}", self.0, self.0, self.1.join("\n  "));
        }
    }
}

/// Four commits over `main`, which has two by itself, and changes that aren't committed.
fn repo() -> Fixture {
    let code = |to: &str| lines(80, |i| if i % 30 == 10 { format!("const c{i} = {to};") } else { format!("const c{i} = {i};{}", if i % 7 == 0 { " wide".repeat(90) } else { String::new() }) });
    let text = |to: &str| (1..=20).map(|i| format!("## Part {i}\n\nWhat part {i} is about{}.\n\n", if i % 9 == 0 { to } else { "" })).collect::<String>();
    let repo = Fixture::new(&[
        ("README.md", text(""), text(", in short")),
        ("package-lock.json", lines(20, |i| format!("a{i}")), lines(20, |i| format!("b{i}"))),
        ("src/a.ts", code("0"), code("1")),
        ("src/b.ts", code("0"), code("0")),
        ("src/deep/c.ts", code("0"), code("1")),
        ("src/gone.ts", code("9"), code("9")),
    ]);
    for (i, path) in ["src/a.ts", "src/b.ts", "src/deep/c.ts"].into_iter().enumerate() {
        change(&repo, path, 30 + i, &format!("const more = {i};"));
        git(&repo.path, &["commit", "-q", "-am", &format!("commit {i}")]);
    }
    let git_repo = dv_core::Repo::new(&repo.path);
    let content = git_repo.read_file(Some("feature"), "src/a.ts").unwrap().unwrap();
    let commit = ask(&repo, &["rev-parse", "feature"]);
    for (start, end) in [(10, 10), (30, 31), (70, 70)] {
        store(&repo).add(&NewThread { branch: "feature", commit: &commit, uncommitted: false, path: "src/a.ts", side: Side::New, start, end, text: "a comment", content: &content }).unwrap();
    }
    change(&repo, "src/b.ts", 60, "const uncommitted = 1;");
    repo
}

/// What a tab knows by reading, not by what was done in it: which part of what, its files and
/// their lines, the commits, how the files are marked and where the comments are.
fn facts(r: &Review) -> Vec<String> {
    let doc = r.shown.doc.as_ref().unwrap();
    let mut out = vec![format!("{:?} {:?}", commit_shown(r).unwrap_or(format!("{:?}", r.shown.sel)), r.explicit.as_ref().map(DiffSpec::range))];
    for (f, file) in doc.diff.files.iter().enumerate() {
        out.push(format!("{:?} {:?} {:?} +{} -{}, {:?}, shown: {}", file.old_path, file.new_path, file.status, file.additions, file.deletions, r.view(f), doc.is_shown(f)));
        out.extend(file.line_range().map(|l| &doc.diff.lines[l as usize]).map(|l| format!("  {} {} {:?} {}", l.old_no, l.new_no, l.kind, doc.diff.line_text(l))));
    }
    if let CommitsState::Ready(c) = &r.commits {
        out.push(format!("{} {} {:?} {:?}", c.base_sha, c.target_sha, c.files_read, c.rows));
        out.extend(c.list.iter().map(|c| format!("{} {} {:?}", c.sha, c.subject, c.files.iter().map(|f| (f.additions, f.deletions)).collect::<Vec<_>>())));
    }
    // Several can be written on a line in any order.
    let mut comments: Vec<String> = r.comments.shown.iter().map(|s| format!("{} {:?} {} {}", s.thread.id, s.at.place, s.at.path, s.past)).collect();
    comments.sort();
    out.extend(comments);
    out
}

/// The lines shown around the hunks are those of the version shown.
fn check_around(repo: &Fixture, r: &Review) {
    let (doc, side) = (r.shown.doc.as_ref().unwrap(), r.new_side_of_shown().expect("known"));
    for f in (0..doc.diff.files.len()).filter(|&f| doc.has_revealed(f)) {
        let path = doc.diff.files[f].new_path.as_deref().unwrap();
        let text = dv_core::Repo::new(&repo.path).read_file(side.as_deref(), path).unwrap().unwrap();
        let text = String::from_utf8(text).unwrap();
        let text: Vec<&str> = text.lines().collect();
        for l in doc.lines_of(f).map(|l| &doc.diff.lines[l as usize]).filter(|l| l.new_no > 0) {
            assert_eq!(doc.diff.line_text(l), text[l.new_no as usize - 1], "{path}:{}", l.new_no);
        }
    }
}

/// One step, and what it is.
fn step(repo: &Fixture, ws: &Entity<Workspace>, dice: &mut Dice, cx: &mut VisualTestContext) -> String {
    let review = active(ws, cx);
    let git = |args: &[&str]| git(&repo.path, args);
    let file = review.read_with(cx, |r, _| dice.of(&r.shown.doc.as_ref().map(|d| d.order.clone()).unwrap_or_default())).map(|f| f as usize);
    let on_disk = ["src/a.ts", "src/b.ts", "src/deep/c.ts", "README.md"].map(|p| repo.path.join(p).exists().then_some(p)).into_iter().flatten().collect::<Vec<_>>();
    let n = dice.below(1000);
    let what = match dice.below(30) {
        // What is shown.
        0..=5 => {
            let rows = review.read_with(cx, |r, _| if let CommitsState::Ready(c) = &r.commits { c.rows.clone() } else { Vec::new() });
            let sel = dice.of(&rows).filter(|_| !n.is_multiple_of(4)).unwrap_or(Selection::All);
            let said = format!("select {}", review.read_with(cx, |r, _| part(r, &sel)));
            review.update(cx, |r, cx| r.select(sel, cx));
            said
        }
        6 => {
            let spec = [DiffSpec::working_tree("main", false), DiffSpec::merge_base("main", "feature"), DiffSpec::direct("main", "feature~1")][n % 3].clone();
            let said = format!("compare {}", spec.range());
            review.update(cx, |r, cx| r.set_explicit(spec, cx));
            said
        }
        7 => {
            cx.simulate_keystrokes(if n.is_multiple_of(3) { "cmd-]" } else { "cmd-[" });
            "back or forward".into()
        }
        // What is done in it.
        8 => {
            review.update(cx, |r, cx| file.map(|f| r.toggle_fold(f, cx)));
            format!("fold {file:?}")
        }
        9 | 10 => {
            review.update(cx, |r, cx| file.map(|f| r.expand(f, n % (r.shown.doc.as_ref().unwrap().diff.files[f].hunks.len() + 1), n.is_multiple_of(2), cx)));
            format!("lines around {file:?}")
        }
        11 | 12 => {
            review.update(cx, |r, cx| {
                r.set_scroll_y(r.max_scroll() * n as f32 / 1000.);
                cx.notify();
            });
            format!("scroll to {n}")
        }
        13 => {
            review.update(cx, |r, _| {
                let Some(doc) = r.shown.doc.as_ref().filter(|d| d.rows.len() > 3) else { return };
                let row = n % (doc.rows.len() - 2);
                let side = if r.split { SelSide::New } else { SelSide::Unified };
                r.shown.text_sel = Some(TextSelection::new(doc, TextPos { row: row as u32, offset: 0 }, TextPos { row: row as u32 + 1, offset: 1 }, side));
                if let Some(f) = file {
                    r.set_file_x(f, 120.);
                }
            });
            format!("select text at {n}")
        }
        14 => {
            let text = ["", "const", "const c[1-3]0", "part"][n % 4];
            review.update_in(cx, |r, window, cx| {
                r.search_opts.regex = text.contains('[');
                r.set_query_text(text, window, cx);
                r.step_match(true, window, cx);
            });
            format!("search {text:?}")
        }
        15 => {
            focus_diff(&review, cx);
            cx.simulate_keystrokes("cmd-f");
            cx.simulate_input("c1");
            cx.simulate_keystrokes(if n.is_multiple_of(2) { "enter" } else { "escape" });
            "find".into()
        }
        16 => {
            let text = ["", "src", "b.ts"][n % 3];
            set_filter(&review, cx, text);
            format!("only files with {text:?}")
        }
        17 | 18 => {
            ws.update(cx, |w, cx| if n.is_multiple_of(2) { w.set_split(!w.split, cx) } else { w.set_one_file(!w.one_file, cx) });
            format!("another layout ({})", n % 2)
        }
        19 => {
            review.update(cx, |r, cx| file.map(|f| r.toggle_viewed(f, cx)));
            format!("viewed {file:?}")
        }
        20 => {
            review.update(cx, |r, cx| file.map(|f| if n.is_multiple_of(2) { r.toggle_card(f, cx) } else if r.shown.doc.as_ref().unwrap().diff.files[f].path().ends_with(".md") { r.toggle_preview(f, cx) }));
            format!("a card or a preview, {file:?}")
        }
        21 => {
            let there = review.read_with(cx, |r, _| {
                let d = r.shown.doc.as_ref()?;
                let i = d.diff.files.iter().position(|f| f.path() == "src/a.ts" && f.new_path.is_some()).filter(|&i| d.is_shown(i))?;
                d.diff.files[i].line_range().map(|l| d.diff.lines[l as usize].new_no).find(|&no| no > 0)
            });
            if let Some(no) = there {
                comment_on(&review, cx, "src/a.ts", Side::New, (no, no));
                cx.simulate_input("not sent");
                focus_diff(&review, cx);
            }
            format!("write a comment on {there:?}")
        }
        // What becomes of the repository.
        22 | 23 => {
            if let Some(path) = dice.of(&on_disk) {
                change(repo, path, 1 + n % 75, &format!("const edited = {n};"));
            }
            "edit".into()
        }
        24 => {
            write(repo, &format!("src/new{}.ts", n % 3), &lines(10 + n % 9, |i| format!("n{i}")));
            "a file more".into()
        }
        25 | 26 => {
            git(&["add", "-A"]);
            git(&["commit", "-q", "--allow-empty", "-m", &format!("committed {n}")]);
            "commit".into()
        }
        27 => {
            git(&["commit", "-q", "--amend", "--allow-empty", "-m", &format!("in other words {n}")]);
            "amend".into()
        }
        28 => {
            let many: usize = ask(repo, &["rev-list", "--count", "main..feature"]).parse().unwrap();
            if many > 2 {
                git(&["reset", "-q", "--hard", "feature~1"]);
            }
            "reset".into()
        }
        _ => {
            let many: usize = ask(repo, &["rev-list", "--count", "main..feature"]).parse().unwrap();
            if n.is_multiple_of(2) && many > 2 {
                git(&["branch", "-q", "-f", "main", &format!("feature~{}", many - 1)]);
            } else if ask(repo, &["rev-list", "--count", "main"]) != "1" {
                git(&["branch", "-q", "-f", "main", "main~1"]);
            }
            "another base".into()
        }
    };
    cx.run_until_parked();
    if n.is_multiple_of(3) || matches!(what.as_str(), "commit" | "amend" | "reset" | "another base" | "edit" | "a file more") {
        refresh(&review, cx);
        return what + ", and read again";
    }
    what
}

fn walk(cx: &mut TestAppContext, start: u64) {
    let mut dice = Dice(start.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut steps = Steps(start, Vec::new());
    let repo = repo();
    // What changes from here on is since that.
    if start.is_multiple_of(2) {
        super::since::leave(&repo, "src/a.ts", Side::New, (1, 1), "Why?");
    }
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    let mut held: Option<(oneshot::Sender<()>, usize)> = None;
    for _ in 0..STEPS {
        if held.is_none() && dice.below(3) == 0 {
            let at = READS[dice.below(READS.len())];
            // One that nothing came to is there still.
            HELD.with_borrow_mut(HashMap::clear);
            held = Some((hold(at), 1 + dice.below(3)));
            steps.1.push(format!("(hold {at})"));
        }
        steps.1.push(String::new());
        *steps.1.last_mut().unwrap() = step(&repo, &ws, &mut dice, cx);
        if let Some((sender, left)) = held.take() {
            if left > 0 {
                held = Some((sender, left - 1));
            } else {
                sender.send(()).ok();
                cx.run_until_parked();
                steps.1.push("(go on)".into());
            }
        }
        active(&ws, cx).read_with(cx, |r, _| check(r, held.is_none()));
    }
    drop(held);
    HELD.with_borrow_mut(HashMap::clear);
    cx.run_until_parked();
    let review = active(&ws, cx);
    refresh(&review, cx);
    let (was, sel, spec) = review.read_with(cx, |r, cx| {
        check(r, true);
        check_around(&repo, r);
        (facts(r), r.shown.sel.clone(), TabSpec { look: None, ..r.tab_spec(cx) })
    });
    let (split, one_file) = ws.read_with(cx, |w, _| (w.split, w.one_file));
    let text = review.read_with(cx, |r, _| r.filter.text.clone());
    drop(review);
    crate::comments::finish_writes_of(store(&repo).id());
    cx.update(|window, _| window.remove_window());
    let (new, cx) = start_again(State { tabs: vec![spec], split, one_file, ..State::default() }, cx);
    let review = active(&new, cx);
    set_filter(&review, cx, &text);
    review.update(cx, |r, cx| r.select(sel, cx));
    cx.run_until_parked();
    let now = review.read_with(cx, |r, _| {
        check(r, true);
        facts(r)
    });
    let differ = was.iter().zip(&now).find(|(a, b)| a != b);
    assert!(was == now, "walk {start}: the tab has {:?}, one opened anew {:?} ({} and {} facts)", differ.map(|d| d.0), differ.map(|d| d.1), was.len(), now.len());
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
}

fn walks(cx: &mut TestAppContext, first: u64) {
    if let Some(only) = std::env::var("DV_WALK").ok().and_then(|n| n.parse().ok()) {
        return if first == 0 { walk(cx, only) };
    }
    let n = std::env::var("DV_WALKS").ok().and_then(|n| n.parse().ok()).unwrap_or(WALKS);
    (0..n).for_each(|i| walk(cx, i * 4 + first));
}

#[gpui::test]
fn walks_one(cx: &mut TestAppContext) {
    walks(cx, 0);
}

#[gpui::test]
fn walks_two(cx: &mut TestAppContext) {
    walks(cx, 1);
}

#[gpui::test]
fn walks_three(cx: &mut TestAppContext) {
    walks(cx, 2);
}

#[gpui::test]
fn walks_four(cx: &mut TestAppContext) {
    walks(cx, 3);
}

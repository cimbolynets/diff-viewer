//! The diff is read again while it is read: only what changed changes.

use super::comments::comment_on;
use super::*;
use crate::selection::{SelSide, TextPos, TextSelection};
use dv_core::comments::Side;
use dv_core::marks::View;

/// `main` with uncommitted changes in three files, at two places of the second.
fn at_work() -> Fixture {
    let base = |p: &str| lines(90, |i| format!("let {p}{i} = {i}; // {p}"));
    let repo = Fixture::new(&["a.ts", "b.ts", "c.ts", "feature.ts"].map(|p| (p, base(&p[..1]), base(&p[..1]) + if p == "feature.ts" { "more\n" } else { "" })));
    git(&repo.path, &["checkout", "-q", "main"]);
    edit(&repo, "a.ts", |i, l| if i == 5 { "let changed = 5;\n".into() } else { l });
    edit(&repo, "b.ts", |i, l| if i == 20 || i == 60 { format!("let changed = {i};\n") } else { l });
    edit(&repo, "c.ts", |i, l| if i == 5 { "let changed = 6;\n".into() } else { l });
    repo
}

/// Writes `path` with each line as `to` makes it.
fn edit(repo: &Fixture, path: &str, to: impl Fn(usize, String) -> String) {
    let file = repo.path.join(path);
    let now: String = std::fs::read_to_string(&file).unwrap().split_inclusive('\n').enumerate().map(|(i, l)| to(i + 1, l.to_owned())).collect();
    std::fs::write(file, now).unwrap();
}

/// The row of line `no` of `path`, also one shown around the hunks.
fn row_at(r: &Review, path: &str, no: u32) -> usize {
    let doc = r.doc.as_ref().unwrap();
    doc.line_numbered(file_index(r, path), false, no).and_then(|l| doc.line_row(l)).unwrap() as usize
}

fn text_of(r: &Review, m: dv_core::Match) -> String {
    let d = &r.doc.as_ref().unwrap().diff;
    let l = &d.lines[m.line as usize];
    format!("{}:{}", l.new_no, d.line_text(l))
}

#[gpui::test]
fn what_is_held_on_to_stays_as_other_lines_change(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    // Lines shown around the second hunk of b.ts, one of them selected, and another found.
    review.update(cx, |r, cx| {
        let b = file_index(r, "b.ts");
        r.expand(b, 1, false, cx);
    });
    cx.run_until_parked();
    review.update_in(cx, |r, window, cx| r.set_query_text("// b", window, cx));
    cx.run_until_parked();
    // And in the find bar, which looks through the lines shown around too.
    review.update(cx, |r, cx| r.go_to_file(file_index(r, "b.ts"), cx));
    focus_diff(&review, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("50; //");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let at = review.update(cx, |r, cx| {
        let ix = r.search.matches.iter().position(|&m| text_of(r, m).starts_with("58:")).unwrap();
        r.select_match(ix, cx);
        let (row, end) = (row_at(r, "b.ts", 48), row_at(r, "b.ts", 58));
        let pos = |row: usize, offset| TextPos { row: row as u32, offset };
        r.text_sel = Some(TextSelection::new(r.doc.as_ref().unwrap(), pos(row, 4), pos(end, 7), SelSide::Unified));
        r.scroll_x.insert(file_index(r, "b.ts"), 33.);
        r.current()
    });
    cx.run_until_parked();
    let held = |r: &Review| {
        let find = r.find.as_ref().and_then(crate::find::Find::current_match).map(|m| text_of(r, m).split_once(':').unwrap().1.to_owned());
        (r.selection_text().unwrap(), find, r.current().map(|m| text_of(r, m).split_once(':').unwrap().1.to_owned()), r.scroll_x.get(&file_index(r, "b.ts")).copied())
    };
    let was = review.read_with(cx, |r, _| held(r));
    assert!(at.is_some() && was.0.lines().count() == 11 && was.1.as_deref() == Some("let b50 = 50; // b"), "{was:?}");
    // More in the file before it, and two lines more over the first hunk of its own.
    edit(&repo, "a.ts", |i, l| if i == 70 { format!("{l}let more = 1;\n") } else { l });
    edit(&repo, "b.ts", |i, l| if i == 19 { format!("{l}let two = 1;\nlet three = 2;\n") } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| {
        assert!(contents(r).contains("let three = 2;"));
        assert_eq!(held(r), was);
        assert!(r.results_summary().contains(" / "), "{}", r.results_summary());
        let lit = |no: u32| {
            let d = r.doc.as_ref().unwrap();
            !d.highlights.line(d.line_numbered(file_index(r, "b.ts"), false, no).unwrap() as usize).is_empty()
        };
        assert!(lit(52) && lit(62));
    });
    // The line that is selected to, and found, is changed itself: both are let go.
    edit(&repo, "b.ts", |i, l| if i == 60 { "other\n".into() } else { l });
    refresh(&review, cx);
    review.read_with(cx, |r, _| assert!(r.text_sel.is_none() && r.current().is_none()));
}

/// What is written in stays where it is, whatever is added over it in view.
#[gpui::test]
fn a_text_being_written_stays_in_place(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    comment_on(&review, cx, "b.ts", Side::New, (60, 60));
    cx.simulate_input("half a sen");
    cx.run_until_parked();
    let composer = |cx: &mut VisualTestContext| cx.debug_bounds("composer").expect("the composer is drawn");
    let was = composer(cx);
    let first = review.read_with(cx, |r, _| r.doc.as_ref().unwrap().rows[r.top_row()].file);
    assert_eq!(first, 0, "a.ts is at the top of the view");
    edit(&repo, "b.ts", |i, l| if i == 59 || i == 21 { format!("{l}let more{i} = 1;\nlet still{i} = 1;\n") } else { l });
    let held = hold("read-comments");
    refresh(&review, cx);
    assert_eq!(composer(cx), was, "before the comments are looked for");
    release(held, cx);
    assert_eq!(composer(cx), was);
    cx.simulate_input("tence");
    review.read_with(cx, |r, cx| assert_eq!(r.comments.drafts[0].input.read(cx).value().to_string(), "half a sentence"));
}

/// The file gone to is still the current one, whichever is in the middle of the view.
#[gpui::test]
fn the_current_file_stays(cx: &mut TestAppContext) {
    let repo = at_work();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    for file in 0..3 {
        review.update(cx, |r, cx| r.go_to_file(file, cx));
        cx.run_until_parked();
        edit(&repo, "c.ts", |i, l| if i == 5 { format!("{l}let more{file} = 1;\n") } else { l });
        refresh(&review, cx);
        review.read_with(cx, |r, _| assert_eq!(r.current_file(), Some(file)));
        cx.simulate_keystrokes("v v");
        review.read_with(cx, |r, _| assert_eq!(r.view(file), View::No));
    }
}

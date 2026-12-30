//! What is new in files since they were marked viewed, on real repositories.

mod common;

use common::{Sandbox, commit_all, git, git_status, write};
use dv_core::carried::Carried;
use dv_core::comments::Store;
use dv_core::doc::{DiffDocument, now_at};
use dv_core::git::{DiffSpec, Repo};
use dv_core::marks::Mark;
use dv_core::model::LineKind;
use dv_core::since_viewed::{Marked, News, keep};
use dv_core::{Layout, RowKind};
use std::path::PathBuf;
use std::sync::Arc;

struct Fixture {
    sandbox: Sandbox,
    path: PathBuf,
    repo: Repo,
}

fn text(changed: &[(usize, &str)]) -> String {
    (1..=60).map(|i| changed.iter().find(|c| c.0 == i).map_or(format!("line {i}\n"), |c| if c.1.is_empty() { String::new() } else { format!("{}\n", c.1) })).collect()
}

impl Fixture {
    /// `main` with `a` and `b`; `feature` is checked out.
    fn new() -> Fixture {
        let sandbox = Sandbox::new();
        let path = sandbox.init("shop");
        for f in ["a", "b"] {
            write(&path, f, text(&[]).as_bytes());
        }
        commit_all(&path, "base", 1_000);
        git(&path, &["checkout", "-q", "-b", "feature"]);
        let repo = Repo::new(&path);
        Fixture { sandbox, path, repo }
    }

    fn put(&self, file: &str, text: &str) {
        write(&self.path, file, text.as_bytes());
    }

    fn store(&self) -> Arc<Store> {
        Arc::new(Store::open(&self.sandbox.join("state"), &self.repo).unwrap())
    }

    fn load(&self, spec: &DiffSpec, marks: &[Mark], alone: bool) -> DiffDocument {
        let marked = Marked { store: self.store(), files: marks.iter().map(|m| (m.clone(), alone)).collect(), known: Vec::new() };
        let (mut doc, _) = DiffDocument::load_since(&self.repo, spec, Some(&marked)).unwrap();
        doc.find_changes(Some(&self.path));
        doc
    }

    /// Marks every file of `doc` viewed.
    fn view(&self, spec: &DiffSpec, doc: &DiffDocument) -> Vec<Mark> {
        let files: Vec<_> = doc.changes.iter().cloned().enumerate().collect();
        let base = git(&self.path, &["merge-base", &spec.base, "HEAD"]);
        keep(&self.store(), &self.repo, &|| Some(base.clone()), &doc.diff, &files)
    }

    /// Commits `viewed` as `a`, marks it viewed, and has the base become `on` under it and it `now`.
    fn viewed_then(&self, old: &str, viewed: &str, on: &str, now: &str) -> DiffDocument {
        let spec = DiffSpec::merge_base("main", "feature");
        for (branch, text) in [("main", old), ("feature", old), ("feature", viewed)] {
            git(&self.path, &["checkout", "-q", branch]);
            if branch == "feature" && text == old {
                git(&self.path, &["reset", "-q", "--hard", "main"]);
            }
            self.put("a", text);
            git(&self.path, &["add", "-A"]);
            git(&self.path, &["commit", "-q", "--allow-empty", "-m", "x"]);
        }
        let marks = self.view(&spec, &self.load(&spec, &[], false));
        git(&self.path, &["checkout", "-q", "main"]);
        self.put("a", on);
        git(&self.path, &["commit", "-q", "--allow-empty", "-am", "on"]);
        git(&self.path, &["checkout", "-q", "feature"]);
        git(&self.path, &["reset", "-q", "--hard", "main"]);
        self.put("a", now);
        git(&self.path, &["commit", "-q", "--allow-empty", "-am", "now"]);
        self.load(&spec, &marks, true)
    }

    /// `main` gets `text` as `file`, and feature is rebased onto it.
    fn rebase(&self, file: &str, text: &str) {
        git(&self.path, &["checkout", "-q", "main"]);
        self.put(file, text);
        commit_all(&self.path, "on main", 2_500);
        git(&self.path, &["checkout", "-q", "feature"]);
        git(&self.path, &["rebase", "-q", "main"]);
    }

    fn at_base(&self, spec: &DiffSpec, path: &str) -> Vec<String> {
        let base = git(&self.path, &["merge-base", &spec.base, "HEAD"]);
        let out = std::process::Command::new("git").current_dir(&self.path).args(["show", &format!("{base}:{path}")]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect()
    }
}

fn spec() -> DiffSpec {
    DiffSpec::working_tree("main", true)
}

fn file(doc: &DiffDocument, path: &str) -> usize {
    doc.diff.files.iter().position(|f| f.path() == path).unwrap()
}

/// The changed lines of `path`: sign, number on the old side of a removed one, or the new one, and text.
fn changed(doc: &DiffDocument, path: &str) -> Vec<String> {
    let lines = doc.diff.files[file(doc, path)].line_range().map(|l| &doc.diff.lines[l as usize]);
    lines
        .filter_map(|l| match l.kind {
            LineKind::Added => Some(format!("+{} {}", l.new_no, doc.diff.line_text(l))),
            LineKind::Removed => Some(format!("-{} {}", l.old_no, doc.diff.line_text(l))),
            _ => None,
        })
        .collect()
}

fn news(doc: &DiffDocument, path: &str) -> Option<News> {
    doc.news.get(&file(doc, path)).map(|n| n.news)
}

#[test]
fn only_what_is_new_is_shown_of_a_file_viewed() {
    for committed in [false, true] {
        let f = Fixture::new();
        let spec = if committed { DiffSpec::merge_base("main", "feature") } else { spec() };
        let put = |file: &str, changes: &[(usize, &str)]| {
            f.put(file, &text(changes));
            if committed {
                commit_all(&f.path, "more", 3_000);
            }
        };
        put("a", &[(10, "first"), (40, "second")]);
        put("b", &[(5, "b")]);
        let doc = f.load(&spec, &[], false);
        let marks = f.view(&spec, &doc);
        assert_eq!(marks.len(), 2);
        assert!(f.load(&spec, &marks, true).news.is_empty(), "as they were marked");
        // One edited, one taken back, one more, one gone.
        put("a", &[(10, "first, better"), (50, "third"), (55, "")]);
        let whole = f.load(&spec, &marks, false);
        assert_eq!(changed(&whole, "a"), ["-10 line 10", "+10 first, better", "-50 line 50", "+50 third", "-55 line 55"]);
        assert_eq!((news(&whole, "a"), news(&whole, "b")), (Some(News::Something { additions: 3, deletions: 4 }), None));
        let doc = f.load(&spec, &marks, true);
        // What was viewed and is gone has no number: it isn't on the old side.
        assert_eq!(changed(&doc, "a"), ["-0 first", "+10 first, better", "-0 second", "+40 line 40", "-50 line 50", "+50 third", "-55 line 55"]);
        assert_eq!(changed(&doc, "b"), ["-5 line 5", "+5 b"]);
        assert_eq!(doc.changes, whole.changes, "marked again, it is with all of its change");
        let a = &doc.diff.files[file(&doc, "a")];
        assert_eq!(((a.additions, a.deletions), a.counts()), ((3, 4), (2, 3)));
        assert_eq!((doc.diff.additions(), doc.diff.deletions()), (whole.diff.additions(), whole.diff.deletions()));
        assert!(!doc.same_patch(&whole));
        // Marked from there, all of it is viewed.
        let marks = f.view(&spec, &doc);
        assert!(f.load(&spec, &marks, true).news.is_empty());
    }
}

#[test]
fn what_the_base_changed_isnt_new() {
    let f = Fixture::new();
    let spec = DiffSpec::merge_base("main", "feature");
    f.put("a", &text(&[(10, "mine")]));
    f.put("b", &text(&[(10, "mine")]));
    commit_all(&f.path, "mine", 2_000);
    let doc = f.load(&spec, &[], false);
    let marks = f.view(&spec, &doc);
    // Next to the lines viewed: their change reads otherwise.
    f.rebase("a", &format!("top\n{}", text(&[(12, "the base's")])));
    let doc = f.load(&spec, &marks, true);
    assert_ne!(doc.changes[file(&doc, "a")], marks[0].change);
    assert_eq!((news(&doc, "a"), news(&doc, "b")), (Some(News::Nothing), None));
    assert_eq!(changed(&doc, "a"), ["-11 line 10", "+11 mine"], "all of its change");
    // Then something is.
    let now = std::fs::read_to_string(f.path.join("a")).unwrap();
    f.put("a", &now.replace("line 30\n", "new\n"));
    commit_all(&f.path, "new", 4_000);
    let doc = f.load(&spec, &marks, true);
    assert_eq!(news(&doc, "a"), Some(News::Something { additions: 1, deletions: 1 }));
    assert_eq!(changed(&doc, "a"), ["-31 line 30", "+31 new"]);
}

/// A line of the old side keeps the number it has there, or none; whatever is revealed too.
#[test]
fn old_lines_have_their_numbers_on_the_old_side() {
    let f = Fixture::new();
    f.put("a", &text(&[(5, "five\nfive and a half"), (20, ""), (30, "thirty")]));
    let doc = f.load(&spec(), &[], false);
    let marks = f.view(&spec(), &doc);
    f.put("a", &text(&[(5, "five\nfive and a half"), (20, ""), (30, "thirty"), (45, "new"), (46, "")]));
    let mut doc = f.load(&spec(), &marks, true);
    let a = file(&doc, "a");
    let base = f.at_base(&spec(), "a");
    let header = |doc: &DiffDocument| doc.rows.iter().filter(|r| r.kind == RowKind::HunkHeader).map(|r| doc.hunk_label(r)).collect::<Vec<_>>();
    assert_eq!(header(&doc), ["@@ -42,8 +42,7 @@"]);
    let now = std::fs::read_to_string(f.path.join("a")).unwrap();
    doc.reveal_context(a, 0, &now, Some(15));
    assert_eq!(header(&doc), ["@@ -27,23 +27,22 @@"]);
    doc.reveal_context(a, 0, &now, None);
    doc.reveal_context(a, 1, &now, None);
    let lines: Vec<_> = doc.lines_of(a).map(|l| doc.diff.lines[l as usize].clone()).collect();
    assert_eq!(lines.iter().filter(|l| l.new_no > 0).count(), 60 - 1);
    for l in &lines {
        let text = doc.diff.line_text(l);
        match l.old_no {
            0 => assert!(["five", "five and a half", "thirty", "new"].contains(&text), "{text}"),
            no => assert_eq!(base[no as usize - 1], text),
        }
    }
    for (no, there) in [(45, "line 45"), (44, "line 44"), (1, "line 1"), (60, "line 60")] {
        let l = doc.line_numbered(a, true, no).unwrap();
        assert_eq!(doc.diff.line_text(&doc.diff.lines[l as usize]), there);
    }
    // Replaced or taken out before it was viewed: no line of this.
    assert_eq!([5, 20, 30, 0].map(|no| doc.line_numbered(a, true, no)), [None; 4]);
    assert_eq!([1, 21, 44, 45, 46, 47, 60].map(|no| now_at(&doc.diff, a, no)), [1, 21, 44, 45, 45, 46, 59]);
}

#[test]
fn a_new_file_has_its_unchanged_lines_around_whats_new() {
    let f = Fixture::new();
    // One git doesn't know yet.
    f.put("new", &text(&[]));
    let doc = f.load(&spec(), &[], false);
    let marks = f.view(&spec(), &doc);
    f.put("new", &text(&[(30, "changed")]));
    let mut doc = f.load(&spec(), &marks, true);
    let new = file(&doc, "new");
    assert_eq!(changed(&doc, "new"), ["-0 line 30", "+30 changed"]);
    assert_eq!(doc.hidden_lines(new, 0, None), Some(1..=26));
    assert_eq!(doc.hidden_lines(new, 1, Some(60)), Some(34..=60));
    doc.set_layout(Layout::Split);
    assert!(doc.split_file(new));
    let row = doc.rows.iter().find(|r| r.kind == RowKind::HunkHeader).unwrap();
    assert_eq!(doc.hunk_label(row), "@@ -0,0 +27,7 @@");
}

/// More than its lines changed, or it isn't known what they were: it is only said to have changed.
#[test]
fn what_cant_be_shown_alone_isnt() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    f.put("a", &text(&[(10, "mine")]));
    f.put("b", &text(&[(10, "mine")]));
    let mut bytes = vec![0u8, 1, 2];
    write(&f.path, "image", &bytes);
    let doc = f.load(&spec(), &[], false);
    let mut marks = f.view(&spec(), &doc);
    assert_eq!(marks.iter().map(|m| m.new.as_deref().unwrap()).collect::<Vec<_>>(), ["a", "b"], "nothing is kept of a binary file");
    std::fs::set_permissions(f.path.join("a"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bytes.push(3);
    write(&f.path, "image", &bytes);
    f.put("b", &text(&[(10, "mine"), (30, "more")]));
    marks[1].sides = None;
    let doc = f.load(&spec(), &marks, true);
    assert_eq!((news(&doc, "a"), news(&doc, "b"), news(&doc, "image")), (Some(News::Unknown), Some(News::Unknown), None));
    assert_eq!(changed(&doc, "b").len(), 4, "all of it");
    // The copy is gone, or not whole.
    f.put("a", &text(&[(10, "mine"), (30, "more")]));
    std::fs::set_permissions(f.path.join("a"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(news(&f.load(&spec(), &marks, true), "a"), Some(News::Something { additions: 1, deletions: 1 }));
    let copies = std::fs::read_dir(f.sandbox.join("state/comments")).unwrap().map(|e| e.unwrap().path().join("viewed")).find(|p| p.is_dir()).unwrap();
    std::fs::write(copies.join(&marks[0].sides.as_ref().unwrap().was), "line 1\n").unwrap();
    assert_eq!(news(&f.load(&spec(), &marks, true), "a"), Some(News::Unknown));
    f.store().keep_only_viewed(&Default::default());
    assert_eq!(std::fs::read_dir(copies).unwrap().count(), 0);
}

/// What git shows is what is compared, whatever is on disk: other line ends, a conversion.
#[test]
fn files_git_converts_are_as_their_diff_shows_them() {
    let f = Fixture::new();
    git(&f.path, &["config", "core.autocrlf", "true"]);
    git(&f.path, &["config", "diff.up.textconv", "tr a-z A-Z <"]);
    write(&f.path, ".git/info/attributes", b"b diff=up\n");
    let crlf = |changes: &[(usize, &str)]| text(changes).replace('\n', "\r\n");
    f.put("a", &crlf(&[(10, "mine")]));
    f.put("b", &crlf(&[(10, "mine")]));
    let doc = f.load(&spec(), &[], false);
    let marks = f.view(&spec(), &doc);
    assert_eq!(marks.len(), 2);
    f.put("a", &crlf(&[(10, "mine"), (30, "more")]));
    f.put("b", &crlf(&[(10, "mine"), (30, "more")]));
    let doc = f.load(&spec(), &marks, true);
    assert_eq!(changed(&doc, "a"), ["-30 line 30", "+30 more"]);
    assert_eq!(changed(&doc, "b"), ["-30 LINE 30", "+30 MORE"]);
}

#[test]
fn a_renamed_file_is_followed_from_its_old_name() {
    let f = Fixture::new();
    let spec = DiffSpec::merge_base("main", "feature");
    git(&f.path, &["mv", "a", "moved"]);
    commit_all(&f.path, "move", 2_000);
    let doc = f.load(&spec, &[], false);
    let marks = f.view(&spec, &doc);
    f.put("moved", &text(&[(10, "mine")]));
    commit_all(&f.path, "edit", 3_000);
    let doc = f.load(&spec, &marks, true);
    assert_eq!(changed(&doc, "moved"), ["-10 line 10", "+10 mine"]);
    // And back: only its name is another again.
    let marks = f.view(&spec, &doc);
    f.put("moved", &text(&[]));
    commit_all(&f.path, "undo", 4_000);
    assert_eq!(changed(&f.load(&spec, &marks, true), "moved"), ["-0 mine", "+10 line 10"]);
}

/// Edits nobody chose: the part goes from what was viewed to what there is, and its old lines are
/// where they say.
#[test]
fn whatever_is_edited_the_part_is_whats_new() {
    let mut seed = 7u64;
    let mut some = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let f = Fixture::new();
    for round in 0..25 {
        let mut edit = |t: &str| {
            let mut lines: Vec<String> = t.lines().map(str::to_owned).collect();
            for _ in 0..1 + some(5) {
                let at = some(lines.len());
                match some(3) {
                    0 => drop(lines.remove(at)),
                    1 => lines.insert(at, format!("new {}", some(9))),
                    _ => lines[at] = format!("edited {}", some(9)),
                }
            }
            lines.join("\n") + if some(4) == 0 { "" } else { "\n" }
        };
        let viewed = edit(&text(&[]));
        let now = edit(&viewed);
        f.put("a", &viewed);
        let doc = f.load(&spec(), &[], false);
        let marks = f.view(&spec(), &doc);
        f.put("a", &now);
        let doc = f.load(&spec(), &marks, true);
        let Some(a) = doc.diff.files.iter().position(|f| f.path() == "a") else { continue };
        if now == viewed {
            continue;
        }
        let part = doc.diff.files[a].since_viewed.as_ref().unwrap_or_else(|| panic!("round {round}"));
        assert_eq!((&*part.was, &*part.now), (&*viewed, &*now), "round {round}");
        assert_eq!(dv_core::since_viewed::new_side(&doc.diff, &doc.diff.files[a], &viewed).as_deref(), Some(&*now), "round {round}");
        let mut last = 0;
        for l in doc.lines_of(a).map(|l| &doc.diff.lines[l as usize]).filter(|l| l.old_no > 0) {
            assert_eq!(doc.diff.line_text(l), format!("line {}", l.old_no), "round {round}");
            assert!(l.old_no > last, "round {round}");
            last = l.old_no;
        }
    }
}

/// The numbers and the text of the lines of `path`.
fn numbered(doc: &DiffDocument, path: &str) -> Vec<String> {
    let lines = doc.lines_of(file(doc, path)).map(|l| &doc.diff.lines[l as usize]);
    lines.map(|l| format!("{} {} {}", l.old_no, l.new_no, doc.diff.line_text(l))).collect()
}

/// Files of git's own settings and conversions: what is new is of what the diff shows, whatever they
/// would make of it once more.
#[test]
fn whats_new_isnt_converted_again() {
    for (attributes, config) in [("* text=auto\n", &[][..]), ("", &["core.autocrlf", "input"]), ("* filter=crypt\n", &["filter.crypt.clean", "tr a-y b-z"])] {
        let f = Fixture::new();
        write(&f.path, ".git/info/attributes", attributes.as_bytes());
        if let [name, value] = config {
            git(&f.path, &["config", name, value]);
        }
        let filtered = attributes.contains("filter");
        let lines = |end: &str| (1..=5).map(|i| format!("{i}{end}")).collect::<String>();
        f.put("new", &lines("\r\n"));
        let marks = f.view(&spec(), &f.load(&spec(), &[], false));
        git(&f.path, &["add", "new"]);
        git(&f.path, &["commit", "-q", "-m", "as git has it"]);
        if filtered {
            f.put("new", &lines("\r\n").replace('3', "abc"));
        }
        let doc = f.load(&spec(), &marks, true);
        let whole = f.load(&spec(), &marks, false);
        let new = &doc.diff.files[file(&doc, "new")];
        assert!(new.since_viewed.is_some() && !new.hunks.is_empty(), "{attributes}{config:?}: {:?}", doc.news);
        let shown = |doc: &DiffDocument| changed(doc, "new").into_iter().filter(|l| l.starts_with('+')).collect::<Vec<_>>();
        assert!(shown(&doc).iter().all(|l| shown(&whole).contains(l)), "{attributes}{config:?}: {:?}", shown(&doc));
    }
}

/// A conversion that leaves most lines as they are.
#[test]
fn what_a_conversion_hides_stays_hidden() {
    let f = Fixture::new();
    git(&f.path, &["config", "diff.mask.textconv", "sed s/token=.*/token=xxx/ <"]);
    git(&f.path, &["config", "diff.short.textconv", "grep -v output <"]);
    write(&f.path, ".git/info/attributes", b"a diff=mask\nb diff=short\n");
    let base: &[(usize, &str)] = &[(1, "token=abc"), (2, "token=def"), (30, "output 1"), (31, "output 2")];
    git(&f.path, &["checkout", "-q", "main"]);
    for name in ["a", "b"] {
        f.put(name, &text(base));
    }
    commit_all(&f.path, "tokens", 1_500);
    git(&f.path, &["checkout", "-q", "feature"]);
    git(&f.path, &["rebase", "-q", "main"]);
    let put = |more: &[(usize, &str)]| ["a", "b"].map(|name| f.put(name, &text(&[base, more].concat())));
    put(&[(10, "mine")]);
    let marks = f.view(&spec(), &f.load(&spec(), &[], false));
    put(&[(4, "new"), (10, "mine"), (45, "more")]);
    let doc = f.load(&spec(), &marks, true);
    assert_eq!(changed(&doc, "a"), ["-4 line 4", "+4 new", "-45 line 45", "+45 more"]);
    assert_eq!(changed(&doc, "b"), ["-4 line 4", "+4 new", "-43 line 45", "+43 more"]);
    let since = |path: &str| doc.diff.files[file(&doc, path)].since_viewed.clone().unwrap();
    assert!(!since("a").was.contains("abc") && !since("b").was.contains("output"));
}

/// What the base changed next to the lines viewed isn't new, also where git asked what to do.
#[test]
fn what_the_base_changed_beside_it_isnt_new() {
    let f = Fixture::new();
    let old = "a\nb\nc\nd\n";
    for (viewed, on, now) in [
        // Both added at one place, in either order.
        ("a\nmine\nb\nc\nd\n", "a\nbase\nb\nc\nd\n", "a\nbase\nmine\nb\nc\nd\n"),
        ("a\nmine\nb\nc\nd\n", "a\nbase\nb\nc\nd\n", "a\nmine\nbase\nb\nc\nd\n"),
        // Lines next to each other.
        ("a\nmine\nc\nd\n", "a\nb\nbase\nd\n", "a\nmine\nbase\nd\n"),
        ("a\nb\nmine\nd\n", "a\nbase\nc\nd\n", "a\nbase\nmine\nd\n"),
        ("mine\na\nb\nc\nd\n", "b\nc\nd\n", "mine\nb\nc\nd\n"),
        // The same by both, and more.
        ("a\nboth\nc\nd\n", "a\nboth\nc\nd!\n", "a\nboth\nc\nd!\n"),
        // The end of the last line.
        ("a\nb\nc\nd", "A\nb\nc\nd\n", "A\nb\nc\nd"),
    ] {
        let doc = f.viewed_then(old, viewed, on, now);
        // One that is as the base by now isn't in the diff.
        if doc.diff.files.iter().any(|f| f.path() == "a") {
            assert!(!matches!(news(&doc, "a"), Some(News::Something { .. })), "{viewed:?} on {on:?}: {:?}", changed(&doc, "a"));
        }
    }
    // How lines both changed are now is.
    let doc = f.viewed_then(old, "a\nmine\nc\nd\n", "a\nbase\nc\nd\n", "a\nmine and base\nc\nd\n");
    assert_eq!(changed(&doc, "a"), ["-0 mine", "+2 mine and base"]);
    // And a line edited where both added some.
    let doc = f.viewed_then(old, "a\nmine\nb\nc\nd\n", "a\nbase\nb\nc\nd\n", "a\nbase\nmine, better\nb\nc\nd\n");
    assert_eq!(changed(&doc, "a"), ["-0 mine", "+3 mine, better"]);
}

/// Lines that read alike: each has the number that the diff gives it.
#[test]
fn lines_that_read_alike_have_the_numbers_of_the_diff() {
    let f = Fixture::new();
    let tests = |of: &[(&str, &str)]| of.iter().map(|(n, body)| format!("#[test]\nfn {n}() {{\n    {body}\n}}\n\n")).collect::<String>();
    let old = tests(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let viewed = tests(&[("a", "1"), ("x", "9"), ("b", "2"), ("c", "3!")]);
    for now in [tests(&[("a", "1"), ("x", "9"), ("b", "2!"), ("c", "3!")]), tests(&[("a", "1"), ("b", "2"), ("c", "3!")]), tests(&[("x", "9"), ("b", "2"), ("c", "3")])] {
        let doc = f.viewed_then(&old, &viewed, &old, &now);
        let whole = DiffDocument::load(&f.repo, &DiffSpec { context: 100, ..DiffSpec::merge_base("main", "feature") }).unwrap().0;
        let (part, all) = (numbered(&doc, "a"), numbered(&whole, "a"));
        // One that is new since doesn't say whether the base has it; nor one gone whether it did, if
        // the diff has others in its place.
        let kinds = doc.lines_of(0).map(|l| doc.diff.lines[l as usize].kind);
        for (l, _) in part.iter().zip(kinds).filter(|(l, k)| *k != LineKind::Added && !l.starts_with("0 0 ")) {
            assert!(all.contains(l), "{l:?} isn't in {all:#?}\n{part:#?}");
        }
    }
}

/// However large the file is and much of it was changed.
#[test]
fn a_large_file_has_all_its_numbers() {
    let f = Fixture::new();
    let lock = |own: bool, more: &str| {
        let entry = |i: usize| {
            let v = if own && i.is_multiple_of(2) { "2" } else { "1" };
            format!("\"pkg-{i}\": {{\n  \"version\": \"{v}.{i}\",\n  \"resolved\": \"x/{i}/{v}\",\n  \"dev\": true,\n  \"license\": \"MIT\"\n}},\n")
        };
        (0..8_000).map(entry).collect::<String>().replace("\"x/7001/1\"", more)
    };
    let old = lock(false, "\"x/7001/1\"");
    let doc = f.viewed_then(&old, &lock(true, "\"x/7001/1\""), &old, &lock(true, "\"new\""));
    let at = 7_001 * 6 + 3;
    assert_eq!(changed(&doc, "a"), [format!("-{at}   \"resolved\": \"x/7001/1\","), format!("+{at}   \"resolved\": \"new\",")]);
    assert_eq!(numbered(&doc, "a").iter().filter(|l| l.starts_with("0 ")).count(), 1, "the new line");
}

/// Read again as only the code away from its hunks changed, it is another.
#[test]
fn a_change_around_the_part_is_one() {
    let f = Fixture::new();
    let spec = DiffSpec::merge_base("main", "feature");
    let put = |changes: &[(usize, &str)]| {
        f.put("a", &text(changes));
        commit_all(&f.path, "mine", 2_000);
    };
    put(&[(10, "mine")]);
    let marks = f.view(&spec, &f.load(&spec, &[], false));
    put(&[(10, "mine"), (20, "new")]);
    let then = f.load(&spec, &marks, true);
    assert!(Carried::between(&then.diff, &f.load(&spec, &marks, true).diff).all_same());
    f.rebase("a", &text(&[(50, "the base's")]));
    let now = f.load(&spec, &marks, true);
    assert_eq!(then.changes, now.changes);
    assert!(now.diff.files[0].since_viewed.as_ref().unwrap().now.contains("the base's"));
    assert!(!Carried::between(&then.diff, &now.diff).all_same());
}

/// From all of a file's change to only what is new, or back, a line is the one of its number, not
/// another that reads the same.
#[test]
fn lines_are_carried_between_the_whole_and_the_part_by_their_numbers() {
    let f = Fixture::new();
    let fns = |changed: &[usize]| (0..20).map(|i| format!("fn f{i}() {{\n    if ready() {{\n        return {};\n    }}\n}}\n", if changed.contains(&i) { "Some(1)" } else { "None" })).collect::<String>();
    f.put("b", &fns(&[]));
    f.put("a", &fns(&[]));
    git(&f.path, &["checkout", "-q", "main"]);
    commit_all(&f.path, "fns", 1_500);
    git(&f.path, &["checkout", "-q", "feature"]);
    git(&f.path, &["rebase", "-q", "main"]);
    f.put("a", &fns(&[3, 8]));
    let marks = f.view(&spec(), &f.load(&spec(), &[], false));
    f.put("a", &fns(&[3, 15]));
    let (whole, part) = (f.load(&spec(), &marks, false), f.load(&spec(), &marks, true));
    for (then, now) in [(&whole, &part), (&part, &whole)] {
        let carried = Carried::between(&then.diff, &now.diff);
        let mut found = 0;
        for l in then.diff.files[0].line_range() {
            let was = &then.diff.lines[l as usize];
            if let Some(is) = carried.line(l).map(|l| &now.diff.lines[l as usize]) {
                assert_eq!((is.new_no, now.diff.line_text(is)), (was.new_no, then.diff.line_text(was)));
                found += 1;
            }
        }
        assert!(found >= 7, "those around line 78: {found}");
        for no in [10, 19, 78, 90] {
            assert_eq!(carried.number(&then.diff, &now.diff, 0, false, no), Some(no));
        }
    }
}

/// A copy cut short (the computer went down) is made again.
#[test]
fn a_broken_copy_is_made_again() {
    let f = Fixture::new();
    f.put("a", &text(&[(10, "mine")]));
    let doc = f.load(&spec(), &[], false);
    let marks = f.view(&spec(), &doc);
    let copies = std::fs::read_dir(f.sandbox.join("state/comments")).unwrap().map(|e| e.unwrap().path().join("viewed")).find(|p| p.is_dir()).unwrap();
    std::fs::write(copies.join(&marks[0].sides.as_ref().unwrap().was), "").unwrap();
    assert_eq!(f.view(&spec(), &doc), marks);
    f.put("a", &text(&[(10, "mine"), (30, "more")]));
    assert_eq!(changed(&f.load(&spec(), &marks, true), "a"), ["-30 line 30", "+30 more"]);
}

/// Moved after it was viewed, it is still the file that was: its name is new at least.
#[test]
fn a_file_renamed_since_it_was_viewed_is_the_same() {
    let f = Fixture::new();
    f.put("a", &text(&[(10, "mine")]));
    commit_all(&f.path, "mine", 2_000);
    let spec = DiffSpec::merge_base("main", "feature");
    let marks = f.view(&spec, &f.load(&spec, &[], false));
    git(&f.path, &["mv", "a", "z"]);
    commit_all(&f.path, "move", 3_000);
    let doc = f.load(&spec, &marks, true);
    assert_eq!((news(&doc, "z"), changed(&doc, "z").len()), (Some(News::Unknown), 2), "nothing in it is new");
    f.put("z", &text(&[(10, "mine"), (30, "more")]));
    commit_all(&f.path, "edit", 4_000);
    assert_eq!(changed(&f.load(&spec, &marks, true), "z"), ["-30 line 30", "+30 more"]);
}

/// What was found out isn't asked again while nothing it depends on changes.
#[test]
fn whats_known_isnt_looked_for_again() {
    let f = Fixture::new();
    let spec = DiffSpec::merge_base("main", "feature");
    for name in ["a", "b"] {
        f.put(name, &text(&[(10, "mine")]));
    }
    commit_all(&f.path, "mine", 2_000);
    let marks = f.view(&spec, &f.load(&spec, &[], false));
    f.rebase("a", &text(&[(12, "the base's")]));
    f.put("b", &text(&[(10, "mine"), (30, "more")]));
    commit_all(&f.path, "more", 4_000);
    let first = f.load(&spec, &marks, false);
    assert_eq!((news(&first, "a"), news(&first, "b")), (Some(News::Nothing), Some(News::Something { additions: 1, deletions: 1 })));
    // The copies aren't there to ask any more.
    f.store().keep_only_viewed(&Default::default());
    let again = |known: Vec<_>| {
        let marked = Marked { store: f.store(), files: marks.iter().map(|m| (m.clone(), false)).collect(), known };
        DiffDocument::load_since(&f.repo, &spec, Some(&marked)).unwrap().0.news
    };
    assert_eq!(again(first.news.values().cloned().collect()), first.news);
    assert!(again(Vec::new()).values().all(|n| n.news == News::Unknown));
    f.put("b", &text(&[(10, "mine"), (31, "more")]));
    commit_all(&f.path, "other", 5_000);
    let news = again(first.news.values().cloned().collect());
    assert_eq!(news[&0].news, News::Nothing);
    assert_eq!(news[&1].news, News::Unknown, "that one is another");
}

/// Code that repeats itself, and a base that goes on: a rebase without a conflict leaves nothing new.
#[test]
fn a_clean_rebase_brings_nothing_new() {
    let mut seed = 11u64;
    let mut some = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let f = Fixture::new();
    f.sandbox.init("texts");
    let mut clean = 0;
    for round in 0..rounds(12) {
        let mut code = Vec::new();
        for i in 0..3 + some(4) {
            code.push(format!("int f{i}(int x)"));
            code.push("{".into());
            for _ in 0..1 + some(4) {
                code.extend([&["    if (x) {", "        return 0;", "    }"][..], &["    x++;"], &["    call(x);"], &["    for (;;) {", "        x++;", "    }"], &[""]][some(5)].iter().map(|l| l.to_string()));
            }
            code.extend(["    return x;", "}", ""].map(str::to_owned));
        }
        let mut edit = |n: usize| {
            let mut l = code.clone();
            for _ in 0..n {
                let at = some(l.len());
                match some(10) {
                    0..4 => drop(l.drain(at..(at + 1 + some(4)).min(l.len()))),
                    4..7 => l.insert(at, ["    x++;", "        return 0;", "    }", ""][some(4)].to_owned()),
                    _ => l[at] = ["    x--;", "    call(y);", "    }"][some(3)].to_owned(),
                }
            }
            l
        };
        let (viewed, on) = (edit(3), edit(2));
        let text = |l: &[String]| l.iter().map(|l| format!("{l}\n")).collect::<String>();
        // As a rebase merges them: `on` and `viewed`, both made from the code there was.
        let texts = f.sandbox.join("texts");
        let commit = |of: &[String], from: &str| {
            write(&texts, "a", text(of).as_bytes());
            let tree = git(&texts, &["add", "a"]) + &git(&texts, &["write-tree"]);
            let parent = if from.is_empty() { vec![] } else { vec!["-p", from] };
            git(&texts, &[&["commit-tree", "-m", "a", &tree][..], &parent].concat())
        };
        let old = commit(&code, "");
        let (on_it, viewed_it) = (commit(&on, &old), commit(&viewed, &old));
        let merged = std::process::Command::new("git").arg("-C").arg(&texts).args(["merge-tree", "--write-tree", &on_it, &viewed_it]).output().unwrap();
        if !merged.status.success() {
            continue;
        }
        let file = format!("{}:a", String::from_utf8(merged.stdout).unwrap().trim());
        let now = String::from_utf8(git_status(&texts, &["cat-file", "-p", &file], &[0])).unwrap();
        clean += 1;
        let doc = f.viewed_then(&text(&code), &text(&viewed), &text(&on), &now);
        if let Some(a) = doc.diff.files.iter().position(|f| f.path() == "a") {
            let new = doc.news.get(&a).map(|n| n.news);
            assert!(matches!(new, None | Some(News::Nothing)), "round {round}: {:?}\n{}", changed(&doc, "a"), text(&code));
        }
    }
    assert!(clean > 3, "{clean}");
}

/// Code that repeats itself, edited on both sides: the part is what is between what was viewed and what
/// there is, and its lines have the numbers of the whole diff.
#[test]
fn whatever_the_base_does_the_numbers_are_those_of_the_diff() {
    let mut seed = 23u64;
    let mut some = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let f = Fixture::new();
    let mut numbers = 0;
    for round in 0..rounds(12) {
        let old: Vec<&str> = (0..40).map(|_| ["{", "}", "", "x++;", "return;"][some(5)]).collect();
        let mut edit = |lines: &[&'static str], n: usize| {
            let mut l = lines.to_vec();
            for _ in 0..n {
                let at = some(l.len());
                match some(3) {
                    0 => drop(l.drain(at..(at + 1 + some(3)).min(l.len()))),
                    1 => l.insert(at, ["{", "}", "", "x++;", "y();"][some(5)]),
                    _ => l[at] = ["x--;", "}", "z();"][some(3)],
                }
                l.push("the end");
            }
            l
        };
        let (viewed, on) = (edit(&old, 3), edit(&old, 2));
        let now = edit(&on, 4);
        let text = |l: &[&str]| l.iter().map(|l| format!("{l}\n")).collect::<String>();
        let doc = f.viewed_then(&text(&old), &text(&viewed), &text(&on), &text(&now));
        let Some(part) = doc.diff.files.first().and_then(|f| f.since_viewed.as_ref()) else { continue };
        assert_eq!(dv_core::since_viewed::new_side(&doc.diff, &doc.diff.files[0], &part.was).as_deref(), Some(&*text(&now)), "round {round}");
        let whole = DiffDocument::load(&f.repo, &DiffSpec { context: 1_000, ..DiffSpec::merge_base("main", "feature") }).unwrap().0;
        let all: Vec<_> = whole.diff.lines.iter().map(|l| (l.old_no, l.new_no, whole.diff.line_text(l))).collect();
        let mut last = 0;
        for l in doc.lines_of(0).map(|l| &doc.diff.lines[l as usize]) {
            let is = (l.old_no, l.new_no, doc.diff.line_text(l));
            match l.kind {
                // None if it is one that the diff adds.
                LineKind::Context => assert!(all.contains(&is), "round {round}: {is:?}"),
                LineKind::Removed if l.old_no > 0 => assert!(all.contains(&is), "round {round}: {is:?}"),
                _ => continue,
            }
            if l.old_no > 0 {
                assert!(l.old_no > last, "round {round}: {is:?}");
                (last, numbers) = (l.old_no, numbers + 1);
            }
        }
    }
    assert!(numbers > 50, "{numbers}");
}

/// How many rounds of made-up edits: more on demand.
fn rounds(n: usize) -> usize {
    std::env::var("DV_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(n)
}

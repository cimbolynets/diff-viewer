//! What a reader has before them in a tab, and what holds of every tab, whatever was done in it.

use super::*;
use crate::comments::CardId;
use crate::commits_view::{CommitsState, Selection};
use std::collections::{BTreeMap, HashSet};

/// Everything is known by what it is (a path, a line's text), not by its place in the diff: read
/// again, or gone back to, it is equal if nothing was lost and nothing is another diff's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Reading {
    /// All of the changes, or which part of them.
    pub of: String,
    /// What each row on screen says, and where it is.
    pub rows: Vec<(String, i32)>,
    pub file: Option<String>,
    pub selected: Option<String>,
    /// How far each file's lines are scrolled sideways.
    pub sideways: BTreeMap<String, i32>,
    pub folded: Vec<String>,
    /// The generated files whose lines are shown.
    pub opened: Vec<String>,
    /// The lines shown around the hunks.
    pub around: BTreeMap<String, Vec<(u32, u32)>>,
    pub viewed: Vec<String>,
    /// The files shown as they read.
    pub previews: Vec<String>,
    /// The rows of the tree in view, and where they are.
    pub tree: Vec<(String, i32)>,
    /// The cards in the diff, each with the file and the line it is on.
    pub cards: Vec<(CardId, String, u32)>,
    /// The cards after the diff.
    pub end: Vec<CardId>,
    /// How many matches the search has, and the current one's line.
    pub found: (usize, Option<String>),
    /// The same of the find bar, and its file.
    pub finding: Option<(String, usize, Option<String>)>,
}

/// What `sel` is: a commit by its subject.
pub(super) fn part(r: &Review, sel: &Selection) -> String {
    match sel {
        Selection::Commit(sha) => format!("commit {}", r.subject_of(sha).unwrap_or("of no list".into())),
        sel => format!("{sel:?}"),
    }
}

/// What each row on screen says, and where it is.
pub(super) fn rows(r: &Review) -> Vec<(String, i32)> {
    let (doc, y) = (r.shown.doc.as_ref().unwrap(), r.scroll_y());
    let rows = r.shown.layout.visible(y, r.viewport_height(), 0).filter(|&row| r.shown.layout.height(row) > 0.);
    rows.map(|row| (path_of(r, doc.rows[row].file as usize) + ": " + doc.row_text(&doc.rows[row]), (r.shown.layout.top(row) - y).round() as i32)).collect()
}

fn path_of(r: &Review, file: usize) -> String {
    r.shown.doc.as_ref().unwrap().diff.files[file].path().to_owned()
}

pub(super) fn reading(r: &Review) -> Reading {
    let doc = r.shown.doc.as_ref().unwrap();
    let files = |is: &dyn Fn(usize) -> bool| (0..doc.diff.files.len()).filter(|&f| is(f)).map(|f| path_of(r, f)).collect::<Vec<_>>();
    let line = |m: dv_core::Match| {
        let l = &doc.diff.lines[m.line as usize];
        format!("{}/{}: {}", l.old_no, l.new_no, doc.diff.line_text(l))
    };
    let on = |row: u32| {
        let (old, new) = crate::comments::numbers(doc, row as usize);
        (path_of(r, doc.rows[row as usize].file as usize), if new > 0 { new } else { old })
    };
    let (scrolled, tree_h) = (-f32::from(r.tree_scroll.offset().y), f32::from(r.tree_scroll.bounds().size.height));
    Reading {
        of: part(r, &r.shown.sel),
        rows: rows(r),
        file: r.current_file().map(|f| path_of(r, f)),
        selected: r.selection_text(),
        sideways: r.shown.scroll_x.iter().map(|(&f, x)| (path_of(r, f), x.round() as i32)).collect(),
        folded: files(&|f| doc.is_folded(f)),
        opened: files(&|f| doc.is_card_open(f)),
        around: (0..doc.diff.files.len()).filter(|&f| doc.has_revealed(f)).map(|f| (path_of(r, f), doc.shown_around(f))).collect(),
        viewed: files(&|f| r.view(f) == dv_core::marks::View::Yes),
        previews: files(&|f| doc.is_read(f)),
        tree: r.shown.tree_layout.visible(scrolled, tree_h, 0).map(|ix| (r.shown.tree_rows[ix].label.to_string(), (r.shown.tree_layout.top(ix) - scrolled).round() as i32)).collect(),
        cards: r.comments.slots.iter().flat_map(|s| s.cards.iter().map(move |&c| (c, s.row))).map(|(c, row)| (c, on(row).0, on(row).1)).collect(),
        end: r.comments.end.clone(),
        found: (r.search.matches.len(), r.current().map(line)),
        finding: r.find.as_ref().map(|f| (path_of(r, f.file), f.result.matches.len(), f.current_match().map(line))),
    }
}

/// What is known of the diff shown is of that diff, and of nothing else: every file, line and row
/// it speaks of is there. With `settled`, nothing is on its way either.
pub(super) fn check(r: &Review, settled: bool) {
    if settled {
        assert_eq!(part(r, &r.selection), part(r, &r.shown.sel), "what was picked is shown");
        assert!(!r.is_reading(), "nothing is being read");
        assert!(r.pending_match.is_none() && r.shown.pending_reveals.is_empty() && r.shown.texts_reading.is_empty(), "nothing is waited for");
    }
    if matches!((&r.shown.sel, &r.commits), (Selection::Commit(_), CommitsState::Ready(_))) {
        assert!(r.is_listed(&r.shown.sel), "the commit shown is listed");
    }
    assert!(r.aside.is_none() || r.shown.sel != Selection::All, "all of the changes are kept once");
    if r.shown.doc.is_some() {
        let source = r.shown.source.as_ref().expect("it is known what a diff was read from");
        assert_eq!((source.file.is_some(), source.spec.is_some()), (r.file.is_some(), r.file.is_none()), "a file's tab shows a file, another one a diff");
        if let Selection::Commit(sha) = &r.shown.sel {
            assert_eq!(source.new.as_deref(), Some(&**sha), "a commit's diff is up to it");
        }
        if r.file.is_none() && matches!(r.state, crate::review::LoadState::Ready) {
            assert_eq!((r.shown.of, &r.shown.asked), (r.generation, &Some((r.cmp, r.explicit.clone()))), "it is of what is asked for");
        }
    }
    let Some(doc) = &r.shown.doc else {
        let of_files = (r.shown.views.len(), r.shown.file_texts.len(), r.shown.texts_reading.len(), r.shown.pending_reveals.len(), r.shown.trailing_done.len(), r.shown.trailing_idle.len(), r.shown.scroll_x.len());
        assert_eq!(of_files, Default::default(), "nothing is known of files that aren't there");
        assert_eq!((r.shown.layout.len(), r.shown.trailing.len(), r.shown.tree_rows.len(), r.shown.tree_layout.len()), (0, 0, 0, 0), "nothing is laid out");
        assert_eq!((r.shown.text_sel, r.shown.selecting, r.search.matches.len(), r.current_match), (None, false, 0, None), "nothing is selected or found");
        assert!(r.find.as_ref().is_none_or(|f| f.result.matches.is_empty() && f.current.is_none()), "nor found in a file");
        assert!(r.comments.slots.is_empty() && r.comments.files.is_empty(), "no comment is on a line");
        return;
    };
    let (files, lines, rows) = (doc.diff.files.len(), doc.diff.lines.len() as u32, doc.rows.len());
    let shown = |f: usize| f < files && doc.is_shown(f);
    assert_eq!(r.shown.layout.len(), rows, "each row has a place");
    assert!(r.shown.trailing.iter().all(|&row| (row as usize) < rows), "strips are under rows");
    assert!(r.shown.views.is_empty() || r.shown.views.len() == files, "each file is marked or not");
    assert!(doc.order.is_empty() || shown(r.shown.view_file), "the file by itself is one shown");
    assert_eq!(r.shown.tree_rows.len(), r.shown.tree_layout.len());
    let mut listed = files_listed(r);
    assert!(listed.iter().all(|&f| shown(f)), "the tree lists files shown");
    listed.dedup();
    assert!(listed.len() <= doc.order.len());
    let keyed: Vec<usize> = r.shown.file_texts.keys().chain(&r.shown.trailing_done).chain(&r.shown.trailing_idle).chain(&r.shown.texts_reading).chain(r.shown.scroll_x.keys()).copied().collect();
    assert!(keyed.iter().all(|&f| f < files), "{keyed:?} are among {files} files");
    if let Some(s) = &r.shown.text_sel {
        assert!((s.anchor.row as usize) < rows && (s.head.row as usize) < rows, "{s:?} is on rows");
        assert!(r.selection_text().is_some());
    }
    let within = |m: &dv_core::Match| m.line < lines && m.end as usize <= doc.diff.line_text(&doc.diff.lines[m.line as usize]).len();
    assert!(r.search.matches.iter().all(within), "matches are on lines");
    assert!(r.current_match.is_none_or(|m| m < r.search.matches.len()));
    if let Some(f) = &r.find {
        assert!(files == 0 || f.file < files, "it finds in a file there is");
        assert!(f.result.matches.iter().all(within) && f.current.is_none_or(|m| m < f.result.matches.len()));
    }
    let c = &r.comments;
    assert!(c.slots.iter().all(|s| (s.row as usize) < rows) && c.first_rows.values().all(|&row| (row as usize) < rows), "cards are under rows");
    assert!(c.files.values().chain(c.open_in.keys()).all(|&f| f < files), "comments are in files");
    let cards: Vec<CardId> = c.slots.iter().flat_map(|s| s.cards.clone()).chain(c.end.clone()).collect();
    assert_eq!(cards.iter().collect::<HashSet<_>>().len(), cards.len(), "each comment has one card");
}

/// The commit listed whose subject is `subject`.
pub(super) fn listed(r: &Review, subject: &str) -> Selection {
    let commit = commit_list(r).list.iter().find(|c| c.subject == subject).unwrap_or_else(|| panic!("no {subject}"));
    Selection::Commit(commit.sha.clone())
}

/// Which commit is shown, by its hash.
pub(super) fn commit_shown(r: &Review) -> Option<String> {
    if let Selection::Commit(sha) = &r.shown.sel { Some(sha.to_string()) } else { None }
}

/// What git says about the repository, by itself.
pub(super) fn ask(repo: &Fixture, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(&repo.path).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

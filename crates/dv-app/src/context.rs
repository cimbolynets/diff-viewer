//! More context around hunks: the lines between hunks and after the last one, read from
//! the reviewed (new) side of each file.

use crate::commits_view::Selection;
use crate::review::Review;
use dv_core::model::{FileDiff, FileStatus};
use dv_core::{DiffDocument, Target};
use gpui::Context;
use std::sync::Arc;

/// Lines one click reveals (⌥-click: all).
pub const STEP: u32 = 20;

pub enum FileText {
    Loading,
    Ready(Arc<str>),
    Failed,
}

/// Whether a file can have unchanged lines outside its hunks.
pub fn has_gaps(f: &FileDiff) -> bool {
    !f.binary && !f.hunks.is_empty() && !matches!(f.status, FileStatus::Added | FileStatus::Deleted)
}

/// Rows a "more lines below" strip sits under: the last line of each file that may hide
/// lines after its last hunk (and isn't known not to), as sorted row indices.
pub fn trailing_rows(doc: &DiffDocument, done: &std::collections::HashSet<usize>) -> Vec<u32> {
    let mut rows: Vec<u32> = doc
        .order
        .iter()
        .map(|&f| f as usize)
        .filter(|&f| has_gaps(&doc.diff.files[f]) && !done.contains(&f))
        .filter_map(|f| {
            let last = crate::diff_pane::file_span(doc, f).end.checked_sub(1)?;
            (doc.rows[last].kind == dv_core::RowKind::Line).then_some(last as u32)
        })
        .collect();
    rows.sort_unstable();
    rows
}

impl Review {
    /// Revision and path of `file`'s new side as the diff shows it; `None` rev: the worktree.
    fn text_source(&self, file: usize) -> Option<(Option<String>, String)> {
        let doc = self.doc.as_ref()?;
        let path = doc.diff.files[file].new_path.clone()?;
        let rev = match self.shown {
            Selection::Commit(i) => match &self.commits {
                crate::commits_view::CommitsState::Ready(c) => Some(c.list[i].sha.clone()),
                _ => return None,
            },
            Selection::Wip => None,
            Selection::All => match self.spec()?.target {
                Target::Rev(t) => Some(t),
                Target::WorkingTree => None,
            },
        };
        Some((rev, path))
    }

    /// Starts reading `file`'s text unless it is read or being read.
    pub fn ensure_text(&mut self, file: usize, cx: &mut Context<Self>) {
        if self.file_texts.contains_key(&file) {
            return;
        }
        let Some((rev, path)) = self.text_source(file) else {
            self.file_texts.insert(file, FileText::Failed);
            return;
        };
        self.file_texts.insert(file, FileText::Loading);
        let serial = self.doc_serial;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { repo.read_file(rev.as_deref(), &path).ok().flatten().map(|b| Arc::<str>::from(String::from_utf8_lossy(&b))) })
                .await;
            this.update(cx, |this, cx| {
                if this.doc_serial == serial {
                    this.text_read(file, read, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn text_read(&mut self, file: usize, text: Option<Arc<str>>, cx: &mut Context<Self>) {
        let Some(text) = text else {
            self.file_texts.insert(file, FileText::Failed);
            self.pending_reveals.retain(|p| p.0 != file);
            return;
        };
        self.file_texts.insert(file, FileText::Ready(text.clone()));
        for (f, gap, count) in std::mem::take(&mut self.pending_reveals) {
            if f == file {
                self.reveal(file, gap, count, &text);
            } else {
                self.pending_reveals.push((f, gap, count));
            }
        }
        self.check_trailing(file, &text);
        cx.notify();
    }

    /// Drops the strip under `file` once nothing is hidden after its last hunk.
    fn check_trailing(&mut self, file: usize, text: &str) {
        let Some(doc) = &self.doc else { return };
        let gap = doc.diff.files[file].hunks.len();
        if doc.hidden_lines(file, gap, Some(text.lines().count() as u32)).is_none() && self.trailing_done.insert(file) {
            self.rows_changed();
        }
    }

    fn reveal(&mut self, file: usize, gap: usize, count: Option<u32>, text: &str) {
        let Some(doc) = self.doc.as_mut() else { return };
        if doc.reveal_context(file, gap, text, count) > 0 {
            self.rows_changed();
        }
    }

    /// Shows up to [`STEP`] more lines of gap `gap` of `file` (all with `all`): gap `h` is
    /// above hunk `h`, gap `hunks.len()` after the last hunk.
    pub fn expand(&mut self, file: usize, gap: usize, all: bool, cx: &mut Context<Self>) {
        let count = (!all).then_some(STEP);
        match self.file_texts.get(&file) {
            Some(FileText::Ready(text)) => {
                let text = text.clone();
                self.reveal(file, gap, count, &text);
                self.check_trailing(file, &text);
            }
            Some(FileText::Failed) => {}
            _ => {
                self.pending_reveals.push((file, gap, count));
                self.ensure_text(file, cx);
            }
        }
        cx.notify();
    }
}

//! More context around hunks: the lines between hunks and after the last one, read from
//! the reviewed (new) side of each file.

use crate::commits_view::Selection;
use crate::review::Review;
use dv_core::model::{FileDiff, FileStatus, LineKind};
use dv_core::DiffDocument;
use gpui::Context;
use std::sync::Arc;

/// Lines one click reveals (⌥-click: all).
pub const STEP: u32 = 20;

pub enum FileText {
    Loading,
    Ready(Arc<str>),
    Failed,
}

/// Whether `text` is the new side `doc` shows for `file`: each line its hunks show there
/// (unchanged and added) is in `text`, at its number.
pub fn fits_diff(doc: &DiffDocument, file: usize, text: &str) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    doc.diff.files[file].line_range().all(|li| {
        let l = &doc.diff.lines[li as usize];
        match l.kind {
            LineKind::Context | LineKind::Added => {
                let want = doc.diff.line_text(l).trim_end_matches('\r');
                (l.new_no as usize).checked_sub(1).and_then(|i| lines.get(i)).is_some_and(|t| t.trim_end_matches('\r') == want)
            }
            _ => true,
        }
    })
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
        .filter(|&f| has_gaps(&doc.diff.files[f]) && !done.contains(&f) && !doc.ends_with_last_hunk(f))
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
            Selection::All => self.new_side.clone()?,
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
        // A file changed since its diff was read: its lines no longer go with the diff's.
        let text = match (text, &self.doc) {
            (Some(t), Some(doc)) if !fits_diff(doc, file, &t) => {
                self.notice = Some(format!("{} changed since the diff was read", doc.diff.files[file].path()).into());
                None
            }
            (t, _) => t,
        };
        let Some(text) = text else {
            self.file_texts.insert(file, FileText::Failed);
            self.pending_reveals.retain(|p| p.0 != file);
            return;
        };
        self.file_texts.insert(file, FileText::Ready(text.clone()));
        for (f, gap, count) in std::mem::take(&mut self.pending_reveals) {
            if f == file {
                self.reveal(file, gap, count, &text, cx);
            } else {
                self.pending_reveals.push((f, gap, count));
            }
        }
        self.check_trailing(file, &text, true);
        cx.notify();
    }

    /// Drops the strip under `file` once nothing is hidden after its last hunk; with
    /// `keep_on_screen`, a strip on screen stays (empty) until it is off screen.
    fn check_trailing(&mut self, file: usize, text: &str, keep_on_screen: bool) {
        let Some(doc) = &self.doc else { return };
        let gap = doc.diff.files[file].hunks.len();
        if doc.hidden_lines(file, gap, Some(text.lines().count() as u32)).is_some() || self.trailing_done.contains(&file) {
            return;
        }
        if keep_on_screen && self.trailing_on_screen(file) {
            self.trailing_idle.insert(file);
            return;
        }
        self.trailing_idle.remove(&file);
        self.trailing_done.insert(file);
        self.heights_changed();
    }

    /// Whether the row holding `file`'s strip is (partly) on screen.
    fn trailing_on_screen(&self, file: usize) -> bool {
        let Some(doc) = &self.doc else { return false };
        let Some(row) = crate::diff_pane::file_span(doc, file).end.checked_sub(1) else { return false };
        let (y, h) = (self.scroll_y(), self.viewport_height());
        let top = self.layout.top(row);
        top < y + h && top + self.layout.height(row) > y
    }

    /// Drops the empty strips that are off screen now.
    pub fn drop_idle_trailing(&mut self) {
        let gone: Vec<usize> = self.trailing_idle.iter().copied().filter(|&f| !self.trailing_on_screen(f)).collect();
        if gone.is_empty() {
            return;
        }
        for f in gone {
            self.trailing_idle.remove(&f);
            self.trailing_done.insert(f);
        }
        self.heights_changed();
    }

    fn reveal(&mut self, file: usize, gap: usize, count: Option<u32>, text: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else { return };
        if doc.reveal_context(file, gap, text, count) > 0 {
            self.rows_changed();
            self.highlight(cx);
        }
    }

    /// Shows up to [`STEP`] more lines of gap `gap` of `file` (all with `all`): gap `h` is
    /// above hunk `h`, gap `hunks.len()` after the last hunk.
    pub fn expand(&mut self, file: usize, gap: usize, all: bool, cx: &mut Context<Self>) {
        let count = (!all).then_some(STEP);
        match self.file_texts.get(&file) {
            Some(FileText::Ready(text)) => {
                let text = text.clone();
                self.reveal(file, gap, count, &text, cx);
                self.check_trailing(file, &text, false);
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

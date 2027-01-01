//! More context around hunks: the lines between hunks and after the last one, read from
//! the reviewed (new) side of each file.

use crate::hold::On;
use crate::review::Review;
use dv_core::carried::Carried;
use dv_core::DiffDocument;
use dv_core::doc::has_gaps;
use dv_core::model::LineKind;
use gpui::Context;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Lines one click reveals (⌥-click: all).
pub const STEP: u32 = 20;

/// Lines shown beyond one that was asked for.
const AROUND: u32 = 3;

/// What is known of a file's new side. Its text isn't kept (a long diff has hundreds of files,
/// and little of them is ever looked at): it is read for each use, and the lines revealed are
/// the document's then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileText {
    /// It goes with the diff; `mark` tells it from another version.
    Read { lines: u32, mark: u64 },
    /// It can't be read, or doesn't go with the diff (any more).
    Failed,
}

impl FileText {
    fn of(text: &str) -> FileText {
        FileText::Read { lines: u32::try_from(text.lines().count()).unwrap_or(u32::MAX), mark: mark(text) }
    }
}

fn mark(text: &str) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// `path` at `rev` (none: on disk) as diffs show it.
fn text_at(repo: &dv_core::Repo, rev: Option<&str>, path: &str) -> Option<String> {
    let bytes = repo.read_file(rev, path).ok().flatten()?;
    Some(String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// Files [`read_again`] reads side by side: each is a few git processes, mostly waited for.
const READERS: usize = 8;

/// The texts of `files` at `rev`, by path, with the marks they had: those that are another
/// version by now, or gone, are `false`. `now`: the path one has by now.
pub(crate) fn read_again(repo: &dv_core::Repo, rev: Option<&str>, files: Vec<(String, u64)>, now: impl Fn(&str) -> Option<String> + Sync) -> HashMap<String, (Option<String>, bool)> {
    let read = |(path, was): &(String, u64)| {
        let text = text_at(repo, rev, now(path).as_deref().unwrap_or(path));
        let same = text.as_ref().is_some_and(|t| mark(t) == *was);
        (path.clone(), (text, same))
    };
    let per = files.len().div_ceil(READERS).max(1);
    std::thread::scope(|s| {
        let readers: Vec<_> = files.chunks(per).map(|part| s.spawn(move || part.iter().map(read).collect::<Vec<_>>())).collect();
        readers.into_iter().flat_map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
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

/// Whether `new` has the lines of `old` around `file`'s hunks.
fn same_around(doc: &DiffDocument, file: usize, old: &str, new: &str) -> bool {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    // From which line on each side: an empty one starts after the line it names.
    let first = |start: u32, count: u32| (start + u32::from(count == 0)) as usize;
    let (mut at_old, mut at_new) = (1, 1);
    let mut around = Vec::new();
    for h in &doc.diff.files[file].hunks {
        let (o, n) = (first(h.old_start, h.old_count), first(h.new_start, h.new_count));
        around.push((at_old..o, at_new..n));
        (at_old, at_new) = (o + h.old_count as usize, n + h.new_count as usize);
    }
    around.push((at_old..old.len() + 1, at_new..new.len() + 1));
    let lines = |of: &[&str], r: std::ops::Range<usize>| {
        let lines = of.get(r.start - 1..r.end.max(r.start) - 1)?;
        Some(lines.iter().map(|l| l.trim_end_matches('\r').to_owned()).collect::<Vec<_>>())
    };
    around.into_iter().all(|(o, n)| lines(&old, o).is_some_and(|o| Some(o) == lines(&new, n)))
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
        let path = self.shown.doc.as_ref()?.diff.files[file].new_path.clone()?;
        Some((self.new_side_of_shown()?, path))
    }

    /// Where the new side of what is shown is read from: a revision, or `None` for the working
    /// tree; not known (yet) when `None` itself.
    pub(crate) fn new_side_of_shown(&self) -> Option<Option<String>> {
        Some(self.shown.source.as_ref()?.new.clone())
    }

    /// The files whose hidden lines are shown, as they were read: path and mark. Those of a file that
    /// only what is new is shown of came with the diff.
    pub(crate) fn texts_shown(&self) -> Vec<(String, u64)> {
        let Some(doc) = &self.shown.doc else { return Vec::new() };
        let shown = self.shown.file_texts.iter().filter(|(f, _)| doc.has_revealed(**f) && doc.diff.files[**f].since_viewed.is_none());
        shown
            .filter_map(|(&f, t)| match t {
                FileText::Read { mark, .. } => Some((doc.diff.files[f].new_path.clone()?, *mark)),
                FileText::Failed => None,
            })
            .collect()
    }

    /// Shows the lines around the hunks that were in `then`, an earlier read of the diff, with the
    /// files' `texts` as they are now.
    pub(crate) fn reveal_again(&mut self, then: &DiffDocument, texts: &HashMap<String, (Option<String>, bool)>, carried: &Carried) {
        let Some(doc) = self.shown.doc.as_mut() else { return };
        let mut known = HashMap::new();
        for was in (0..then.diff.files.len()).filter(|&f| then.has_revealed(f)) {
            let Some(f) = carried.file(was) else { continue };
            let since = doc.diff.files[f].since_viewed.as_ref().map(|s| s.now.clone());
            // With another part of its change shown, what was revealed around the first isn't.
            if since.is_some() != then.diff.files[was].since_viewed.is_some() {
                continue;
            }
            let read = || then.diff.files[was].new_path.as_ref().and_then(|p| texts.get(p)?.0.as_deref());
            let Some(text) = since.as_deref().or_else(read) else { continue };
            if !fits_diff(doc, f, text) {
                continue;
            }
            let now = |no: u32| carried.number(&then.diff, &doc.diff, f, false, no);
            let runs: Vec<(u32, u32)> = then.shown_around(was).into_iter().filter_map(|(from, to)| now(from).zip(now(to))).collect();
            doc.show_around(f, &runs, text);
            known.insert(f, FileText::of(text));
        }
        if !known.is_empty() {
            self.rows_changed();
            self.put_texts_back(known);
        }
    }

    /// The files are another version now, though the diff is the same: those not shown around
    /// the hunks yet are read again when they are.
    pub(crate) fn drop_texts(&mut self) {
        self.shown.source_serial = self.next_serial();
        self.shown.texts_reading.clear();
        let Some(doc) = &self.shown.doc else { return };
        self.shown.file_texts.retain(|&f, t| doc.has_revealed(f) && matches!(t, FileText::Read { .. }));
        self.shown.trailing_done.clear();
        self.shown.trailing_idle.clear();
        self.heights_changed();
    }

    /// What is known of the shown document's files.
    pub(crate) fn put_texts_back(&mut self, texts: HashMap<usize, FileText>) {
        for (f, text) in texts {
            if let FileText::Read { lines, .. } = text {
                self.shown.file_texts.insert(f, text);
                self.check_trailing(f, lines, false);
            }
        }
    }

    /// Files whose text couldn't be used are tried again.
    pub(crate) fn forget_failed_texts(&mut self) {
        self.shown.file_texts.retain(|_, t| !matches!(t, FileText::Failed));
    }

    /// The old side of `file` as it is in git, if the new one is on disk: files can change
    /// there after the diff was read.
    fn old_source(&self, file: usize) -> Option<(String, String)> {
        let rev = self.shown.source.as_ref()?.old.clone()?;
        Some((rev, self.shown.doc.as_ref()?.diff.files[file].old_path.clone()?))
    }

    /// Finds out whether `file` goes on after its last hunk, unless that is known or on its way.
    pub fn look_below(&mut self, file: usize, cx: &mut Context<Self>) {
        if !self.shown.file_texts.contains_key(&file) {
            self.read_text(file, cx);
        }
    }

    /// Reads `file`'s text, for what waits for it, unless that is on its way.
    fn read_text(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some((rev, path)) = self.text_source(file) else {
            self.shown.file_texts.insert(file, FileText::Failed);
            self.shown.pending_reveals.retain(|p| p.0 != file);
            if self.shown.pending_line.take_if(|p| p.0 == file).is_some() {
                self.go_to_file(file, cx);
            }
            return;
        };
        if !self.shown.texts_reading.insert(file) {
            return;
        }
        // One that only what is new is shown of came with the diff.
        let known = self.shown.doc.as_ref().and_then(|d| Some(d.diff.files[file].since_viewed.as_ref()?.now.to_string()));
        let old = if rev.is_none() && known.is_none() { self.old_source(file) } else { None };
        let source = self.shown.source_serial;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let (read, old) = cx
                .background_executor()
                .spawn(async move { (known.or_else(|| text_at(&repo, rev.as_deref(), &path)), old.and_then(|(rev, path)| text_at(&repo, Some(&rev), &path))) })
                .await;
            crate::pause("text").await;
            this.update(cx, |this, cx| {
                if this.shown.source_serial != source {
                    return;
                }
                this.text_read(file, read, old, cx);
                if this.shown.again_once_read && !this.waits_for_text() {
                    this.shown.again_once_read = false;
                    this.refresh_diff(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether lines asked for are shown only once their file is read.
    pub(crate) fn waits_for_text(&self) -> bool {
        !self.shown.pending_reveals.is_empty() || self.shown.pending_line.is_some()
    }

    /// `file`'s text was read, and (if that was from disk) its old side.
    fn text_read(&mut self, file: usize, text: Option<String>, old: Option<String>, cx: &mut Context<Self>) {
        self.shown.texts_reading.remove(&file);
        let Some(doc) = &self.shown.doc else { return };
        // A file changed since its diff was read: its lines no longer go with the diff's.
        let text = text.filter(|t| {
            let path = doc.diff.files[file].path();
            let around = old.is_none_or(|old| same_around(doc, file, &old, t) || self.shown.doubted.get(path) == Some(&mark(t)));
            if !around {
                self.shown.doubted.insert(path.to_owned(), mark(t));
            }
            around && fits_diff(doc, file, t)
        });
        let line = self.shown.pending_line.take_if(|p| p.0 == file).map(|p| (p.1, p.2));
        let (asked, others) = std::mem::take(&mut self.shown.pending_reveals).into_iter().partition::<Vec<_>, _>(|p| p.0 == file);
        self.shown.pending_reveals = others;
        let Some(text) = text else {
            self.shown.file_texts.insert(file, FileText::Failed);
            if line.is_some() {
                self.keep_marks(false);
                self.go_to_file(file, cx);
            }
            if line.is_some() || !asked.is_empty() {
                self.changed_since(file, cx);
            }
            return;
        };
        let known = FileText::of(&text);
        self.shown.file_texts.insert(file, known);
        for (_, gap, count) in &asked {
            self.reveal(file, *gap, *count, &text, cx);
        }
        // The filter may hide the file by now.
        if let Some((no, y)) = line.filter(|_| self.shown.doc.as_ref().is_some_and(|d| d.is_shown(file))) {
            self.reveal_line_no(file, no, &text, cx);
            // A name gone to is outlined itself, and what is gone back to isn't.
            if self.nav.landed.is_none() && y.is_none() {
                self.shown.flash = Some(crate::flash::Flash::file(file));
            }
            if let Some((line, y)) = self.line_numbered(file, false, no).zip(y) {
                self.put_back(file, On::Line(line), y);
            }
            self.check_landing(cx);
        }
        if let FileText::Read { lines, .. } = known {
            self.check_trailing(file, lines, asked.is_empty() && line.is_none());
        }
        cx.notify();
    }

    /// Shows new-side line `no` of `file`, hidden until now, with [`AROUND`] more beyond it, and
    /// goes there.
    fn reveal_line_no(&mut self, file: usize, no: u32, text: &str, cx: &mut Context<Self>) {
        if let Some((gap, hidden)) = self.hidden_around(file, no, u32::try_from(text.lines().count()).unwrap_or(u32::MAX)) {
            // From the hunk it is next to on.
            let last = self.shown.doc.as_ref().is_some_and(|d| gap == d.diff.files[file].hunks.len());
            let reach = if last { no - hidden.start() } else { hidden.end() - no };
            self.reveal(file, gap, Some(reach + 1 + AROUND), text, cx);
        }
        if !self.go_to_shown_line(file, no, cx) {
            self.go_to_file(file, cx);
        }
    }

    /// The gap of `file` that hides line `no`, and the lines it hides.
    fn hidden_around(&self, file: usize, no: u32, lines: u32) -> Option<(usize, std::ops::RangeInclusive<u32>)> {
        let doc = self.shown.doc.as_ref()?;
        (0..=doc.diff.files[file].hunks.len()).find_map(|g| Some((g, doc.hidden_lines(file, g, Some(lines)).filter(|r| r.contains(&no))?)))
    }

    /// The lines asked for aren't those of the diff any more: says so, and reads it again.
    fn changed_since(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(doc) = &self.shown.doc else { return };
        self.say(format!("{} changed since the diff was read", doc.diff.files[file].path()).into(), cx);
        if self.text_source(file).is_some_and(|(rev, _)| rev.is_none()) {
            self.catch_up_with_files(cx);
        }
    }

    /// Goes to new-side line `no` of `file`. One hidden around the hunks is shown, once the file
    /// is read; for one it doesn't have, its header.
    pub fn go_to_line(&mut self, file: usize, no: u32, cx: &mut Context<Self>) {
        if self.go_to_shown_line(file, no, cx) {
            self.shown.flash = Some(crate::flash::Flash::file(file));
            return;
        }
        let Some(doc) = self.shown.doc.as_ref() else { return };
        let hidden = match self.shown.file_texts.get(&file) {
            _ if !has_gaps(&doc.diff.files[file]) => false,
            Some(FileText::Failed) => false,
            Some(&FileText::Read { lines, .. }) => self.hidden_around(file, no, lines).is_some(),
            None => true,
        };
        if !hidden {
            self.go_to_file(file, cx);
            return;
        }
        // It goes there in one go, once there is a line to go to.
        self.shown.pending_line = Some((file, no, None));
        self.read_text(file, cx);
        cx.notify();
    }

    /// Goes to line `no` of `file` if the document has it.
    fn go_to_shown_line(&mut self, file: usize, no: u32, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.shown.doc.as_mut() else { return false };
        // A deleted file only has the lines it had.
        let gone = doc.diff.files[file].new_path.is_none();
        let line = doc.line_numbered(file, gone, no);
        let row = match self.passage_row(file, gone, no) {
            Some(row) => {
                let side = if gone { crate::selection::SelSide::Old } else { crate::selection::SelSide::New };
                self.reveal_in_row(row, self.cell_bounds(row, side));
                cx.notify();
                return true;
            }
            None => line.and_then(|l| self.shown.doc.as_mut()?.reveal_line(l)),
        };
        let Some((line, row)) = line.zip(row) else { return false };
        self.rows_changed();
        self.reveal_landed(line, row as usize);
        cx.notify();
        true
    }

    /// Drops the strip under `file` once nothing is hidden after its last hunk; with
    /// `keep_on_screen`, a strip on screen stays (empty) until it is off screen.
    fn check_trailing(&mut self, file: usize, lines: u32, keep_on_screen: bool) {
        let Some(doc) = &self.shown.doc else { return };
        let gap = doc.diff.files[file].hunks.len();
        if doc.hidden_lines(file, gap, Some(lines)).is_some() || self.shown.trailing_done.contains(&file) {
            return;
        }
        if keep_on_screen && self.trailing_on_screen(file) {
            self.shown.trailing_idle.insert(file);
            return;
        }
        self.shown.trailing_idle.remove(&file);
        self.shown.trailing_done.insert(file);
        self.heights_changed();
    }

    /// Whether the row holding `file`'s strip is (partly) on screen.
    fn trailing_on_screen(&self, file: usize) -> bool {
        let Some(doc) = &self.shown.doc else { return false };
        let Some(row) = crate::diff_pane::file_span(doc, file).end.checked_sub(1) else { return false };
        let (y, h) = (self.scroll_y(), self.viewport_height());
        let top = self.shown.layout.top(row);
        top < y + h && top + self.shown.layout.height(row) > y
    }

    /// Drops the empty strips that are off screen now.
    pub fn drop_idle_trailing(&mut self) {
        let gone: Vec<usize> = self.shown.trailing_idle.iter().copied().filter(|&f| !self.trailing_on_screen(f)).collect();
        if gone.is_empty() {
            return;
        }
        for f in gone {
            self.shown.trailing_idle.remove(&f);
            self.shown.trailing_done.insert(f);
        }
        self.heights_changed();
    }

    fn reveal(&mut self, file: usize, gap: usize, count: Option<u32>, text: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.shown.doc.as_mut() else { return };
        if doc.reveal_context(file, gap, text, count) > 0 {
            self.rows_changed();
            if self.finding() {
                self.find_more(cx);
            }
            // In colour from their first frame on.
            self.shown.goes = true;
            self.highlight_shown(cx);
        }
    }

    /// Whether lines asked for in `gap` are still to come.
    pub(crate) fn is_revealing(&self, file: usize, gap: usize) -> bool {
        self.shown.pending_reveals.iter().any(|&(f, g, _)| (f, g) == (file, gap))
    }

    /// Shows up to [`STEP`] more lines of gap `gap` of `file` (all with `all`): gap `h` is
    /// above hunk `h`, gap `hunks.len()` after the last hunk.
    pub fn expand(&mut self, file: usize, gap: usize, all: bool, cx: &mut Context<Self>) {
        let count = (!all).then_some(STEP);
        if self.shown.file_texts.get(&file) == Some(&FileText::Failed) {
            self.changed_since(file, cx);
        } else {
            self.shown.pending_reveals.push((file, gap, count));
            self.read_text(file, cx);
        }
        cx.notify();
    }
}

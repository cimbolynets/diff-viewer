//! Parsed representation of a unified diff.
//!
//! All line text lives in one `String` (`Diff::text`) and lines refer to it by
//! byte range, so a 100k-line diff is a handful of allocations, not 100k.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Deleted,
    Modified,
    Renamed,
    Copied,
}

impl FileStatus {
    pub fn letter(self) -> char {
        match self {
            FileStatus::Added => 'A',
            FileStatus::Deleted => 'D',
            FileStatus::Modified => 'M',
            FileStatus::Renamed => 'R',
            FileStatus::Copied => 'C',
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// `\ No newline at end of file` marker for the preceding line.
    NoNewline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    /// 1-based line number on the old side, 0 when the line has none.
    pub old_no: u32,
    /// 1-based line number on the new side, 0 when the line has none.
    pub new_no: u32,
    /// Byte range into `Diff::text`, without the leading marker or line ending.
    pub text: Range<u32>,
    /// The line ends with a carriage return too (CRLF).
    pub cr: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    /// Section heading after the second `@@` (e.g. the enclosing function), range into `Diff::text`.
    pub section: Range<u32>,
    /// Range of indices into `Diff::lines`.
    pub lines: Range<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: FileStatus,
    pub binary: bool,
    pub similarity: Option<u8>,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    /// Its blobs, `<old>..<new>` as git shows them (abbreviated), when the diff says.
    pub index: Option<String>,
    pub hunks: Vec<Hunk>,
    pub additions: u32,
    pub deletions: u32,
    /// Its hunks are only what is new since it was marked viewed.
    pub since_viewed: Option<Box<crate::since_viewed::SinceViewed>>,
}

impl FileDiff {
    /// Lines added and removed by all of its change, however much of it the hunks are.
    pub fn counts(&self) -> (u32, u32) {
        self.since_viewed.as_ref().map_or((self.additions, self.deletions), |s| (s.additions, s.deletions))
    }

    /// The path to show: the new path, or the old one for deletions.
    pub fn path(&self) -> &str {
        self.new_path.as_deref().or(self.old_path.as_deref()).unwrap_or("")
    }

    /// Range of indices into `Diff::lines` covered by this file's hunks.
    pub fn line_range(&self) -> Range<u32> {
        match (self.hunks.first(), self.hunks.last()) {
            (Some(a), Some(b)) => a.lines.start..b.lines.end,
            _ => 0..0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Diff {
    pub files: Vec<FileDiff>,
    pub lines: Vec<Line>,
    pub text: String,
}

impl Diff {
    /// Whether some of `file`'s changed lines end with CRLF and others don't: then a line
    /// ending may be all that changed, and is worth telling.
    pub fn mixed_endings(&self, file: usize) -> bool {
        let changed = self.files[file].line_range().map(|l| &self.lines[l as usize]).filter(|l| matches!(l.kind, LineKind::Added | LineKind::Removed));
        let (mut with, mut without) = (false, false);
        for l in changed {
            *(if l.cr { &mut with } else { &mut without }) = true;
        }
        with && without
    }

    /// The number of line `line` of `file` in the old version that its hunks are from: what was viewed,
    /// where they are only what is new since, and else the old side.
    pub fn was_no(&self, file: usize, line: u32) -> u32 {
        let (f, no) = (&self.files[file], self.lines[line as usize].old_no);
        let Some(s) = &f.since_viewed else { return no };
        // One shown around the hunks is on both.
        line.checked_sub(f.line_range().start).and_then(|i| s.no_of(i as usize)).unwrap_or_else(|| s.was_at(no))
    }

    pub fn line_text(&self, line: &Line) -> &str {
        &self.text[line.text.start as usize..line.text.end as usize]
    }

    pub fn str_at(&self, range: &Range<u32>) -> &str {
        &self.text[range.start as usize..range.end as usize]
    }

    pub fn additions(&self) -> u64 {
        self.files.iter().map(|f| f.counts().0 as u64).sum()
    }

    pub fn deletions(&self) -> u64 {
        self.files.iter().map(|f| f.counts().1 as u64).sum()
    }
}

//! The diff on screen, with everything that is only of it.

use crate::commits_view::Selection;
use crate::diff_pane;
use crate::review::Which;
use crate::vlist::Layout;
use dv_core::DiffDocument;
use dv_core::tree::{FileTree, TreeRow};
use std::collections::{HashMap, HashSet};

/// What takes its place starts with none of it.
#[derive(Default)]
pub struct ShownDiff {
    pub doc: Option<DiffDocument>,
    pub sel: Selection,
    /// Bumped whenever another document is shown (file indices change meaning).
    pub serial: u64,
    /// Positions of the diff rows.
    pub layout: Layout,
    /// What the diff's rows were laid out for: out of sight, it waits to be shown again.
    pub laid_out_for: Option<(bool, crate::theme::Metrics)>,
    pub wrapped_w: f32,
    /// Widest line of each file in columns (`u32::MAX`: not measured yet).
    pub file_cols: Vec<u32>,
    /// How wide the diff's lines are.
    pub widths: diff_pane::Widths,
    /// Rows with the "more lines below" strip (sorted).
    pub trailing: Vec<u32>,
    /// Files with nothing hidden after their last hunk.
    pub trailing_done: HashSet<usize>,
    /// Files whose strip turned out to hide nothing while on screen: drawn empty until it
    /// is off screen, then dropped (so what is on screen doesn't move).
    pub trailing_idle: HashSet<usize>,
    /// New-side text of files, for showing more context.
    pub file_texts: HashMap<usize, crate::context::FileText>,
    /// Files whose text is being read.
    pub texts_reading: HashSet<usize>,
    /// Context asked for before the file's text was read: (file, gap, count).
    pub pending_reveals: Vec<(usize, usize, Option<u32>)>,
    /// A line to go to once its file is read: it is hidden around the hunks. Where it is to be on
    /// screen, if that is known.
    pub pending_line: Option<(usize, u32, Option<f32>)>,
    /// Files whose lines around the hunks aren't the old side's, as read: edited since, or
    /// git's doing if a refresh finds the same diff.
    pub doubted: HashMap<String, u64>,
    /// What is shown is to be read again once the files being read for lines asked for are there.
    pub again_once_read: bool,
    pub tree: Option<FileTree>,
    pub tree_rows: Vec<TreeRow>,
    pub tree_layout: Layout,
    /// The file shown in one-file mode.
    pub view_file: usize,
    /// The file last gone to, the scroll position that left the view at, and where its
    /// header was then: the current file while the view stays there (a short file at the
    /// end can't scroll its header to the top).
    pub nav_file: Option<(usize, f32, f32)>,
    /// The file just gone to, while it is outlined.
    pub flash: Option<crate::flash::Flash>,
    /// What stays where it is in the view ([`crate::hold`]).
    pub hold: Option<crate::hold::Hold>,
    /// An animated scroll of the diff in progress.
    pub glide: Option<crate::vlist::Glide>,
    /// Where the reader was in a part of the changes that is none any more (its file, the place, and
    /// where they were taken instead), until all of them are read again.
    pub left_at: Option<(String, crate::place::Place, f32)>,
    /// How far each file's long lines are scrolled sideways (when they don't wrap).
    pub scroll_x: HashMap<usize, f32>,
    /// Selected text in the diff, and whether a drag is extending it.
    pub text_sel: Option<crate::selection::TextSelection>,
    pub selecting: bool,
    /// How each file of the diff is marked viewed ([`crate::viewed`]): none known, no file is.
    pub views: Vec<dv_core::marks::View>,
    /// The viewed files that only what is new is to be shown of ([`Review::toggle_since_viewed`]).
    pub since_viewed: HashSet<Which>,
    /// The one that was asked for: its header stays where it is in what is read next, if the reader
    /// is still where they were (how far down, in which file).
    pub header_kept: Option<(usize, (f32, Option<usize>))>,
    /// Highlight the rest of the document once its first frame is drawn ([`Review::highlight`]).
    pub hl_after_frame: bool,
    /// The last of its jobs goes on, or is to begin once that frame is drawn.
    pub hl_running: bool,
}

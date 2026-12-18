//! Colors and metrics shared by all UI prototypes (from the approved mockup), so every
//! framework renders the same thing. Colors are 0xRRGGBB; alpha is separate where needed.

use dv_core::highlight::Style;
use dv_core::model::{FileStatus, LineKind};

pub const BG_WINDOW: u32 = 0x1e1e20;
pub const BG_PANEL: u32 = 0x212124;
pub const BG_BAR: u32 = 0x252528;
pub const BG_FILE_HEADER: u32 = 0x2a2a2e;
pub const BG_HUNK_HEADER: u32 = 0x22293a;
pub const BG_ADDED: u32 = 0x1d3325;
pub const BG_REMOVED: u32 = 0x3a2226;
pub const BG_ADDED_GUTTER: u32 = 0x24402e;
pub const BG_REMOVED_GUTTER: u32 = 0x4a2a2f;
pub const BG_EMPH_ADDED: u32 = 0x2f6b40;
pub const BG_EMPH_REMOVED: u32 = 0x7a3138;
pub const BG_MATCH: u32 = 0x8a5a00;
pub const BG_INPUT: u32 = 0x1a1a1c;
pub const BORDER: u32 = 0x3a3a3f;

pub const FG_TEXT: u32 = 0xe6e6ea;
pub const FG_DIM: u32 = 0xa8a8b0;
pub const FG_LINE_NO: u32 = 0x8a8a94;
pub const FG_HUNK: u32 = 0x9cc9ff;
pub const FG_ADD_COUNT: u32 = 0x5fd17a;
pub const FG_DEL_COUNT: u32 = 0xff8a80;

pub const FONT_UI_SIZE: f32 = 12.5;
pub const FONT_MONO_SIZE: f32 = 12.5;
pub const GUTTER_WIDTH: f32 = 44.0;
pub const SIGN_WIDTH: f32 = 18.0;
pub const SIDE_PANEL_WIDTH: f32 = 300.0;
pub const TOP_BAR_HEIGHT: f32 = 40.0;
pub const TREE_INDENT: f32 = 12.0;

pub fn syntax(style: Style) -> u32 {
    match style {
        Style::Keyword => 0xff7ab2,
        Style::String => 0xfc6a5d,
        Style::Comment => 0x7f8c98,
        Style::Number => 0xd9c97c,
        Style::Type => 0x5dd8ff,
        Style::Function => 0x67b7a4,
        Style::Property => 0xa167e6,
    }
}

pub fn status(s: FileStatus) -> u32 {
    match s {
        FileStatus::Added => 0x5fd17a,
        FileStatus::Deleted => 0xff8a80,
        FileStatus::Modified => 0xffb340,
        FileStatus::Renamed | FileStatus::Copied => 0x6cb4ff,
    }
}

/// (row background, gutter background, sign) for a diff line.
pub fn line_colors(kind: LineKind) -> (Option<u32>, Option<u32>, &'static str) {
    match kind {
        LineKind::Added => (Some(BG_ADDED), Some(BG_ADDED_GUTTER), "+"),
        LineKind::Removed => (Some(BG_REMOVED), Some(BG_REMOVED_GUTTER), "−"),
        LineKind::Context => (None, None, " "),
        LineKind::NoNewline => (None, None, " "),
    }
}

pub fn emphasis_bg(kind: LineKind) -> u32 {
    if kind == LineKind::Removed { BG_EMPH_REMOVED } else { BG_EMPH_ADDED }
}

/// Splits `text` into runs with uniform (foreground, background) for rendering, merging
/// syntax spans, the intra-line emphasis range and search matches. Ranges are byte
/// offsets into `text`, and every boundary is a char boundary.
pub fn runs(
    text: &str,
    spans: &[dv_core::highlight::Span],
    emphasis: [u32; 2],
    emphasis_color: u32,
    matches: &[dv_core::Match],
) -> Vec<Run> {
    let n = text.len() as u32;
    let mut cuts: Vec<u32> = Vec::with_capacity(spans.len() * 2 + matches.len() * 2 + 4);
    cuts.push(0);
    cuts.push(n);
    for s in spans {
        cuts.push(s.start.min(n));
        cuts.push(s.end.min(n));
    }
    if emphasis[1] > emphasis[0] {
        cuts.push(emphasis[0].min(n));
        cuts.push(emphasis[1].min(n));
    }
    for m in matches {
        cuts.push(m.start.min(n));
        cuts.push(m.end.min(n));
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.retain(|&c| text.is_char_boundary(c as usize));
    let mut out = Vec::with_capacity(cuts.len());
    let mut si = 0;
    for w in cuts.windows(2) {
        let (s, e) = (w[0], w[1]);
        if s >= e {
            continue;
        }
        while si < spans.len() && spans[si].end <= s {
            si += 1;
        }
        let fg = match spans.get(si) {
            Some(sp) if sp.start <= s && sp.end >= e => syntax(sp.style),
            _ => FG_TEXT,
        };
        let in_match = matches.iter().any(|m| m.start <= s && m.end >= e);
        let bg = if in_match {
            Some(BG_MATCH)
        } else if emphasis[1] > emphasis[0] && emphasis[0] <= s && emphasis[1] >= e {
            Some(emphasis_color)
        } else {
            None
        };
        match out.last_mut() {
            Some(Run { end, fg: f, bg: b, .. }) if *f == fg && *b == bg && *end == s => *end = e,
            _ => out.push(Run { start: s, end: e, fg, bg }),
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: u32,
    pub end: u32,
    pub fg: u32,
    pub bg: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::highlight::Span;

    #[test]
    fn runs_merge_syntax_emphasis_and_matches() {
        let text = "const total = 1;";
        let spans = [
            Span { start: 0, end: 5, style: Style::Keyword },
            Span { start: 14, end: 15, style: Style::Number },
        ];
        let m = [dv_core::Match { line: 0, start: 6, end: 11 }];
        let r = runs(text, &spans, [14, 15], BG_EMPH_ADDED, &m);
        assert_eq!(
            r,
            vec![
                Run { start: 0, end: 5, fg: syntax(Style::Keyword), bg: None },
                Run { start: 5, end: 6, fg: FG_TEXT, bg: None },
                Run { start: 6, end: 11, fg: FG_TEXT, bg: Some(BG_MATCH) },
                Run { start: 11, end: 14, fg: FG_TEXT, bg: None },
                Run { start: 14, end: 15, fg: syntax(Style::Number), bg: Some(BG_EMPH_ADDED) },
                Run { start: 15, end: 16, fg: FG_TEXT, bg: None },
            ]
        );
    }

    #[test]
    fn runs_for_plain_text() {
        assert_eq!(runs("héllo", &[], [0, 0], 0, &[]), vec![Run { start: 0, end: 6, fg: FG_TEXT, bg: None }]);
        assert!(runs("", &[], [0, 0], 0, &[]).is_empty());
    }
}

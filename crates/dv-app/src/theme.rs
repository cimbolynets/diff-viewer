//! Colors, fonts and sizes from the approved mockups.

use dv_core::highlight::Style;
use dv_core::model::{FileStatus, LineKind};
use gpui::{App, Hsla, px, rgb, rgba};
use gpui_component::{Theme, ThemeMode};

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// `0xRRGGBBAA`.
pub fn ca(hex: u32) -> Hsla {
    rgba(hex).into()
}

pub const UI_FONT: &str = ".SystemUIFont";
pub const MONO_FONT: &str = "Menlo";

pub const WINDOW_BG: u32 = 0x1e1e20;
pub const TITLE_BG: u32 = 0x2c2c30;
pub const BAR_BG: u32 = 0x252528;
pub const PANEL_BG: u32 = 0x212124;
pub const FIELD_BG: u32 = 0x1a1a1c;
pub const CHIP_BG: u32 = 0x2e2e32;
pub const BUTTON_BG: u32 = 0x2a2a2e;
pub const BORDER: u32 = 0x3a3a3f;
pub const CHIP_BORDER: u32 = 0x45454b;
pub const SEGMENT_ON: u32 = 0x46464d;
pub const SELECTION: u32 = 0x0a84ff4d;

pub const FG: u32 = 0xececf0;
pub const FG_CODE: u32 = 0xe6e6ea;
pub const FG_MUTED: u32 = 0xc9c9d0;
pub const FG_DIM: u32 = 0xa8a8b0;
pub const FG_FAINT: u32 = 0xb4b4bc;
pub const FG_LINE_NO: u32 = 0x8a8a94;
pub const FG_ADD: u32 = 0x5fd17a;
pub const FG_DEL: u32 = 0xff8a80;
pub const FG_HIT_COUNT: u32 = 0xffcf8a;
pub const WIP: u32 = 0xffb340;

pub const FILE_HEADER_BG: u32 = 0x2a2a2e;
pub const HUNK_BG: u32 = 0x1f2633;
pub const HUNK_BORDER: u32 = 0x2a3343;
pub const HUNK_GUTTER_BG: u32 = 0x243049;
/// Between the two columns of a split row.
pub const SPLIT_DIVIDER: u32 = 0x333337;
/// The empty side of a split row (RGBA).
pub const SPLIT_EMPTY_BG: u32 = 0xffffff06;
pub const HUNK_FG: u32 = 0x9cbcf0;
pub const CARD_BG: u32 = 0x1c1c1e;
pub const TAG_BORDER: u32 = 0x4a4a50;

pub const MATCH_BG: u32 = 0xff9f0a6b;
pub const MATCH_CURRENT_BG: u32 = 0xff9f0aff;
pub const MATCH_CURRENT_FG: u32 = 0x1a1a1a;
pub const RESULT_MATCH_BG: u32 = 0xffb340;

pub const TITLE_BAR_H: f32 = 48.;
pub const COMPARE_BAR_H: f32 = 46.;
pub const STATUS_BAR_H: f32 = 26.;
pub const SIDE_PANEL_W: f32 = 300.;
pub const GUTTER_W: f32 = 44.;
pub const SIGN_W: f32 = 20.;

pub fn status_color(s: FileStatus) -> u32 {
    match s {
        FileStatus::Added => 0x5fd17a,
        FileStatus::Modified => 0xffb340,
        FileStatus::Deleted => 0xff8a80,
        FileStatus::Renamed | FileStatus::Copied => 0x6cb4ff,
    }
}

pub fn syntax(style: Style) -> u32 {
    match style {
        Style::Keyword => 0xff7ab2,
        Style::String => 0xff8170,
        Style::Comment => 0x9aa7b3,
        Style::Number => 0xd9c97c,
        Style::Type => 0xdabaff,
        Style::Function => 0x67b7a4,
        Style::Property => 0x6bdfff,
    }
}

pub struct LineColors {
    pub bg: Option<u32>,
    pub gutter_bg: Option<u32>,
    pub number: u32,
    pub sign_color: u32,
    pub sign: &'static str,
    /// Background of the changed words.
    pub emphasis: u32,
}

pub fn line_colors(kind: LineKind) -> LineColors {
    match kind {
        LineKind::Added => LineColors {
            bg: Some(0x34c7591f),
            gutter_bg: Some(0x34c75929),
            number: 0x8fd19e,
            sign_color: 0x5fd17a,
            sign: "+",
            emphasis: 0x34c75957,
        },
        LineKind::Removed => LineColors {
            bg: Some(0xff453a1f),
            gutter_bg: Some(0xff453a29),
            number: 0xf0a19b,
            sign_color: 0xff8a80,
            sign: "−",
            emphasis: 0xff453a57,
        },
        LineKind::Context | LineKind::NoNewline => {
            LineColors { bg: None, gutter_bg: None, number: FG_LINE_NO, sign_color: FG_LINE_NO, sign: "", emphasis: 0 }
        }
    }
}

/// A styled stretch of a code line. Colors are `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: u32,
    pub end: u32,
    pub fg: u32,
    pub bg: Option<u32>,
}

/// Splits `text` into runs: syntax color, word emphasis, search matches (the current one
/// stronger). Every boundary is a char boundary.
pub fn runs(
    text: &str,
    spans: &[dv_core::highlight::Span],
    emphasis: [u32; 2],
    emphasis_color: u32,
    matches: &[dv_core::Match],
    current: Option<dv_core::Match>,
) -> Vec<Run> {
    let n = text.len() as u32;
    let mut cuts: Vec<u32> = Vec::with_capacity(spans.len() * 2 + matches.len() * 2 + 4);
    cuts.extend([0, n]);
    for s in spans {
        cuts.extend([s.start.min(n), s.end.min(n)]);
    }
    let emph = emphasis[1] > emphasis[0];
    if emph {
        cuts.extend([emphasis[0].min(n), emphasis[1].min(n)]);
    }
    for m in matches {
        cuts.extend([m.start.min(n), m.end.min(n)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.retain(|&c| text.is_char_boundary(c as usize));
    let mut out: Vec<Run> = Vec::with_capacity(cuts.len());
    let mut si = 0;
    for w in cuts.windows(2) {
        let (s, e) = (w[0], w[1]);
        if s >= e {
            continue;
        }
        while si < spans.len() && spans[si].end <= s {
            si += 1;
        }
        let mut fg = match spans.get(si) {
            Some(sp) if sp.start <= s && sp.end >= e => syntax(sp.style) << 8 | 0xff,
            _ => FG_CODE << 8 | 0xff,
        };
        let hit = matches.iter().find(|m| m.start <= s && m.end >= e);
        let bg = match hit {
            Some(m) if current == Some(*m) => {
                fg = MATCH_CURRENT_FG << 8 | 0xff;
                Some(MATCH_CURRENT_BG)
            }
            Some(_) => Some(MATCH_BG),
            None if emph && emphasis[0] <= s && emphasis[1] >= e => Some(emphasis_color),
            None => None,
        };
        match out.last_mut() {
            Some(r) if r.fg == fg && r.bg == bg && r.end == s => r.end = e,
            _ => out.push(Run { start: s, end: e, fg, bg }),
        }
    }
    out
}

/// Dark Kit theme with the mockup's surfaces, so Kit controls match our own.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let t = Theme::global_mut(cx);
    t.font_family = UI_FONT.into();
    t.font_size = px(13.);
    t.mono_font_family = MONO_FONT.into();
    t.mono_font_size = px(12.);
    let k = &mut t.colors;
    k.background = c(WINDOW_BG);
    k.foreground = c(FG);
    k.border = c(BORDER);
    k.input = c(BORDER);
    k.ring = c(0x0a84ff);
    k.muted_foreground = c(FG_DIM);
    k.popover = c(TITLE_BG);
    k.popover_foreground = c(FG);
    k.list = c(PANEL_BG);
    k.list_hover = ca(0xffffff0f);
    k.list_active = ca(SELECTION);
    k.accent = ca(0xffffff14);
    k.accent_foreground = c(FG);
    k.selection = ca(0x0a84ff59);
    k.caret = c(FG);
    k.title_bar = c(TITLE_BG);
    k.title_bar_border = c(BORDER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::Match;

    #[test]
    fn runs_layer_matches_over_emphasis_and_mark_the_current_one() {
        let text = "let total = 1;";
        let m1 = Match { line: 0, start: 4, end: 9 };
        let rs = runs(text, &[], [4, 14], 0x11, &[m1], Some(m1));
        assert_eq!(
            rs,
            vec![
                Run { start: 0, end: 4, fg: FG_CODE << 8 | 0xff, bg: None },
                Run { start: 4, end: 9, fg: MATCH_CURRENT_FG << 8 | 0xff, bg: Some(MATCH_CURRENT_BG) },
                Run { start: 9, end: 14, fg: FG_CODE << 8 | 0xff, bg: Some(0x11) },
            ]
        );
        let rs = runs(text, &[], [0, 0], 0, &[m1], None);
        assert_eq!(rs[1].bg, Some(MATCH_BG));
    }

    #[test]
    fn run_boundaries_respect_chars() {
        let text = "café ok";
        let m = Match { line: 0, start: 4, end: 7 }; // starts inside "é"
        for r in runs(text, &[], [0, 0], 0, &[m], None) {
            assert!(text.is_char_boundary(r.start as usize) && text.is_char_boundary(r.end as usize));
        }
    }
}

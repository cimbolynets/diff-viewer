//! The fonts code can be shown in: macOS's own, and three with ligatures that come with the app.

use gpui::{TextSystem, px};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// A font for the code, as `settings.json` names it: by its family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeFont {
    #[default]
    Menlo,
    Monaco,
    #[serde(rename = "PT Mono")]
    PtMono,
    #[serde(rename = "Cascadia Code")]
    CascadiaCode,
    #[serde(rename = "Fira Code")]
    FiraCode,
    #[serde(rename = "JetBrains Mono")]
    JetBrainsMono,
}

impl CodeFont {
    /// macOS's first, then those that come with the app.
    pub const ALL: [CodeFont; 6] =
        [CodeFont::Menlo, CodeFont::Monaco, CodeFont::PtMono, CodeFont::CascadiaCode, CodeFont::FiraCode, CodeFont::JetBrainsMono];

    /// Its family, which is also its name in the settings.
    pub fn family(self) -> &'static str {
        match self {
            CodeFont::Menlo => "Menlo",
            CodeFont::Monaco => "Monaco",
            CodeFont::PtMono => "PT Mono",
            CodeFont::CascadiaCode => "Cascadia Code",
            CodeFont::FiraCode => "Fira Code",
            CodeFont::JetBrainsMono => "JetBrains Mono",
        }
    }

    /// Draws characters such as `=>` and `!==` as one sign.
    pub fn has_ligatures(self) -> bool {
        matches!(self, CodeFont::CascadiaCode | CodeFont::FiraCode | CodeFont::JetBrainsMono)
    }
}

/// The fonts that come with the app, under the SIL Open Font License (beside them, in
/// `assets/fonts`).
const BUNDLED: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/CascadiaCode-Regular.ttf"),
    include_bytes!("../assets/fonts/FiraCode-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

/// Makes the fonts that come with the app known to the text system. They are found before
/// fonts of the same names installed on the Mac.
pub fn register(ts: &TextSystem) {
    if let Err(e) = ts.add_fonts(BUNDLED.iter().map(|&font| Cow::Borrowed(font)).collect()) {
        eprintln!("dv: the fonts that come with the app didn't load: {e}");
    }
}

/// How wide one character of `font` is at `size`, which every character of the code is
/// counted as.
pub fn char_width(ts: &TextSystem, font: CodeFont, size: f32) -> f32 {
    let id = ts.resolve_font(&gpui::font(font.family()));
    ts.advance(id, px(size), 'm').map(|a| f32::from(a.width)).unwrap_or(size * 0.602)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Metrics, code_font, set_metrics};
    use std::sync::Arc;

    /// The Mac's own text system, as the app has it (tests in windows have a stand-in).
    fn text_system() -> Arc<TextSystem> {
        let ts = Arc::new(TextSystem::new(Arc::new(gpui_platform_apple::AppleTextSystem::new())));
        register(&ts);
        ts
    }

    /// The glyphs `text` is drawn with in the code's font, and how wide they are.
    fn shaped(ts: &Arc<TextSystem>, font: CodeFont, ligatures: bool, text: &'static str) -> (Vec<gpui::GlyphId>, f32) {
        set_metrics(Metrics { font, ligatures, ..Metrics::new(14., 13., char_width(ts, font, 14.)) });
        let run = gpui::TextRun { len: text.len(), font: code_font(), ..Default::default() };
        let line = gpui::WindowTextSystem::new(ts.clone()).shape_line(text.into(), px(14.), &[run], None);
        (line.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| g.id)).collect(), f32::from(line.width))
    }

    #[test]
    fn every_font_is_found_by_its_name() {
        let ts = text_system();
        let found = |family: &str| ts.get_font_for_id(ts.resolve_font(&gpui::font(family.to_owned()))).map(|f| f.family.to_string());
        assert_ne!(found("No Such Mono").as_deref(), Some("No Such Mono"), "a font that isn't there is told apart");
        for f in CodeFont::ALL {
            assert_eq!(found(f.family()).as_deref(), Some(f.family()));
        }
    }

    #[test]
    fn the_code_is_measured_in_its_font() {
        let ts = text_system();
        // Menlo's advance is 1233/2048 em, Cascadia Code's 1200/2048.
        assert!((char_width(&ts, CodeFont::Menlo, 14.) - 14. * 1233. / 2048.).abs() < 0.01);
        assert!((char_width(&ts, CodeFont::CascadiaCode, 14.) - 14. * 1200. / 2048.).abs() < 0.01);
        // What is drawn is as wide as what the layout counts on.
        for f in CodeFont::ALL {
            let (_, width) = shaped(&ts, f, true, "fn main() {}");
            assert!((width - 12. * char_width(&ts, f, 14.)).abs() < 0.01, "{f:?}: {width}");
        }
    }

    #[test]
    fn ligatures_join_signs_where_the_font_has_them_and_keep_their_width() {
        let ts = text_system();
        for f in CodeFont::ALL {
            let (joined, joined_w) = shaped(&ts, f, true, "=> !==");
            let (plain, plain_w) = shaped(&ts, f, false, "=> !==");
            assert_eq!(joined != plain, f.has_ligatures(), "{f:?}: {joined:?} {plain:?}");
            assert!((joined_w - plain_w).abs() < 0.01 && (plain_w - 6. * char_width(&ts, f, 14.)).abs() < 0.01, "{f:?}: {joined_w} {plain_w}");
        }
    }

    #[test]
    fn a_font_is_saved_by_its_family() {
        for font in CodeFont::ALL {
            assert_eq!(serde_json::to_string(&font).unwrap(), format!("\"{}\"", font.family()));
            assert_eq!(serde_json::from_str::<CodeFont>(&format!("\"{}\"", font.family())).unwrap(), font);
        }
    }

    #[test]
    fn only_the_fonts_that_come_with_the_app_have_ligatures() {
        let with: Vec<_> = CodeFont::ALL.into_iter().filter(|f| f.has_ligatures()).map(CodeFont::family).collect();
        assert_eq!(with, ["Cascadia Code", "Fira Code", "JetBrains Mono"]);
    }
}

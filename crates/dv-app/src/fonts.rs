//! The fonts code can be shown in: the monospaced ones that are installed, three with ligatures that
//! come with the app, and those whose files the user has added to it.

use gpui::{App, BorrowAppContext, FontFeatures, Global, TextSystem, px};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

/// A font for the code: its family, which is also its name in `settings.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeFont(&'static str);

impl CodeFont {
    pub const CASCADIA_CODE: CodeFont = CodeFont("Cascadia Code");
    pub const FIRA_CODE: CodeFont = CodeFont("Fira Code");
    pub const JETBRAINS_MONO: CodeFont = CodeFont("JetBrains Mono");

    /// Those that come with the app.
    pub const BUNDLED: [CodeFont; 3] = [CodeFont::CASCADIA_CODE, CodeFont::FIRA_CODE, CodeFont::JETBRAINS_MONO];

    /// The one of that name, whether or not there is one. Names are kept for good: there are only as
    /// many as there are fonts.
    pub fn named(family: &str) -> CodeFont {
        static NAMES: Mutex<BTreeMap<String, &'static str>> = Mutex::new(BTreeMap::new());
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        CodeFont(names.entry(family.to_owned()).or_insert_with(|| family.to_owned().leak()))
    }

    pub fn family(self) -> &'static str {
        self.0
    }

    pub fn is_bundled(self) -> bool {
        CodeFont::BUNDLED.contains(&self)
    }

    /// Where in `added` the files are that the user has added of it. None for a name that can't be a
    /// folder's.
    fn folder(self, added: &Path) -> Option<PathBuf> {
        let mut parts = Path::new(self.0).components();
        let one = matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(name)), None) if name == self.0);
        (one && !self.0.starts_with('.')).then(|| added.join(self.0))
    }
}

impl Default for CodeFont {
    fn default() -> CodeFont {
        crate::system::fonts().code()
    }
}

impl Serialize for CodeFont {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for CodeFont {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<CodeFont, D::Error> {
        let family = String::deserialize(from)?;
        if family.trim().is_empty() {
            return Err(serde::de::Error::custom("a font has a name"));
        }
        Ok(CodeFont::named(family.trim()))
    }
}

/// The files of [`CodeFont::BUNDLED`], under the SIL Open Font License (beside them, in
/// `assets/fonts`).
const BUNDLED: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/CascadiaCode-Regular.ttf"),
    include_bytes!("../assets/fonts/FiraCode-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

/// Makes the fonts that come with the app known to the text system. They are found before
/// fonts of the same names that are installed.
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

/// Fonts join signs by either of these, both on unless they are turned off.
pub static NO_LIGATURES: LazyLock<FontFeatures> = LazyLock::new(|| FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])));

/// What fonts with ligatures join, one or another of it.
const SIGNS: &str = "=> -> != !== == === <= >= && ||";

/// Whether `font` draws such as `=>` as one sign.
pub fn has_ligatures(ts: &Arc<TextSystem>, font: CodeFont) -> bool {
    let glyphs = |features: FontFeatures| -> Vec<_> {
        let run = gpui::TextRun { len: SIGNS.len(), font: gpui::Font { features, ..gpui::font(font.family()) }, ..Default::default() };
        let line = gpui::WindowTextSystem::new(ts.clone()).shape_line(SIGNS.into(), px(14.), &[run], None);
        line.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| g.id)).collect()
    };
    font.is_bundled() || glyphs(FontFeatures::default()) != glyphs(NO_LIGATURES.clone())
}

/// Whether the text system has `font`. One it doesn't have is drawn as any other of those.
pub fn is_there(ts: &TextSystem, font: CodeFont) -> bool {
    let id = |family: &'static str| ts.resolve_font(&gpui::font(family));
    font.is_bundled() || id(font.family()) != id("No font has this name")
}

/// `font`, or the one that code is in at first where there is no such font.
pub fn there_or_default(ts: &TextSystem, font: CodeFont) -> CodeFont {
    if font == CodeFont::default() || is_there(ts, font) { font } else { CodeFont::default() }
}

/// Whether all its characters are as wide as each other: code is laid out in columns.
fn is_monospaced(ts: &TextSystem, font: CodeFont) -> bool {
    let id = ts.resolve_font(&gpui::font(font.family()));
    let width = |ch| ts.advance(id, px(100.), ch).ok().map(|a| f32::from(a.width));
    // Most others are told by the first of these.
    let all = "iW".chars().chain(' '..='~');
    width('m').is_some_and(|m| m > 0. && all.into_iter().all(|ch| width(ch).is_some_and(|w| (w - m).abs() < 0.1)))
}

// ---- those to choose from ---------------------------------------------------------------

/// A font to choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub font: CodeFont,
    pub ligatures: bool,
    /// The app has files of it that the user has added.
    pub added: bool,
}

/// The fonts to choose from, as they were found last.
#[derive(Default)]
pub struct Faces {
    /// By name. None until they were looked for.
    pub all: Option<Vec<Face>>,
    /// How many times they were looked for: only the last one counts.
    looks: usize,
    /// The added ones that the text system has.
    read: HashSet<CodeFont>,
}

impl Global for Faces {}

/// Looks for the fonts there are. Not on the thread that draws: every one is opened for it, by a text
/// system of its own that goes with them.
pub fn look(cx: &mut App) {
    let look = cx.update_default_global(|here: &mut Faces, _| {
        here.looks += 1;
        here.looks
    });
    let dir = added_dir();
    cx.spawn(async move |cx| {
        crate::pause("fonts").await;
        let found = cx.background_executor().spawn(async move { find(&dir) }).await;
        cx.update(|cx| {
            if cx.default_global::<Faces>().looks != look {
                return;
            }
            // Their names are drawn in them.
            for face in found.iter().filter(|f| f.added) {
                read_added(face.font, cx);
            }
            cx.default_global::<Faces>().all = Some(found);
        });
    })
    .detach();
}

/// Every monospaced font, by name; `added` is where those of the user are.
fn find(added: &Path) -> Vec<Face> {
    let ts = Arc::new(TextSystem::new(crate::system::fonts().text_system()));
    register(&ts);
    let own: Vec<CodeFont> = std::fs::read_dir(added).into_iter().flatten().flatten().filter_map(|e| Some(CodeFont::named(e.file_name().to_str()?))).collect();
    let own: Vec<CodeFont> = own.into_iter().filter(|&font| give(&ts, added, font)).collect();
    // Names with a dot are the system's for itself.
    let named = ts.all_font_names().into_iter().filter(|n| !n.starts_with('.')).map(|n| CodeFont::named(&n));
    let mut all: Vec<CodeFont> = named.filter(|&f| is_there(&ts, f) && is_monospaced(&ts, f)).collect();
    all.sort_by_cached_key(|f| f.family().to_lowercase());
    all.dedup();
    all.into_iter().map(|font| Face { font, ligatures: has_ligatures(&ts, font), added: own.contains(&font) }).collect()
}

// ---- those of the user ------------------------------------------------------------------

/// The app's copies of the user's fonts: a folder for each family.
fn added_dir() -> PathBuf {
    crate::persist::dir().join("fonts")
}

/// Gives `ts` the files of `font` in `added`; whether there are any it can use.
fn give(ts: &TextSystem, added: &Path, font: CodeFont) -> bool {
    let files = font.folder(added).and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let files: Vec<Cow<'static, [u8]>> = files.filter(|p| is_font(p)).filter_map(|p| std::fs::read(p).ok()).map(Cow::Owned).collect();
    !files.is_empty() && ts.add_fonts(files).is_ok()
}

/// Makes `font` known to the app's text system, if it is one the user has added.
pub fn read_added(font: CodeFont, cx: &mut App) {
    if !cx.default_global::<Faces>().read.contains(&font) && give(&cx.text_system().clone(), &added_dir(), font) {
        cx.default_global::<Faces>().read.insert(font);
    }
}

/// Whether the file at `path` is named as a font's.
pub fn is_font(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["ttf", "otf", "ttc"].iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// The family a font's file says it is of.
fn family_of(file: &[u8]) -> Option<String> {
    use ttf_parser::{Face, Language, name_id};
    let face = Face::parse(file, 0).ok()?;
    // The second is of those with up to four styles, where a family has more.
    [name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY].into_iter().find_map(|id| {
        let names = || face.names().into_iter().filter(move |n| n.name_id == id && n.is_unicode());
        names().find(|n| n.language() == Language::English_UnitedStates).or_else(|| names().next())?.to_string()
    })
}

/// Keeps a copy of the font in the file at `from`.
pub fn import(from: &Path) -> Result<CodeFont, String> {
    /// The largest fonts have every character there is, in many styles.
    const MOST_BYTES: u64 = 256 << 20;
    let name = from.file_name().unwrap_or(from.as_os_str()).to_string_lossy().into_owned();
    let no_font = || format!("{name} isn't a font that can be used");
    let is = std::fs::metadata(from).map_err(|_| format!("Can't read {name}"))?;
    if !is.is_file() || is.len() > MOST_BYTES || !is_font(from) {
        return Err(no_font());
    }
    let file = std::fs::read(from).map_err(|_| format!("Can't read {name}"))?;
    let font = CodeFont::named(&family_of(&file).ok_or_else(no_font)?);
    let dir = font.folder(&added_dir()).ok_or_else(no_font)?;
    let ts = TextSystem::new(crate::system::fonts().text_system());
    ts.add_fonts(vec![Cow::Owned(file.clone())]).ok().filter(|()| is_there(&ts, font)).ok_or_else(no_font)?;
    if !is_monospaced(&ts, font) {
        return Err(format!("{} isn't monospaced", font.family()));
    }
    let kept = || -> std::io::Result<()> {
        dv_platform::files().create_private_folders(&dir)?;
        let part = dir.join(format!(".{name}.part"));
        std::fs::write(&part, &file)?;
        std::fs::rename(part, dir.join(&name))
    };
    kept().map_err(|e| format!("Can't keep the font: {e}"))?;
    Ok(font)
}

/// Another file of `font` was added: it is read with the others.
pub fn read_again(font: CodeFont, cx: &mut App) {
    cx.default_global::<Faces>().read.remove(&font);
    read_added(font, cx);
}

/// Deletes the app's files of `font`.
pub fn remove(font: CodeFont) {
    if let Some(Err(e)) = font.folder(&added_dir()).map(std::fs::remove_dir_all) {
        eprintln!("dv: can't remove {}: {e}", font.family());
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::theme::{Metrics, code_font, set_metrics};

    /// The system's own, as the app has it (tests in windows have a stand-in).
    fn text_system() -> Arc<TextSystem> {
        let ts = Arc::new(TextSystem::new(crate::system::fonts().text_system()));
        register(&ts);
        ts
    }

    /// Those every computer has that the app runs on.
    fn sure() -> Vec<CodeFont> {
        [CodeFont::default()].into_iter().chain(CodeFont::BUNDLED).collect()
    }

    /// The glyphs `text` is drawn with in the code's font, and how wide they are.
    fn shaped(ts: &Arc<TextSystem>, font: CodeFont, ligatures: bool, text: &'static str) -> (Vec<gpui::GlyphId>, f32) {
        set_metrics(Metrics { font, ligatures, ..Metrics::new(14., 13., char_width(ts, font, 14.)) });
        let run = gpui::TextRun { len: text.len(), font: code_font(), ..Default::default() };
        let line = gpui::WindowTextSystem::new(ts.clone()).shape_line(text.into(), px(14.), &[run], None);
        (line.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| g.id)).collect(), f32::from(line.width))
    }

    #[test]
    fn a_font_that_is_not_there_is_told_apart() {
        let ts = text_system();
        for f in sure() {
            assert_eq!(ts.get_font_for_id(ts.resolve_font(&gpui::font(f.family()))).map(|f| f.family.to_string()).as_deref(), Some(f.family()));
            assert!(is_there(&ts, f), "{f:?}");
            assert_eq!(there_or_default(&ts, f), f);
        }
        let none = CodeFont::named("No Such Mono");
        assert!(!is_there(&ts, none));
        assert_eq!(there_or_default(&ts, none), CodeFont::default());
    }

    #[test]
    fn the_code_is_measured_in_its_font() {
        let ts = text_system();
        // Of an em, by the font's own tables.
        assert!((char_width(&ts, CodeFont::CASCADIA_CODE, 14.) - 14. * 1200. / 2048.).abs() < 0.01);
        // What is drawn is as wide as what the layout counts on.
        for f in sure() {
            let (_, width) = shaped(&ts, f, true, "fn main() {}");
            assert!((width - 12. * char_width(&ts, f, 14.)).abs() < 0.01, "{f:?}: {width}");
        }
    }

    #[test]
    fn ligatures_join_signs_where_the_font_has_them_and_keep_their_width() {
        let ts = text_system();
        let empty = tempfile::tempdir().unwrap();
        for Face { font, ligatures, .. } in find(empty.path()) {
            let (joined, joined_w) = shaped(&ts, font, true, SIGNS);
            let (plain, plain_w) = shaped(&ts, font, false, SIGNS);
            assert_eq!(joined != plain, ligatures, "{font:?}: {joined:?} {plain:?}");
            assert!((joined_w - plain_w).abs() < 0.01 && (plain_w - SIGNS.len() as f32 * char_width(&ts, font, 14.)).abs() < 0.02, "{font:?}: {joined_w} {plain_w}");
        }
    }

    #[test]
    fn every_monospaced_font_is_offered_once_by_name() {
        let empty = tempfile::tempdir().unwrap();
        let all = find(empty.path());
        let names: Vec<_> = all.iter().map(|f| f.font.family()).collect();
        let mut sorted = names.clone();
        sorted.sort_by_key(|n| n.to_lowercase());
        sorted.dedup();
        assert_eq!(names, sorted);
        for f in sure() {
            assert!(all.iter().any(|face| face.font == f && !face.added && (face.ligatures || !f.is_bundled())), "{f:?} in {names:?}");
        }
        for other in ["Helvetica", "Times New Roman", "DejaVu Sans", "Liberation Serif"] {
            assert!(!names.contains(&other), "{other} isn't monospaced");
        }
    }

    #[test]
    fn a_font_is_saved_by_its_family() {
        for font in sure() {
            assert_eq!(serde_json::to_string(&font).unwrap(), format!("\"{}\"", font.family()));
            assert_eq!(serde_json::from_str::<CodeFont>(&format!("\"{}\"", font.family())).unwrap(), font);
        }
        assert!(serde_json::from_str::<CodeFont>("\" \"").is_err());
    }

    /// `file` with its family called `name`, which has to be as long as it was.
    pub fn renamed(file: &[u8], name: &str) -> Vec<u8> {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let was = family_of(file).unwrap();
        assert_eq!(was.len(), name.len());
        let mut out = file.to_vec();
        for (from, to) in [(wide(&was), wide(name)), (was.clone().into_bytes(), name.as_bytes().to_vec()), (was.replace(' ', "").into_bytes(), name.replace(' ', "").into_bytes())] {
            for at in 0..out.len() - from.len() {
                if out[at..].starts_with(&from) && from.len() == to.len() {
                    out[at..at + to.len()].copy_from_slice(&to);
                }
            }
        }
        out
    }

    #[test]
    fn a_file_is_added_by_the_family_it_says() {
        let (state, from) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        crate::persist::TEST_DIR.set(Some(state.path().to_owned()));
        let path = |name: &str| from.path().join(name);
        std::fs::write(path("Some.ttf"), renamed(BUNDLED[1], "Fine Code")).unwrap();
        std::fs::write(path("Text.ttf"), "not a font").unwrap();
        let fine = CodeFont::named("Fine Code");
        assert_eq!(import(&path("Some.ttf")), Ok(fine));
        assert_eq!(import(&path("Text.ttf")), Err("Text.ttf isn't a font that can be used".to_owned()));
        assert_eq!(import(&path("Gone.ttf")), Err("Can't read Gone.ttf".to_owned()));
        std::fs::create_dir(path("Folder.ttf")).unwrap();
        assert_eq!(import(&path("Folder.ttf")), Err("Folder.ttf isn't a font that can be used".to_owned()));
        let kept: Vec<_> = std::fs::read_dir(state.path().join("fonts/Fine Code")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(kept, ["Some.ttf"]);
        // It is the app's own copy that is used.
        std::fs::remove_file(path("Some.ttf")).unwrap();
        let ts = text_system();
        assert!(!is_there(&ts, fine));
        assert!(give(&ts, &added_dir(), fine) && is_there(&ts, fine));
        let listed = || find(&added_dir()).into_iter().find(|f| f.font == fine);
        assert_eq!(listed(), Some(Face { font: fine, ligatures: true, added: true }));
        remove(fine);
        assert_eq!(listed(), None);
        // A name from the settings stays within the folder.
        assert_eq!(CodeFont::named("../fonts").folder(&added_dir()), None);
        assert_eq!(CodeFont::named("/etc").folder(&added_dir()), None);
    }
}

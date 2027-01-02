//! The themes: what the app is made of in each, in dark and light. Besides its colours a theme says what
//! is behind the glass and behind the code, how round things are, how code is coloured and how a changed
//! line is marked. `theme.rs` derives every colour the interface uses from them.

use dv_core::highlight::Style;
use serde::{Deserialize, Serialize};

/// A theme, as `settings.json` names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorTheme {
    /// Clear glass over a picture, opaque code.
    #[default]
    Default,
    /// The picture goes on behind the code.
    Mural,
    /// Only what changed has colour.
    Spotlight,
}

impl ColorTheme {
    pub const ALL: [ColorTheme; 3] = [ColorTheme::Default, ColorTheme::Mural, ColorTheme::Spotlight];

    pub fn name(self) -> &'static str {
        match self {
            ColorTheme::Default => "Default",
            ColorTheme::Mural => "Mural",
            ColorTheme::Spotlight => "Spotlight",
        }
    }

    /// What sets it apart, under its name.
    pub fn about(self) -> &'static str {
        match self {
            ColorTheme::Default => "Code on a plain page",
            ColorTheme::Mural => "Code on the background",
            ColorTheme::Spotlight => "Only changes have color",
        }
    }

    pub fn roles(self, light: bool) -> &'static Roles {
        match (self, light) {
            (ColorTheme::Default, false) => &DEFAULT_DARK,
            (ColorTheme::Default, true) => &DEFAULT_LIGHT,
            (ColorTheme::Mural, false) => &MURAL_DARK,
            (ColorTheme::Mural, true) => &MURAL_LIGHT,
            (ColorTheme::Spotlight, false) => &SPOTLIGHT_DARK,
            (ColorTheme::Spotlight, true) => &SPOTLIGHT_LIGHT,
        }
    }
}

/// What is behind everything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Behind {
    /// The user's picture.
    #[default]
    Picture,
    /// The same without its colours.
    Grey,
    /// The same, and it goes on behind the code.
    Mural,
}

/// The colours of code (`0xRRGGBB`).
#[derive(Clone, Copy, Debug)]
pub struct Code {
    pub fg: u32,
    pub keyword: u32,
    pub string: u32,
    pub comment: u32,
    pub constant: u32,
    pub variable: u32,
    pub function: u32,
    pub tag: u32,
    pub quote: u32,
}

impl Code {
    pub fn of(&self, style: Style) -> u32 {
        match style {
            Style::Keyword => self.keyword,
            Style::String => self.string,
            Style::Comment => self.comment,
            Style::Constant => self.constant,
            Style::Variable => self.variable,
            Style::Function => self.function,
            Style::Tag => self.tag,
            Style::Quote => self.quote,
        }
    }
}

/// How changed lines are told from the others, besides their tint.
#[derive(Clone, Copy, Debug)]
pub struct Marks {
    /// The text of lines that didn't change, and of their comments, if not in the colours of code.
    pub unchanged: Option<[u32; 2]>,
    /// A line along their left edge.
    pub bar: bool,
}

const TINTED: Marks = Marks { unchanged: None, bar: false };

/// What a theme is made of besides its colours.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub behind: Behind,
    /// The most that a control and a surface are rounded by. None: as they are drawn.
    pub round: Option<[f32; 2]>,
    pub code: Code,
    pub marks: Marks,
}

/// The colors GitHub has for code (`--prettylights-syntax-*` of @primer/primitives 11).
const DEFAULT_CODE_DARK: Code = Code { fg: 0xf0f6fc, keyword: 0xff7b72, string: 0xa5d6ff, comment: 0x9198a1, constant: 0x79c0ff, variable: 0xffa657, function: 0xd2a8ff, tag: 0x7ee787, quote: 0x7ee787 };
const DEFAULT_CODE_LIGHT: Code = Code { fg: 0x1f2328, keyword: 0xcf222e, string: 0x0a3069, comment: 0x59636e, constant: 0x0550ae, variable: 0x953800, function: 0x6639ba, tag: 0x0550ae, quote: 0x116329 };

const fn glass(behind: Behind, code: Code) -> Look {
    Look { behind, round: None, code, marks: TINTED }
}

/// What a theme is made of, in one mode: `0xRRGGBB`, and `0xRRGGBBAA` where noted.
pub struct Roles {
    pub light: bool,
    // Surfaces.
    /// The title bar and the workspaces list.
    pub chrome: u32,
    /// Behind the diff's file cards.
    pub ground: u32,
    /// Behind code.
    pub base: u32,
    /// The comparison bar and the files panel.
    pub panel: u32,
    /// File headers and, in dark mode, buttons.
    pub raised: u32,
    pub popover: u32,
    // Lines: between areas, and around controls.
    pub border: u32,
    pub edge: u32,
    // Text, from the strongest to the faintest.
    pub fg: u32,
    pub fg_soft: u32,
    pub fg_dim: u32,
    /// Line numbers and glyphs.
    pub faint: u32,
    pub disabled: u32,
    /// The accent as text and icons, and as a fill under white.
    pub accent: u32,
    pub fill: u32,
    // Meanings.
    pub violet: u32,
    pub add: u32,
    pub del: u32,
    pub amber: u32,
    pub info: u32,
    /// What added and removed lines are tinted with.
    pub green: u32,
    pub red: u32,
    /// A selected row (RGBA).
    pub selection: u32,
    /// An added line, its number and its changed words (RGBA).
    pub add_line: [u32; 3],
    /// The same for a removed line.
    pub del_line: [u32; 3],
    pub look: Look,
}

const DEFAULT_DARK: Roles = Roles {
    light: false,
    chrome: 0x010409,
    ground: 0x010409,
    base: 0x0d1117,
    panel: 0x0d1117,
    raised: 0x151b23,
    popover: 0x151b23,
    border: 0x2b323b,
    edge: 0x3d444d,
    fg: 0xf0f6fc,
    fg_soft: 0xd1d7e0,
    fg_dim: 0x9198a1,
    faint: 0x8b939d,
    disabled: 0x656c76,
    accent: 0x4493f8,
    fill: 0x1f6feb,
    violet: 0xab7df8,
    add: 0x3fb950,
    del: 0xff6a61,
    amber: 0xd29922,
    info: 0x4493f8,
    green: 0x2ea043,
    red: 0xf85149,
    selection: 0x1f6feb42,
    add_line: [0x2ea04326, 0x2ea0433d, 0x2ea04366],
    del_line: [0xf851491c, 0xf8514938, 0xf8514966],
    look: glass(Behind::Picture, DEFAULT_CODE_DARK),
};

const DEFAULT_LIGHT: Roles = Roles {
    light: true,
    chrome: 0xf6f8fa,
    ground: 0xf6f8fa,
    base: 0xffffff,
    panel: 0xffffff,
    raised: 0xf6f8fa,
    popover: 0xffffff,
    border: 0xd1d9e0,
    edge: 0xc1cad3,
    fg: 0x1f2328,
    fg_soft: 0x343b43,
    fg_dim: 0x59636e,
    faint: 0x59636e,
    disabled: 0x818b98,
    accent: 0x0860ca,
    fill: 0x0969da,
    violet: 0x8250df,
    add: 0x13702f,
    del: 0xc01f2b,
    amber: 0x875800,
    info: 0x0860ca,
    green: 0x35c26d,
    red: 0xf44f62,
    selection: 0x0969da1a,
    add_line: [0xdafbe1ff, 0xaceebbff, 0xaceebbff],
    del_line: [0xffebe9ff, 0xffcecbff, 0xffcecbff],
    look: glass(Behind::Picture, DEFAULT_CODE_LIGHT),
};

/// The same of its high contrast themes, comments a little nearer to the rest: for code on a picture.
const CONTRAST_CODE_DARK: Code = Code { fg: 0xf6f9fd, keyword: 0xff9d97, string: 0xb4dbff, comment: 0xb7bec8, constant: 0x91cbff, variable: 0xffbf6b, function: 0xdfc0ff, tag: 0x8cf0a0, quote: 0x8cf0a0 };
const CONTRAST_CODE_LIGHT: Code = Code { fg: 0x0e1116, keyword: 0x9a0e1d, string: 0x032563, comment: 0x3f4650, constant: 0x023b95, variable: 0x6a2900, function: 0x5622b0, tag: 0x023b95, quote: 0x024c1a };

/// Changed lines hide most of the picture, for their tints to look the same all over it.
const MURAL_DARK: Roles = Roles {
    faint: 0xb0b7c0,
    fg_dim: 0xb0b7c0,
    add: 0x5fd873,
    del: 0xff8f86,
    accent: 0x78b4ff,
    amber: 0xe0a93a,
    info: 0x78b4ff,
    add_line: [0x153820b2, 0x184a28b8, DEFAULT_DARK.add_line[2]],
    del_line: [0x4d2122b8, 0x662728bc, DEFAULT_DARK.del_line[2]],
    look: glass(Behind::Mural, CONTRAST_CODE_DARK),
    ..DEFAULT_DARK
};
/// Changed lines are stronger than on a plain page: a light picture can be about as pale a green or a pink.
const MURAL_LIGHT: Roles = Roles {
    faint: 0x424a54,
    fg_dim: 0x424a54,
    add: 0x0a5a22,
    del: 0xa01421,
    accent: 0x0550ae,
    amber: 0x7a4f00,
    info: 0x0550ae,
    add_line: [0xc2f6ccff, 0x9fe8b0ff, 0x96e5a9ff],
    del_line: [0xffd0ceff, 0xffb7b3ff, 0xffafabff],
    look: glass(Behind::Mural, CONTRAST_CODE_LIGHT),
    ..DEFAULT_LIGHT
};

const SPOTLIGHT_DARK: Roles = Roles {
    light: false,
    chrome: 0x0a0a0b,
    ground: 0x0a0a0b,
    base: 0x0e0e10,
    panel: 0x121214,
    raised: 0x18181b,
    popover: 0x1a1a1d,
    border: 0x2a2a2e,
    edge: 0x3c3c42,
    fg: 0xededf0,
    fg_soft: 0xd2d2d8,
    fg_dim: 0xa2a2aa,
    faint: 0x80808a,
    disabled: 0x5c5c64,
    accent: 0xdcdce2,
    fill: 0x7c7c86,
    violet: 0xb9b9c4,
    add: 0x4fd07a,
    del: 0xff7a70,
    amber: 0xd6b36a,
    info: 0xb4b4bf,
    green: 0x36c26b,
    red: 0xf85149,
    selection: 0xffffff1f,
    add_line: [0x17402aff, 0x1e5c37ff, 0x246a40ff],
    del_line: [0x461c22ff, 0x6b252cff, 0x7a2d35ff],
    look: Look {
        behind: Behind::Grey,
        round: Some([8., 10.]),
        code: CONTRAST_CODE_DARK,
        marks: Marks { unchanged: Some([0x8b8b94, 0x7c7c85]), bar: true },
    },
};

const SPOTLIGHT_LIGHT: Roles = Roles {
    light: true,
    chrome: 0xd6d6d9,
    ground: 0xd6d6d9,
    base: 0xe6e6e8,
    panel: 0xefeff1,
    raised: 0xdfdfe2,
    popover: 0xf4f4f6,
    border: 0xc6c6ca,
    edge: 0xa9a9b0,
    fg: 0x1b1b1e,
    fg_soft: 0x37373c,
    fg_dim: 0x4e4e55,
    faint: 0x57575f,
    disabled: 0x8a8a92,
    accent: 0x2a2a2f,
    fill: 0x5f5f69,
    violet: 0x4a4a55,
    add: 0x0a5a22,
    del: 0xa01320,
    amber: 0x6e4600,
    info: 0x4a4a55,
    green: 0x22a04a,
    red: 0xe0454f,
    selection: 0x00000014,
    add_line: [0xf6fff8ff, 0xa6ecb9ff, 0x9fe9b4ff],
    del_line: [0xfff6f5ff, 0xffc4c0ff, 0xffc2beff],
    look: Look {
        behind: Behind::Grey,
        round: Some([8., 10.]),
        code: CONTRAST_CODE_LIGHT,
        marks: Marks { unchanged: Some([0x5c5c65, 0x63636c]), bar: true },
    },
};

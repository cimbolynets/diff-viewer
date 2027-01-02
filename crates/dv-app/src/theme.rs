//! Colors, fonts and sizes. Colours are made from the theme in effect (`themes.rs`).

use crate::fonts::CodeFont;
use crate::patterns::Clearness;
use crate::themes::{Behind, ColorTheme, Look, Roles};
use dv_core::highlight::Style;
use dv_core::model::{FileStatus, LineKind};
use gpui::{App, Hsla, px, rgb, rgba};
use gpui_component::{Theme, ThemeMode};

thread_local! {
    static ROLES: std::cell::Cell<&'static Roles> = std::cell::Cell::new(ColorTheme::Default.roles(false));
    /// How clear the light look is over the background shown.
    static CLEARNESS: std::cell::Cell<Clearness> = const { std::cell::Cell::new(Clearness::USUAL) };
}

/// The colours in effect (set with Kit's theme by [`set_mode`]).
fn roles() -> &'static Roles {
    ROLES.get()
}

/// What the theme in effect is made of besides its colours.
pub fn look() -> &'static Look {
    &roles().look
}

/// Whether light mode is in effect.
pub fn is_light() -> bool {
    roles().light
}

/// A level of the light look over the background shown (see [`Clearness::of`]).
pub fn level(steps: [f32; 3]) -> f32 {
    clearness().of(steps)
}

pub fn clearness() -> Clearness {
    CLEARNESS.get()
}

/// Makes the light look as clear as it is over another background, in Kit's colours too.
pub fn set_clearness(to: Clearness, cx: &mut App) {
    if CLEARNESS.replace(to) != to && cx.has_global::<Theme>() {
        Theme::update(cx, color_kit);
    }
}

/// A theme without Kit (tests: there's no App).
#[cfg(test)]
pub(crate) fn set_roles(theme: ColorTheme, light: bool) {
    ROLES.set(theme.roles(light));
}

/// A colour of the interface: `0xRRGGBB` (for [`c`]) or `0xRRGGBBAA` (for [`ca`]).
#[derive(Clone, Copy)]
pub enum Tone {
    /// The same in every theme.
    Fixed { dark: u32, light: u32 },
    /// Made from the theme's colours.
    Role(fn(&Roles) -> u32),
}

pub const fn t(dark: u32, light: u32) -> Tone {
    Tone::Fixed { dark, light }
}

pub const fn role(f: fn(&Roles) -> u32) -> Tone {
    Tone::Role(f)
}

impl Tone {
    /// The value in the theme in effect.
    pub fn get(self) -> u32 {
        self.of(roles())
    }

    pub fn of(self, r: &Roles) -> u32 {
        match self {
            Tone::Fixed { dark, light } => if r.light { light } else { dark },
            Tone::Role(f) => f(r),
        }
    }
}

/// `a` with `share` of `b`.
fn mix(a: u32, b: u32, share: f32) -> u32 {
    let ch = |s: u32| (((a >> s) & 0xff) as f32 * (1. - share) + ((b >> s) & 0xff) as f32 * share).round() as u32;
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// `0xRRGGBB` as `0xRRGGBBAA`.
fn alpha(x: u32, a: f32) -> u32 {
    x << 8 | (a * 255.).round() as u32
}

/// Words in the light look, so much darker the clearer it is.
fn inked(r: &Roles, color: u32, by: [f32; 3]) -> u32 {
    if r.light { mix(color, 0x000000, level(by)) } else { color }
}

/// The same for what is read on the picture itself, in a theme where code is.
fn inked_on_picture(r: &Roles, color: u32, by: [f32; 3]) -> u32 {
    if r.look.behind == Behind::Mural { inked(r, color, by) } else { color }
}

/// A mark (RGBA) on the picture itself: in the light look so many times as strong the clearer it is.
fn marked(r: &Roles, mark: u32, by: [f32; 3]) -> u32 {
    if r.light && r.look.behind == Behind::Mural { stronger(mark, level(by)) } else { mark }
}

fn stronger(rgba: u32, times: f32) -> u32 {
    rgba & !0xff | ((rgba & 0xff) as f32 * times).min(255.).round() as u32
}

/// What looks as the opaque `rgba` does over `ground` but hides only `share` of it, as far as there are
/// colours strong enough.
fn covering(rgba: u32, ground: u32, share: f32) -> u32 {
    let ch = |s: u32| ((((rgba >> (s + 8)) & 0xff) as f32 - ((ground >> s) & 0xff) as f32 * (1. - share)) / share).clamp(0., 255.).round() as u32;
    alpha(ch(16) << 16 | ch(8) << 8 | ch(0), share)
}

/// The accent washed over the code's background, opaque.
fn tint(r: &Roles, dark: f32, light: f32) -> u32 {
    mix(r.base, r.fill, if r.light { light } else { dark })
}

/// The accent, see-through.
fn wash(r: &Roles, dark: f32, light: f32) -> u32 {
    alpha(r.fill, if r.light { light } else { dark })
}

/// The accent washed over what code lies on (RGBA).
fn band(r: &Roles, dark: f32, light: f32) -> u32 {
    if r.look.behind == Behind::Mural { wash(r, dark * 1.25, light * 1.45) } else { alpha(tint(r, dark, light), 1.) }
}

/// The accent as text on its own wash.
fn strong(r: &Roles) -> u32 {
    if r.light { mix(r.accent, r.fg, 0.35) } else { mix(r.accent, 0xffffff, 0.6) }
}

fn on_head(r: &Roles, color: u32) -> u32 {
    inked(r, mix(color, r.fg, 0.45), INK)
}

/// White, so much of it.
fn white(by: [f32; 3]) -> u32 {
    alpha(0xffffff, level(by))
}

/// How much darker the light look's words are, by how clear it is: those with a colour of their own, what
/// marks lines of code, as their numbers do, and code itself.
const INK: [f32; 3] = [0., 0.15, 0.3];
const MARK_INK: [f32; 3] = [0., 0.15, 0.35];
const CODE_INK: [f32; 3] = [0., 0.08, 0.15];

fn plain_head(r: &Roles) -> u32 {
    if r.light { alpha(mix(r.chrome, r.fg, 0.02), 0.72) } else { alpha(mix(r.raised, r.fg, 0.045), 0.72) }
}

fn hovered(r: &Roles) -> u32 {
    mix(r.raised, r.fg, 0.05)
}

/// What [`c`] and [`ca`] take: a [`Tone`], or a value that is data (a repository's colour).
/// A bare literal doesn't compile: name it below, with both values.
pub trait Hex {
    fn hex(self) -> u32;
}

impl Hex for u32 {
    fn hex(self) -> u32 {
        self
    }
}

/// Never used: with two integer types to choose from, a bare literal in `c()` or `ca()` has
/// no type, so it doesn't compile (it would be dark-only).
impl Hex for u64 {
    fn hex(self) -> u32 {
        self as u32
    }
}

impl Hex for Tone {
    fn hex(self) -> u32 {
        self.get()
    }
}

/// The sRGB color of OKLCH lightness `l`, chroma `c` and hue `h` (in degrees): as colorful as it
/// can be up to `c`, at that lightness and hue.
pub fn oklch(l: f64, c: f64, h: f64) -> u32 {
    let linear = |c: f64| {
        let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
        let lms = [l + 0.3963377774 * a + 0.2158037573 * b, l - 0.1055613458 * a - 0.0638541728 * b, l - 0.0894841775 * a - 1.2914855480 * b].map(|v| v.powi(3));
        [
            4.0767416621 * lms[0] - 3.3077115913 * lms[1] + 0.2309699292 * lms[2],
            -1.2684380046 * lms[0] + 2.6097574011 * lms[1] - 0.3413193965 * lms[2],
            -0.0041960863 * lms[0] - 0.7034186147 * lms[1] + 1.7076147010 * lms[2],
        ]
    };
    let mut chroma = c;
    while chroma > 0. && linear(chroma).iter().any(|v| !(-1e-4..=1. + 1e-4).contains(v)) {
        chroma -= 0.002;
    }
    let encode = |v: f64| {
        let v = v.clamp(0., 1.);
        let s = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        (s * 255.).round() as u32
    };
    let [r, g, b] = linear(chroma.max(0.)).map(encode);
    r << 16 | g << 8 | b
}

pub fn c(x: impl Hex) -> Hsla {
    rgb(x.hex()).into()
}

/// `0xRRGGBBAA`.
pub fn ca(x: impl Hex) -> Hsla {
    rgba(x.hex()).into()
}

/// The interface's font.
pub fn ui_font() -> &'static str {
    crate::system::fonts().text()
}

/// The interface's monospace font: refs, hashes, counts. Code is in [`code_font`].
pub fn mono_font() -> &'static str {
    crate::system::fonts().mono()
}

// Surfaces.
pub const WINDOW_BG: Tone = role(|r| r.base);
pub const TITLE_BG: Tone = role(|r| r.chrome);
/// Floating panels: find bar, palettes, pickers, tooltips.
pub const POPOVER_BG: Tone = role(|r| r.popover);
pub const PANEL_BG: Tone = role(|r| r.panel);
pub const BORDER: Tone = role(|r| r.border);
pub const SELECTION: Tone = role(|r| marked(r, r.selection, [1., 1.15, 1.25]));

// Glass (RGBA): see `glass.rs`.
/// Over the blurred desktop, under everything.
pub const GROUND: Tone = role(|r| alpha(r.ground, 0.8));
/// The panels.
pub const SHEET: Tone = role(|r| if r.light { alpha(r.base, 0.5) } else { alpha(mix(r.panel, 0xffffff, 0.06), 0.5) });
/// Over what is behind the glass: in a panel, around a control, in what floats, in a message of a
/// failure, and in a bar with text.
pub const TINT_PANEL: Tone = role(|r| if r.light { alpha(r.base, 0.86) } else { alpha(r.panel, 0.85) });
/// Over what is behind the head of a card, which is told from its code: clear where that lies on the
/// picture, else near to plain.
pub const TINT_HEAD: Tone = role(|r| match r.look.behind {
    Behind::Mural if r.light => alpha(mix(r.base, r.fg, level([0.12, 0.2, 0.3])), level([0.3, 0.22, 0.2])),
    Behind::Mural => alpha(mix(r.base, r.fg, 0.12), 0.3),
    _ => plain_head(r),
});
/// The same without a picture, when all code is on a plain page.
pub const PLAIN_HEAD: Tone = role(plain_head);
pub const TINT_CAPSULE: Tone = role(|r| if r.light { alpha(r.base, level([0.3, 0.18, 0.12])) } else { alpha(r.panel, 0.3) });
pub const TINT_POPOVER: Tone = role(|r| alpha(r.popover, if r.light { level([0.48, 0.36, 0.3]) } else { 0.42 }));
pub const TINT_ALERT: Tone = role(|r| alpha(mix(r.popover, r.red, if r.light { 0.08 } else { 0.15 }), if r.light { 0.48 } else { 0.42 }));
pub const TINT_STRIP: Tone = role(|r| if r.light { alpha(r.base, level([0.44, 0.28, 0.2])) } else { alpha(r.panel, 0.42) });
/// The dark line around a pane.
pub const GLASS_LINE: Tone = t(0x00000066, 0x00000029);
/// The bright edge of a panel over the desktop, and of a tab.
pub const GLASS_EDGE: Tone = t(0xffffff1f, 0xffffffd9);
/// Around a tab that the next file takes, in dashes; and while the pointer is on it.
pub const TEMPORARY_EDGE: Tone = t(0xffffff4d, 0x1b293766);
pub const TEMPORARY_EDGE_HOVER: Tone = t(0xffffffb3, 0x1b2937cc);
pub const GLASS_SHINE: Tone = t(0xffffff24, 0xffffffe6);
pub const ROW_SHINE: Tone = t(0xffffff1a, 0xffffffb3);
pub const GLASS_BUTTON: Tone = role(|r| if r.light { white([0.6, 0.35, 0.28]) } else { 0xffffff17 });
pub const GLASS_BUTTON_EDGE: Tone = role(|r| if r.light { alpha(r.fg, 0.11) } else { 0xffffff21 });
/// The same on clear glass.
pub const CLEAR_BUTTON: Tone = role(|r| if r.light { white([0.25, 0.06, 0.04]) } else { 0xffffff08 });
pub const CLEAR_BUTTON_EDGE: Tone = role(|r| if r.light { alpha(r.fg, 0.07) } else { 0xffffff12 });
pub const GLASS_BUTTON_HOVER: Tone = t(0xffffff29, 0xfffffff2);
pub const GLASS_FIELD: Tone = role(|r| if r.light { white([0.55, 0.35, 0.28]) } else { 0x00000038 });
pub const GLASS_FIELD_EDGE: Tone = role(|r| if r.light { alpha(r.fg, 0.1) } else { 0xffffff1a });
/// A group of rows on a panel.
pub const GLASS_CARD: Tone = role(|r| if r.light { white([0.45, 0.2, 0.14]) } else { 0xffffff0a });
pub const GLASS_TRACK: Tone = t(0xffffff0a, 0x3649630f);
pub const GLASS_TRACK_EDGE: Tone = t(0xffffff0a, 0xffffff33);
/// A little separation for an inactive tab over a dark sky.
pub const TAB_WASH: Tone = t(0xffffff08, 0);
/// The repository of the active tab.
pub const TAB_REPO_ON: Tone = role(|r| if r.light { r.fg_soft } else { r.fg });
/// A selected segment or tab.
pub const GLASS_ON: Tone = role(|r| if r.light { white([0.95, 0.55, 0.48]) } else { 0xffffff22 });
/// Around a selected segment, which only its edge tells from clear glass that is light itself.
pub const SEGMENT_EDGE: Tone = role(|r| if r.light { alpha(r.fg, level([0., 0.1, 0.13])) } else { 0 });
pub const GLASS_KEY: Tone = role(|r| if r.light { white([0.55, 0.3, 0.24]) } else { 0xffffff14 });
pub const GLASS_KEY_EDGE: Tone = role(|r| if r.light { alpha(r.fg, 0.1) } else { 0xffffff1a });
/// Lines between things: on glass, on cards and in popovers.
pub const HAIRLINE: Tone = role(|r| alpha(r.fg, if r.light { level([0.1, 0.11, 0.13]) } else { 0.11 }));
/// The commit graph's line.
pub const RAIL: Tone = role(|r| alpha(r.fg, if r.light { 0.2 } else { 0.18 }));
pub const SHADOW_CONTROL: Tone = t(0x0000004d, 0x1b293724);
/// Under a button or a selected segment: it shows through a clear one.
pub const SHADOW_UNDER: Tone = role(|r| if r.light { alpha(0x1b2937, level([0.141, 0.06, 0.04])) } else { 0x0000004d });
pub const SHADOW_CARD: Tone = t(0x00000073, 0x1b293729);
pub const SHADOW_POPOVER: Tone = t(0x000000bf, 0x1b29374d);

// Text.
pub const FG: Tone = role(|r| r.fg);
/// Plain code.
pub const FG_CODE: Tone = role(|r| inked_on_picture(r, r.look.code.fg, CODE_INK));
pub const FG_MUTED: Tone = role(|r| inked(r, r.fg_soft, [0., 0., 0.25]));
pub const FG_DIM: Tone = role(|r| if r.light { mix(r.fg_dim, r.fg, level([0., 0.3, 0.5])) } else { r.fg_dim });
pub const FG_LINE_NO: Tone = role(|r| inked_on_picture(r, r.faint, CODE_INK));
/// What an empty field says.
pub const FG_PLACEHOLDER: Tone = role(|r| mix(r.fg_dim, r.base, if r.light { 0.22 } else { 0.32 }));
pub const FG_ADD: Tone = role(|r| inked(r, r.add, INK));
pub const FG_DEL: Tone = role(|r| inked(r, r.del, INK));
pub const FG_HIT_COUNT: Tone = role(|r| mix(r.amber, r.fg, 0.25));
pub const WIP: Tone = role(|r| inked(r, r.amber, INK));
/// Words in these colours on clear glass, where a bright part of the picture may be behind them.
pub const DEL_ON_CLEAR: Tone = role(|r| inked(r, mix(r.del, r.fg, 0.6), [0., 0.1, 0.3]));
pub const WIP_ON_CLEAR: Tone = role(|r| inked(r, mix(r.amber, r.fg, 0.6), [0., 0.1, 0.3]));
/// The same on the head of a card, which nothing but the glass lightens.
pub const ADD_ON_HEAD: Tone = role(|r| on_head(r, r.add));
pub const DEL_ON_HEAD: Tone = role(|r| on_head(r, r.del));
pub const WIP_ON_HEAD: Tone = role(|r| on_head(r, r.amber));
pub const RENAMED_ON_HEAD: Tone = role(|r| on_head(r, r.info));

// The diff.
/// A row on a card that the pointer is on.
pub const CARD_HOVER: Tone = role(hovered);
/// Selected text.
pub const SELECT_BG: Tone = role(|r| if r.look.behind == Behind::Mural { wash(r, 0.5, 0.3) } else { alpha(tint(r, 0.45, 0.22), 1.) });
/// What code lies on, in a card (RGBA). None where a picture is behind it: `glass::page`.
pub const PAGE: Tone = role(|r| if r.look.behind == Behind::Mural { 0 } else { alpha(r.base, 1.) });
/// The head of a hunk (RGBA).
pub const HUNK_BG: Tone = role(|r| band(r, 0.13, 0.07));
pub const HUNK_BORDER: Tone = role(|r| band(r, 0.22, 0.16));
pub const HUNK_GUTTER_BG: Tone = role(|r| band(r, 0.21, 0.13));
/// The empty side of a split row (RGBA).
pub const SPLIT_EMPTY_BG: Tone = t(0xffffff06, 0x1729420b);
pub const HUNK_FG: Tone = role(|r| inked_on_picture(r, mix(r.fg_dim, r.accent, 0.5), MARK_INK));
pub const CARD_BG: Tone = role(|r| r.base);

// Interaction.
pub const ACCENT: Tone = role(|r| r.fill);
/// White on [`ACCENT`]: check marks, switch knobs.
pub const ON_ACCENT: Tone = t(0xffffff, 0xffffff);
/// The icon on the white knob of a picture's swipe.
pub const ON_KNOB: Tone = t(0x1f2328, 0x1f2328);
/// Text in a selected segment, tab or row (brighter than [`FG`] in dark mode).
pub const FG_ON: Tone = role(|r| if r.light { r.fg } else { 0xffffff });
pub const INPUT_SELECTION: Tone = role(|r| wash(r, 0.4, 0.25));
pub const HOVER: Tone = role(|r| if r.light { marked(r, 0x14223a0f, [1., 1., 1.15]) } else { 0xffffff0f });
pub const HOVER_STRONG: Tone = t(0xffffff14, 0x14223a14);
/// Around a control the pointer is on: on some backgrounds a fill alone hardly shows.
pub const HOVER_EDGE: Tone = t(0xffffff59, 0x1b293766);
/// Transparent.
pub const CLEAR: Tone = t(0, 0);
/// Text and icons of an active filter or search scope.
pub const FG_ACTIVE: Tone = role(strong);
pub const ICON_ACTIVE: Tone = role(|r| r.accent);
pub const FG_DISABLED: Tone = role(|r| r.disabled);
/// Folder names in the tree.
pub const FG_FOLDER: Tone = role(|r| r.fg_soft);
/// Comparison ranges, the recent-comparison badge.
pub const FG_RANGE: Tone = role(|r| r.fg_soft);
/// An unchecked checkbox or radio's ring.
pub const CHECK_BORDER: Tone = role(|r| mix(r.faint, r.edge, 0.25));
pub const SWITCH_OFF: Tone = role(|r| if r.light { r.faint } else { r.edge });
pub const THUMB: Tone = t(0xffffff26, 0x26344694);
pub const THUMB_HOVER: Tone = t(0xffffff50, 0x263446bd);
pub const RESIZE_HOVER: Tone = role(|r| wash(r, 0.4, 0.25));
pub const PUSHED: Tone = role(|r| r.info);
pub const ERROR_FG: Tone = role(|r| r.del);
pub const ERROR_BORDER: Tone = role(|r| alpha(r.red, 0.35));
pub const TOAST_BG: Tone = role(|r| mix(r.popover, r.red, if r.light { 0.08 } else { 0.15 }));
pub const TOAST_BORDER: Tone = role(|r| alpha(r.red, 0.35));
pub const ACTIVE_SCOPE: Tone = role(|r| wash(r, 0.22, 0.13));
pub const ACTIVE_BORDER: Tone = role(|r| alpha(r.fill, 0.67));
pub const WORKTREE_ICON: Tone = role(|r| r.amber);
pub const BRANCH_ICON: Tone = role(|r| mix(r.fg_dim, r.info, 0.35));
pub const HEADER_SHADOW: Tone = t(0x000000c0, 0x14233830);
/// The local and remote parts of a compared ref, and their text.
pub const LOCAL_BG: Tone = role(|r| wash(r, 0.22, 0.11));
pub const LOCAL_FG: Tone = role(|r| inked(r, strong(r), [0., 0.25, 0.45]));
pub const REMOTE_BG: Tone = role(|r| alpha(r.violet, if r.light { 0.11 } else { 0.14 }));
pub const REMOTE_FG: Tone = role(|r| inked(r, mix(r.violet, r.fg, if r.light { 0.45 } else { 0.8 }), [0., 0.25, 0.45]));

// Review comments.
pub const NOTE_BG: Tone = role(|r| r.raised);
pub const NOTE_BORDER: Tone = role(|r| if r.light && r.look.behind == Behind::Mural { mix(r.edge, r.fg, level([0., 0.1, 0.18])) } else { r.edge });
/// The agent, and what it or the user resolved.
pub const AGENT: Tone = role(|r| if r.light { r.violet } else { mix(r.violet, 0x000000, 0.18) });
pub const RESOLVED: Tone = role(|r| r.violet);
pub const RESOLVED_FG: Tone = role(|r| mix(r.violet, r.fg, if r.light { 0.2 } else { 0.4 }));
/// An open comment in the side panel's list.
pub const LISTED_BG: Tone = t(0xffffff0e, 0xffffff80);
pub const LISTED_HOVER: Tone = t(0xffffff1a, 0x14223a0f);
/// Under a comment's number.
pub const NUMBER_BG: Tone = t(0xffffff17, 0x14223a14);
/// A comment whose lines changed, and the lines it was written on.
pub const OUTDATED_FG: Tone = role(|r| r.amber);
pub const OUTDATED_BG: Tone = role(|r| alpha(r.amber, if r.light { 0.13 } else { 0.18 }));
/// The frame of a file that only what is new is shown of, and its button's: as bright as the dark
/// mode's in the light one too, where the text's amber is brown. The button filled with it, and
/// pointed at.
pub const NEW_EDGE: Tone = role(|r| if r.light { mix(r.amber, 0xffb800, 0.7) } else { r.amber });
pub const ON_NEW: Tone = role(|r| if r.light { r.fg } else { r.base });
pub const NEW_HOVER: Tone = role(|r| alpha(r.amber, if r.light { 0.24 } else { 0.32 }));
pub const COMMENTED_BG: Tone = role(|r| alpha(r.amber, if r.light { 0.12 } else { 0.14 }));
pub const NOTE_COUNT: Tone = role(|r| r.accent);
pub const RULER_NOTE: Tone = role(|r| r.accent);
pub const CODE_SPAN_BG: Tone = role(|r| marked(r, alpha(r.fg, if r.light { 0.08 } else { 0.12 }), [1., 1., 1.1]));

/// Over the window behind the settings.
pub const SCRIM_SOFT: Tone = t(0x00000033, 0x11182726);

/// A repository's colour as shown: what's stored (`workspace.json`) identifies it in
/// both modes; light mode shows a darker shade. Unknown colours show as they are.
pub fn repo_display(stored: u32) -> u32 {
    const LIGHT: [(u32, u32); 8] = [
        (0x5aa9ff, 0x266bc0),
        (0xffb340, 0xa86108),
        (0xc49bff, 0x7c4dbb),
        (0x5fd17a, 0x23814c),
        (0xff8a80, 0xc1454e),
        (0x6bdfff, 0x00819e),
        (0xf2a7d6, 0xad437f),
        (0xd9c97c, 0x867109),
    ];
    if !is_light() {
        return stored;
    }
    LIGHT.iter().find(|(d, _)| *d == stored).map_or(stored, |(_, l)| *l)
}

// The thumb spans the diff marks, with a clearer outline while pointing or dragging.
pub const RULER_THUMB: Tone = t(0xffffff40, 0x1a304548);
pub const RULER_THUMB_HOVER: Tone = t(0xffffff68, 0x1a304568);
pub const RULER_EDGE: Tone = t(0xffffff90, 0x1a3045a8);
pub const RULER_EDGE_HOVER: Tone = t(0xffffffc8, 0x1a3045d0);
pub const RULER_ADD: Tone = role(|r| if r.light { alpha(r.green, 0.8) } else { alpha(r.add, 0.54) });
pub const RULER_DEL: Tone = role(|r| if r.light { alpha(r.red, 0.8) } else { alpha(r.del, 0.54) });
/// Matched characters in the command and file palettes.
pub const FUZZY_HIT: Tone = role(|r| if r.light { r.accent } else { 0xffffff });
/// The current search match's edge stripe and its ruler mark.
pub const MATCH_EDGE: Tone = t(0xff9f0a, 0xc06300);
pub const HUNK_HOVER: Tone = role(|r| band(r, 0.34, 0.22));

/// In the outline of the name gone to.
pub const LANDED_BG: Tone = role(|r| if r.light { marked(r, 0xffbc0028, [1., 1., 1.3]) } else { 0xffb3401f });
pub const MATCH_BG: Tone = role(|r| if r.light { marked(r, 0xffbc005c, [1., 1.15, 1.4]) } else { 0xff9f0a6b });
pub const MATCH_CURRENT_BG: Tone = t(0xff9f0aff, 0xffae32ff);
pub const MATCH_CURRENT_FG: Tone = t(0x1a1a1a, 0x332000);
pub const RESULT_MATCH_BG: Tone = t(0xffb340, 0xffd16a);

pub const TITLE_BAR_H: f32 = 48.;
/// Its controls and the gap above them.
pub const COMPARE_BAR_H: f32 = 38.;
/// From its controls to the diff.
pub const UNDER_COMPARE_BAR: f32 = 16.;
pub const STATUS_BAR_H: f32 = 26.;
/// Between the panels and the status bar.
pub const PANEL_FOOT: f32 = 4.;

/// The code's font and the sizes that follow the font settings, shared by layout and
/// rendering. Set by `settings::apply`; read with [`metrics`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub font: CodeFont,
    /// Whether the font draws such as `=>` as one sign, where it can.
    pub ligatures: bool,
    /// The diff's text size.
    pub code: f32,
    /// Width of one character of the diff's font.
    pub char_w: f32,
    /// A diff line's height.
    pub line_h: f32,
    pub hunk_h: f32,
    /// A file header's height (its text follows the interface size).
    pub file_h: f32,
    /// One line-number column.
    pub gutter_w: f32,
    /// The +/− column.
    pub sign_w: f32,
    /// Interface text scale: 1 at 13 pt.
    pub ui: f32,
    /// How many pixels of the screen one of the app's is: at 1.25, say, few lengths are whole ones.
    pub scale: f32,
}

impl Metrics {
    pub fn new(code: f32, ui_font: f32, char_w: f32) -> Metrics {
        let line_h = (code * 5. / 3.).round();
        let ui = ui_font / 13.;
        Metrics {
            font: CodeFont::default(),
            ligatures: true,
            code,
            char_w,
            line_h,
            hunk_h: (line_h + 6.).max(22.),
            file_h: (38. * ui).round(),
            gutter_w: (char_w * 5. + 8.).round(),
            sign_w: (char_w * 2. + 5.5).round(),
            ui,
            scale: 1.,
        }
    }

    /// On a screen with `scale`.
    pub fn on_screen(self, scale: f32) -> Metrics {
        let snap = |v| snap_at(v, scale);
        Metrics {
            line_h: snap(self.line_h),
            hunk_h: snap(self.hunk_h),
            file_h: snap(self.file_h),
            gutter_w: snap(self.gutter_w),
            sign_w: snap(self.sign_w),
            scale,
            ..self
        }
    }
}

/// `v` in whole pixels of the screen, as GPUI rounds each length that it lays out. What is put together
/// of others, or measured to fit in one, has to be of such: else rows leave a line between them, and a
/// text is wrapped that was to fit.
pub fn snap(v: f32) -> f32 {
    snap_at(v, metrics().scale)
}

pub fn snap_at(v: f32, scale: f32) -> f32 {
    // Half a pixel that is off by a rounding error is half a pixel, as it is for the window.
    ((v * scale).abs() - 0.5 - 1. / 64.).ceil().copysign(v) / scale
}

/// The least whole pixels of the screen that `v` fits in.
pub fn snap_up(v: f32) -> f32 {
    let scale = metrics().scale;
    (v * scale).ceil() / scale
}

/// The most whole pixels of the screen that fit in `v`.
pub fn snap_down(v: f32) -> f32 {
    let scale = metrics().scale;
    // What was whole can be a little less since.
    (v * scale + 0.01).floor() / scale
}

/// How thick a line of one pixel is.
pub fn hairline_w() -> f32 {
    snap(1.)
}

impl Default for Metrics {
    fn default() -> Metrics {
        // Menlo's advance is 0.602 em.
        Metrics::new(12., 13., 12. * 0.60205)
    }
}

thread_local! {
    static METRICS: std::cell::Cell<Metrics> = std::cell::Cell::new(Metrics::default());
}

pub fn metrics() -> Metrics {
    METRICS.get()
}

pub fn set_metrics(m: Metrics) {
    METRICS.set(m);
}

/// The font code is drawn in, its ligatures off when the setting says so.
pub fn code_font() -> gpui::Font {
    let m = metrics();
    font_with(m.font, m.ligatures)
}

pub fn font_with(font: CodeFont, ligatures: bool) -> gpui::Font {
    gpui::Font {
        features: if ligatures { gpui::FontFeatures::default() } else { crate::fonts::NO_LIGATURES.clone() },
        ..gpui::font(font.family())
    }
}

/// Text in the code's font ([`code_font`]); its weight and slant are left as they are.
pub trait CodeText: gpui::Styled + Sized {
    fn in_code_font(self) -> Self {
        let font = code_font();
        self.font_family(font.family).font_features(font.features)
    }
}

impl<T: gpui::Styled> CodeText for T {}

/// The corners of a surface, or of a row or a card on one, that are `r` as they are drawn.
pub fn radius(r: f32) -> gpui::Pixels {
    px(look().round.map_or(r, |[_, most]| r.min(most)))
}

/// Those of a control, which is round unless the theme says otherwise.
pub fn control_radius() -> gpui::Pixels {
    px(look().round.map_or(9999., |[most, _]| most))
}

pub trait Shaped: gpui::Styled + Sized {
    /// With a control's corners.
    fn rounded_control(self) -> Self {
        self.rounded(control_radius())
    }
}

impl<T: gpui::Styled> Shaped for T {}

/// An interface length (designed at 13 pt), such as a list row's height, scaled with the
/// interface font size.
pub fn ux(v: f32) -> f32 {
    snap((v * metrics().ui).round())
}

/// An interface text size (designed at 13 pt), scaled by the interface font-size setting.
pub fn tx(size: f32) -> gpui::Pixels {
    px((size * metrics().ui * 2.).round() / 2.)
}

/// Interface text: what a surface is about, its text, what is said beside that, and the smallest.
/// What an empty view says.
pub const HEADLINE: f32 = 16.;
pub const TITLE: f32 = 14.;
pub const TEXT: f32 = 13.;
pub const SECONDARY: f32 = 12.;
pub const SMALL: f32 = 11.;

/// File-kind glyphs: gray, so status keeps the only color.
pub const GLYPH: Tone = role(|r| r.faint);

pub const STATUS_ADDED: Tone = role(|r| r.add);
pub const STATUS_MODIFIED: Tone = role(|r| r.amber);
pub const STATUS_DELETED: Tone = role(|r| r.del);
pub const STATUS_RENAMED: Tone = role(|r| r.info);

/// [`status_color`], on the head of a card.
pub fn status_on_head(s: FileStatus) -> Tone {
    match s {
        FileStatus::Added => ADD_ON_HEAD,
        FileStatus::Modified => WIP_ON_HEAD,
        FileStatus::Deleted => DEL_ON_HEAD,
        FileStatus::Renamed | FileStatus::Copied => RENAMED_ON_HEAD,
    }
}

/// `0xRRGGBB`, in the theme in effect.
pub fn status_color(s: FileStatus) -> u32 {
    match s {
        FileStatus::Added => STATUS_ADDED,
        FileStatus::Modified => STATUS_MODIFIED,
        FileStatus::Deleted => STATUS_DELETED,
        FileStatus::Renamed | FileStatus::Copied => STATUS_RENAMED,
    }
    .get()
}

/// `0xRRGGBB`, in the theme in effect.
pub fn syntax(style: Style) -> u32 {
    inked_on_picture(roles(), look().code.of(style), CODE_INK)
}

/// The colours of a picture drawn on the code's background, by the names it has for them.
pub fn picture_colors() -> [(&'static str, String); 18] {
    let r = roles();
    let by_mode = |dark: f32, light: f32| if r.light { light } else { dark };
    let hex = |x: u32| format!("#{x:06x}");
    let ink = |dark, light| hex(mix(r.base, r.fg, by_mode(dark, light)));
    let code = |style| hex(mix(r.base, syntax(style), by_mode(0.72, 0.55)));
    [
        ("paper", ink(0.04, 0.)),
        ("head", ink(0.085, 0.035)),
        ("edge", ink(0.2, 0.16)),
        ("soft", ink(0.17, 0.13)),
        ("ink", ink(0.36, 0.26)),
        ("strong", ink(0.75, 0.6)),
        ("pointer", hex(r.fg)),
        ("accent", hex(r.accent)),
        ("selected", hex(tint(r, 0.4, 0.13))),
        ("keyword", code(Style::Keyword)),
        ("string", code(Style::String)),
        ("constant", code(Style::Constant)),
        ("function", code(Style::Function)),
        ("added", hex(STATUS_ADDED.get())),
        ("removed", hex(STATUS_DELETED.get())),
        ("changed", hex(STATUS_MODIFIED.get())),
        ("shade", by_mode(0.5, 0.14).to_string()),
        ("glow", by_mode(0.13, 0.1).to_string()),
    ]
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

/// The colour of a stretch of a diff's line (RGBA): what didn't change may have one of its own.
pub fn ink(kind: LineKind, run: &Run) -> u32 {
    let [text, comment] = match look().marks.unchanged {
        Some(inks) if !is_change(kind) && run.fg != MATCH_CURRENT_FG.get() << 8 | 0xff => inks,
        _ => return run.fg,
    };
    (if run.fg == syntax(Style::Comment) << 8 | 0xff { comment } else { text }) << 8 | 0xff
}

/// The line along a diff's line's left edge, in a theme that has one there (RGBA).
pub fn change_bar(kind: LineKind) -> Option<u32> {
    (look().marks.bar && is_change(kind)).then(|| line_colors(kind).sign_color << 8 | 0xff)
}

fn is_change(kind: LineKind) -> bool {
    matches!(kind, LineKind::Added | LineKind::Removed)
}

/// What is under an added or a removed line, under its number, and under the words of it that changed (RGBA).
/// On a picture they are see-through: in the light look by how clear that is.
pub fn tints(r: &Roles, added: bool, by: Clearness) -> [u32; 3] {
    let own = if added { r.add_line } else { r.del_line };
    if !r.light || r.look.behind != Behind::Mural {
        return own;
    }
    let [line, number, word] = own;
    // The other two lie on the line.
    let on_it = by.of([1., 0.3, 0.25]);
    [covering(line, 0xffffff, by.of([1., 0.45, 0.35])), covering(number, line >> 8, on_it), stronger(covering(word, line >> 8, on_it), by.of([1., 1.35, 1.55]))]
}

/// A line's colours, in the theme in effect.
pub fn line_colors(kind: LineKind) -> LineColors {
    let r = roles();
    let changed = |added: bool, color: u32, sign| {
        let [line, number, word] = tints(r, added, clearness());
        LineColors {
            bg: Some(line),
            gutter_bg: Some(number),
            number: inked_on_picture(r, mix(color, r.fg, 0.3), MARK_INK),
            sign_color: color,
            sign,
            emphasis: word,
        }
    };
    match kind {
        LineKind::Added => changed(true, r.add, "+"),
        LineKind::Removed => changed(false, r.del, "−"),
        LineKind::Context | LineKind::NoNewline => {
            LineColors { bg: None, gutter_bg: None, number: FG_LINE_NO.get(), sign_color: FG_LINE_NO.get(), sign: "", emphasis: 0 }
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

/// Splits `text` into runs: syntax color, word emphasis, search matches (sorted by start), the
/// selection, and the current match over them all. Every boundary is a char boundary.
pub fn runs(
    text: &str,
    spans: &[dv_core::highlight::Span],
    emphasis: &[[u32; 2]],
    emphasis_color: u32,
    matches: &[dv_core::Match],
    current: Option<dv_core::Match>,
    selected: Option<std::ops::Range<u32>>,
) -> Vec<Run> {
    let n = text.len() as u32;
    // A long line is shown cut: the matches past what shows have no part in it.
    let matches = &matches[..matches.partition_point(|m| m.start < n)];
    let mut cuts: Vec<u32> = Vec::with_capacity(spans.len() * 2 + matches.len() * 2 + 4);
    cuts.extend([0, n]);
    for s in spans {
        cuts.extend([s.start.min(n), s.end.min(n)]);
    }
    for r in emphasis {
        cuts.extend([r[0].min(n), r[1].min(n)]);
    }
    for m in matches {
        cuts.extend([m.start.min(n), m.end.min(n)]);
    }
    if let Some(r) = &selected {
        cuts.extend([r.start.min(n), r.end.min(n)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.retain(|&c| text.is_char_boundary(c as usize));
    let mut out: Vec<Run> = Vec::with_capacity(cuts.len());
    let (mut si, mut mi, mut ei) = (0, 0, 0);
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
            _ => FG_CODE.get() << 8 | 0xff,
        };
        while mi < matches.len() && matches[mi].end <= s {
            mi += 1;
        }
        while emphasis.get(ei).is_some_and(|r| r[1] <= s) {
            ei += 1;
        }
        let hit = matches.get(mi).filter(|m| m.start <= s && m.end >= e);
        let is_selected = selected.as_ref().is_some_and(|r| r.start <= s && e <= r.end);
        let bg = match hit {
            Some(m) if current == Some(*m) => {
                fg = MATCH_CURRENT_FG.get() << 8 | 0xff;
                Some(MATCH_CURRENT_BG.get())
            }
            _ if is_selected => Some(SELECT_BG.get()),
            Some(_) => Some(MATCH_BG.get()),
            None if emphasis.get(ei).is_some_and(|r| r[0] <= s && r[1] >= e) => Some(emphasis_color),
            None => None,
        };
        match out.last_mut() {
            Some(r) if r.fg == fg && r.bg == bg && r.end == s => r.end = e,
            _ => out.push(Run { start: s, end: e, fg, bg }),
        }
    }
    out
}

/// A theme in light or dark, with Kit's to match (our surfaces and fonts, so Kit controls
/// look like our own). `ui` and `code` are the font sizes.
pub fn set_mode(theme: ColorTheme, light: bool, ui: f32, code: f32, cx: &mut App) {
    let mode = if light { ThemeMode::Light } else { ThemeMode::Dark };
    ROLES.set(theme.roles(light));
    // Loading a mode resets Kit's colours and fonts: only when it changes.
    if !cx.has_global::<Theme>() || Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    Theme::update(cx, |t| {
        t.font_family = ui_font().into();
        t.font_size = px(ui);
        t.mono_font_family = mono_font().into();
        t.mono_font_size = px(code);
        color_kit(t);
        t.radius = radius(9.);
        t.window_radius = px(crate::system::frame().radius());
    });
    crate::glass::paint_kit_menus(cx);
}

fn color_kit(t: &mut Theme) {
    let k = &mut t.colors;
    // The window is see-through: the workspace paints its ground, Kit's root nothing.
    k.background = ca(CLEAR);
    k.foreground = c(FG);
    k.border = c(BORDER);
    k.input = c(BORDER);
    k.ring = c(ACCENT);
    k.muted_foreground = c(FG_DIM);
    k.popover = ca(TINT_POPOVER);
    k.popover_foreground = c(FG);
    k.list = c(PANEL_BG);
    k.list_hover = ca(HOVER);
    k.list_active = ca(SELECTION);
    k.accent = ca(HOVER_STRONG);
    k.accent_foreground = c(FG);
    k.selection = ca(INPUT_SELECTION);
    k.caret = c(FG);
    k.title_bar = c(TITLE_BG);
    k.title_bar_border = c(BORDER);
}

/// How far apart two colors look, in hundredths of OKLab: 2 can just be told side by side.
#[cfg(test)]
pub fn apart(a: u32, b: u32) -> f32 {
    let [a, b] = [a, b].map(|x| crate::patterns::to_lab([16, 8, 0].map(|s| crate::patterns::to_linear(((x >> s) & 0xff) as f32 / 255.))));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() * 100.
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::Match;

    #[test]
    fn oklch_is_srgb_within_its_gamut() {
        assert_eq!(oklch(0.75, 0.12, 255.), 0x79b1f9);
        assert_eq!(oklch(0.56, 0.13, 255.), 0x3a75bf);
        assert_eq!((oklch(1., 0., 0.), oklch(0., 0., 0.)), (0xffffff, 0x000000));
        // Too colorful for sRGB: as colorful as it can be there.
        assert_eq!(oklch(0.9, 0.4, 100.), 0xfbdf0a);
    }

    const STYLES: [Style; 8] = [
        Style::Keyword,
        Style::String,
        Style::Comment,
        Style::Constant,
        Style::Variable,
        Style::Function,
        Style::Tag,
        Style::Quote,
    ];
    const STATUSES: [FileStatus; 5] = [FileStatus::Added, FileStatus::Modified, FileStatus::Deleted, FileStatus::Renamed, FileStatus::Copied];

    const MODES: [bool; 2] = [false, true];

    /// Each theme in the dark look, and in the light one as clear as it is over any background.
    fn looks() -> impl Iterator<Item = (ColorTheme, bool, Clearness)> {
        let mut all: Vec<Clearness> = Vec::new();
        for clearness in crate::patterns::Pattern::LIGHT.map(|p| p.clearness()).into_iter().chain([Clearness::USUAL]) {
            if !all.contains(&clearness) {
                all.push(clearness);
            }
        }
        ColorTheme::ALL.into_iter().flat_map(move |t| all.clone().into_iter().map(move |by| (t, true, by)).chain([(t, false, Clearness::USUAL)]))
    }

    /// Puts a look in effect.
    fn set_look(theme: ColorTheme, light: bool, by: Clearness) {
        set_roles(theme, light);
        CLEARNESS.set(by);
    }

    /// Makes the light look as clear as it is over a pattern, or over an image.
    fn set_over(pattern: Option<crate::patterns::Pattern>) {
        CLEARNESS.set(pattern.map_or(Clearness::USUAL, |p| p.clearness()));
    }

    #[test]
    fn colours_follow_the_theme_and_the_mode() {
        set_roles(ColorTheme::Default, false);
        assert_eq!((WINDOW_BG.get(), FG.get(), status_color(FileStatus::Added)), (0x0d1117, 0xf0f6fc, 0x3fb950));
        assert_eq!(syntax(Style::Keyword), 0xff7b72);
        assert_eq!(line_colors(LineKind::Added).bg, Some(0x2ea04326));
        assert_eq!(c(FG), c(0xf0f6fc_u32));
        let colours = || -> Vec<u32> { STYLES.iter().map(|&s| syntax(s)).chain(STATUSES.iter().map(|&s| status_color(s))).collect() };
        let dark = colours();
        set_roles(ColorTheme::Default, true);
        for (d, l) in dark.iter().zip(&colours()) {
            assert_ne!(d, l);
        }
        assert_eq!((WINDOW_BG.get(), FG.get()), (0xffffff, 0x1f2328));
        assert_eq!(runs("x", &[], &[], 0, &[], None, None)[0].fg, 0x1f2328ff);
        set_roles(ColorTheme::Spotlight, true);
        assert_eq!((WINDOW_BG.get(), syntax(Style::Keyword)), (0xe6e6e8, 0x9a0e1d));
    }

    #[test]
    fn mixes_and_washes() {
        assert_eq!((mix(0x000000, 0xffffff, 0.5), mix(0x102030, 0xffffff, 0.), mix(0x102030, 0xff00ff, 1.)), (0x808080, 0x102030, 0xff00ff));
        assert_eq!((alpha(0x123456, 1.), alpha(0x123456, 0.5)), (0x123456ff, 0x12345680));
    }

    /// `0xRRGGBBAA` over an opaque `0xRRGGBB`.
    fn over(top: u32, under: u32) -> u32 {
        let a = (top & 0xff) as f32 / 255.;
        let ch = |v: u32, s: u32| (((v >> s) & 0xff) as f32 * a + ((under >> (s - 8)) & 0xff) as f32 * (1. - a)).round() as u32;
        ch(top, 24) << 16 | ch(top, 16) << 8 | ch(top, 8)
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let lum = |x: u32| {
            let ch = |s: u32| {
                let v = ((x >> s) & 0xff) as f32 / 255.;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// What code may lie on in the theme in effect: its page, or the darkest and the lightest of any
    /// picture that goes on behind it, in any hue.
    fn pages() -> Vec<u32> {
        if look().behind != Behind::Mural {
            return vec![WINDOW_BG.get()];
        }
        let (from, to, chroma) = crate::backdrop::behind_code(is_light(), clearness());
        let hues = (0..24).map(|i| i as f64 * 15.);
        hues.flat_map(|h| [from, to].map(|l| oklch(l.into(), chroma.into(), h))).collect()
    }

    #[test]
    fn code_is_readable_on_every_line_background() {
        let mut weak = Vec::new();
        for (theme, light, by) in looks() {
            set_look(theme, light, by);
            let mut check = |what: &str, text: u32, ground: u32, least: f32| {
                let got = contrast(text, ground);
                if got < least {
                    weak.push(format!("{theme:?} light={light}, {by:?}: {what} {text:06x} on {ground:06x}: {got:.2}"));
                }
            };
            for base in pages() {
                for kind in [LineKind::Context, LineKind::Added, LineKind::Removed] {
                    let l = line_colors(kind);
                    let ground = over(l.bg.unwrap_or(0), base);
                    for fg in STYLES.iter().map(|&s| syntax(s)).chain([FG_CODE.get()]) {
                        let run = Run { start: 0, end: 1, fg: fg << 8 | 0xff, bg: None };
                        check("code", ink(kind, &run) >> 8, ground, 4.5);
                        if kind != LineKind::Context {
                            // On its own changed words the default red is at 3.8 in light mode, the comments
                            // at 2.9 in dark.
                            check("a changed word", ink(kind, &run) >> 8, over(l.emphasis, ground), if light { 3.6 } else { 2.7 });
                        }
                    }
                    check("a cut line's note", FG_DIM.get(), ground, 4.);
                    check("a number", l.number, over(l.gutter_bg.unwrap_or(0), ground), 4.5);
                }
                check("a hunk's head", HUNK_FG.get(), over(HUNK_BG.get(), base), 4.5);
            }
        }
        assert!(weak.is_empty(), "{weak:#?}");
    }

    #[test]
    fn the_interface_is_readable_in_every_theme() {
        for (theme, light, by) in looks() {
            set_look(theme, light, by);
            let check = |what: &str, text: Tone, ground: u32, least: f32| {
                let got = contrast(text.get(), ground);
                assert!(got >= least, "{theme:?} light={light}, {by:?}: {what} {got:.2}");
            };
            check("the button of what is new", ON_NEW, NEW_EDGE.get(), 4.5);
            let (panel, chrome) = (PANEL_BG.get(), TITLE_BG.get());
            let rows = [panel, chrome].map(|g| over(SELECTION.get(), g));
            let grounds = [WINDOW_BG.get(), panel, chrome, CARD_HOVER.get(), POPOVER_BG.get(), rows[0], rows[1]];
            for g in grounds {
                for (what, text) in [
                    ("text", FG),
                    ("soft text", FG_MUTED),
                    ("dim text", FG_DIM),
                    ("added", FG_ADD),
                    ("deleted", FG_DEL),
                    ("modified", WIP),
                    ("renamed", STATUS_RENAMED),
                ] {
                    check(what, text, g, 4.5);
                }
                check("glyph", GLYPH, g, 3.);
                check("active icon", ICON_ACTIVE, g, 3.);
            }
            check("line number", FG_LINE_NO, WINDOW_BG.get(), 4.5);
            check("white on the accent", ON_ACCENT, ACCENT.get(), 3.);
            check("error", ERROR_FG, TOAST_BG.get(), 4.5);
            check("done", FG_ADD, POPOVER_BG.get(), 3.);
            for (what, text, wash) in [("active", FG_ACTIVE, ACTIVE_SCOPE), ("local", LOCAL_FG, LOCAL_BG), ("remote", REMOTE_FG, REMOTE_BG)] {
                check(what, text, over(wash.get(), panel), 4.5);
            }
            // Selected code, under its own colours.
            let least = if light { 3.6 } else { 2.5 };
            for (s, page) in STYLES.into_iter().flat_map(|s| pages().into_iter().map(move |page| (s, page))) {
                let got = contrast(syntax(s), over(SELECT_BG.get(), page));
                assert!(got >= least, "{theme:?} light={light}, {by:?}: selected {s:?} on {page:06x} {got:.2}");
            }
        }
    }

    /// The window is see-through: whatever is behind it, text stays readable. Blurred, a
    /// desktop is rarely all white under the dark look or all black under the light one.
    #[test]
    fn glass_is_readable_over_any_desktop() {
        let mut weak = Vec::new();
        for (theme, light, by) in looks() {
            set_look(theme, light, by);
            for (desktop, main, minor) in [(0x808080, 4.5, 4.5), (if light { 0x000000 } else { 0xffffff }, 4.5, 3.)] {
                let ground = over(GROUND.get(), desktop);
                let sheet = over(SHEET.get(), ground);
                let head = over(PLAIN_HEAD.get(), if look().behind == Behind::Mural { WINDOW_BG.get() } else { ground });
                let [on, button, track] = [GLASS_ON, GLASS_BUTTON, GLASS_TRACK].map(|g| over(g.get(), ground));
                for (what, text, behind, least) in [
                    ("text on a panel", FG, sheet, main),
                    ("text on a selected row", FG, over(SELECTION.get(), sheet), main),
                    ("a selected segment", FG_ON, on, main),
                    ("a button", FG, button, main),
                    ("soft text on a panel", FG_MUTED, sheet, main),
                    ("a segment", FG_MUTED, track, main),
                    ("dim text on the ground", FG_DIM, ground, minor),
                    ("dim text on a panel", FG_DIM, sheet, minor),
                    ("added", FG_ADD, sheet, minor),
                    ("deleted", FG_DEL, sheet, minor),
                    ("modified", WIP, sheet, minor),
                    ("a file's name", FG, head, main),
                    ("a file added", ADD_ON_HEAD, head, main),
                    ("a file deleted", DEL_ON_HEAD, head, main),
                    ("a file changed", WIP_ON_HEAD, head, main),
                    ("a file renamed", RENAMED_ON_HEAD, head, main),
                ] {
                    let got = contrast(text.get(), behind);
                    if got < least {
                        weak.push(format!("{theme:?} light={light}, {by:?}, over {desktop:06x}: {what} {got:.2}"));
                    }
                }
            }
        }
        assert!(weak.is_empty(), "{weak:#?}");
    }

    /// The darkest and then the lightest of each pattern for a look, and of any image, through
    /// glass.
    fn behind(light: bool) -> &'static [(Option<crate::patterns::Pattern>, u32)] {
        type Behind = Vec<(Option<crate::patterns::Pattern>, u32)>;
        static BEHIND: [std::sync::OnceLock<Behind>; 2] = [const { std::sync::OnceLock::new() }; 2];
        BEHIND[usize::from(light)].get_or_init(|| {
            let patterns = crate::backdrop::Background::patterns(light).iter().map(|&p| Some(p)).chain([None]);
            patterns.flat_map(|p| crate::backdrop::behind_glass(p, light).map(|end| (p, end))).collect()
        })
    }

    /// Whatever the background, pattern or image, text on the glass over it is readable.
    #[test]
    fn glass_is_readable_over_any_background() {
        let mut weak = Vec::new();
        for (theme, light) in ColorTheme::ALL.iter().flat_map(|&t| MODES.map(|l| (t, l))) {
            set_roles(theme, light);
            // Panels are of glass, or as what code lies on.
            let grounds = behind(light).iter().flat_map(|&(what, clear)| {
                set_over(what);
                match look().behind {
                    Behind::Mural => pages().into_iter().map(|page| (what, clear, page)).collect(),
                    _ => vec![(what, clear, over(TINT_PANEL.get(), clear))],
                }
            });
            for (what, clear, panel) in grounds {
                set_over(what);
                let head = over(TINT_HEAD.get(), clear);
                let [capsule, strip] = [TINT_CAPSULE, TINT_STRIP].map(|t| over(t.get(), clear));
                let [on, button, track] = [GLASS_ON, CLEAR_BUTTON, GLASS_TRACK].map(|g| over(g.get(), capsule));
                let [chip, segments] = [CLEAR_BUTTON, GLASS_TRACK].map(|g| over(g.get(), panel));
                let tab = over(TAB_WASH.get(), capsule);
                for (which, text, ground) in [
                    ("text on a panel", FG, panel),
                    ("a tinted tab's repository", FG_MUTED, tab),
                    ("a tinted tab's branch", FG, tab),
                    ("a tinted tab's temporary file", FG_MUTED, tab),
                    ("text on a selected row", FG, over(SELECTION.get(), panel)),
                    ("a tab", FG_MUTED, capsule),
                    ("a selected segment", FG_ON, on),
                    ("a button", FG, button),
                    ("a segment", FG_MUTED, track),
                    ("soft text on a panel", FG_MUTED, panel),
                    ("dim text on a panel", FG_DIM, panel),
                    ("a button's caption", FG_MUTED, button),
                    ("a tab's branch", FG, capsule),
                    ("a file added", ADD_ON_HEAD, head),
                    ("a file deleted", DEL_ON_HEAD, head),
                    ("a file changed", WIP_ON_HEAD, head),
                    ("a file renamed", RENAMED_ON_HEAD, head),
                    ("what a file is", FG, over(NUMBER_BG.get(), head)),
                    ("a file changed since it was viewed", FG, over(OUTDATED_BG.get(), head)),
                    ("the active tab's repository", TAB_REPO_ON, on),
                    ("a failed fetch", DEL_ON_CLEAR, button),
                    ("how many files aren't committed", WIP_ON_CLEAR, track),
                    ("the same, selected", FG_ON, over(GLASS_ON.get(), track)),
                    ("how far the base is behind", WIP_ON_CLEAR, button),
                    ("a local ref", LOCAL_FG, over(LOCAL_BG.get(), button)),
                    ("a remote ref", REMOTE_FG, over(REMOTE_BG.get(), button)),
                    ("what a button in a panel is", FG_MUTED, chip),
                    ("a field's icon in a panel", FG_DIM, over(GLASS_FIELD.get(), panel)),
                    ("a segment in a panel", FG_MUTED, segments),
                    ("a selected segment in a panel", FG_ON, over(GLASS_ON.get(), segments)),
                    ("a field in a panel", FG, over(GLASS_FIELD.get(), panel)),
                    ("a bar's text", FG_MUTED, strip),
                    ("a key in it", FG_MUTED, over(GLASS_KEY.get(), strip)),
                    ("added", FG_ADD, panel),
                    ("deleted", FG_DEL, panel),
                    ("modified", WIP, panel),
                ] {
                    let got = contrast(text.get(), ground);
                    if got < 4.5 {
                        weak.push(format!("{theme:?} light={light}, {what:?}: {which} {got:.2}"));
                    }
                }
                let close = contrast(FG_MUTED.get(), on);
                if close < 3. {
                    weak.push(format!("{theme:?} light={light}, {what:?}: the icon that closes the active tab {close:.2}"));
                }
            }
        }
        assert!(weak.is_empty(), "{weak:#?}");
    }

    /// Whatever is behind the glass that floats, text on it is readable: a line of code, an
    /// image in a preview, another dialog.
    #[test]
    fn glass_that_floats_is_readable_over_anything() {
        use crate::patterns::{Hold, hex};
        let mut weak = Vec::new();
        for (theme, light, by) in looks() {
            set_look(theme, light, by);
            for rgb in (0..8).map(|i| [i & 1, i >> 1 & 1, i >> 2].map(|v| v as f32)) {
                let [clear, regular] = [Hold::clear(light, by), Hold::regular(light, by)].map(|h| hex(h.of(rgb, light)));
                let (control, popover, alert) = (over(TINT_CAPSULE.get(), clear), over(TINT_POPOVER.get(), regular), over(TINT_ALERT.get(), regular));
                for (which, text, ground, least) in [
                    ("a control's icon", FG_MUTED, control, 4.5),
                    ("text in the find bar", FG, control, 4.5),
                    ("no results", DEL_ON_CLEAR, control, 4.5),
                    ("text in a dialog", FG, popover, 4.5),
                    ("soft text in a dialog", FG_MUTED, popover, 4.5),
                    ("dim text in a dialog", FG_DIM, popover, 4.5),
                    ("added", FG_ADD, popover, 4.5),
                    ("deleted", FG_DEL, popover, 4.5),
                    ("text on a selected row", FG, over(SELECTION.get(), popover), 4.5),
                    ("a message", FG, alert, 4.5),
                    ("its icon", ERROR_FG, alert, 3.),
                ] {
                    let got = contrast(text.get(), ground);
                    if got < least {
                        weak.push(format!("{theme:?} light={light}, {by:?}, {rgb:?}: {which} {got:.2}"));
                    }
                }
            }
        }
        assert!(weak.is_empty(), "{} of them: {weak:#?}", weak.len());
    }

    /// What a panel, the head of a card and the code of one lie on at a place of the background.
    fn surfaces(at: &crate::backdrop::Place) -> [u32; 3] {
        match look().behind {
            Behind::Mural => [at.page, over(TINT_HEAD.get(), at.glass), at.page],
            _ => [over(TINT_PANEL.get(), at.glass), over(TINT_HEAD.get(), at.glass), WINDOW_BG.get()],
        }
    }

    /// Wherever it is on any background, but for a few odd places: what has a ground of its own is told from
    /// what it lies on, as it is on a plain page.
    #[test]
    fn what_has_a_ground_of_its_own_stands_out() {
        let mut weak = Vec::new();
        for (theme, light) in ColorTheme::ALL.iter().flat_map(|&t| MODES.map(|l| (t, l))) {
            set_roles(theme, light);
            for (pattern, [panels, code]) in crate::backdrop::places(light, look().behind) {
                set_over(Some(pattern));
                let line = |kind| {
                    let l = line_colors(kind);
                    (l.bg.unwrap_or(0), l.gutter_bg.unwrap_or(0), l.emphasis)
                };
                let (add, del, band) = (line(LineKind::Added), line(LineKind::Removed), HUNK_BG.get());
                // Each is over the color before it; the least in the dark look, and in the light one.
                let on_code = [
                    ("the head of a hunk", vec![band], [6., 2.7]),
                    ("the line around it", vec![band, HUNK_BORDER.get()], [3.5, 3.5]),
                    ("its button", vec![band, HUNK_GUTTER_BG.get()], [3.5, 2.7]),
                    ("its button, pointed at", vec![band, HUNK_HOVER.get()], [6., 5.5]),
                    ("an added line", vec![add.0], [5.5, 4.]),
                    ("its number", vec![add.0, add.1], [4., 3.]),
                    ("its changed words", vec![add.0, add.2], [13., 7.]),
                    ("a removed line", vec![del.0], [5., 4.]),
                    ("its number", vec![del.0, del.1], [4., 3.]),
                    ("its changed words", vec![del.0, del.2], [12., 7.]),
                    ("selected text", vec![SELECT_BG.get()], [12., 9.]),
                    ("a match", vec![MATCH_BG.get()], [20., 7.]),
                    ("a place gone to", vec![LANDED_BG.get()], [7., 3.]),
                    ("the empty side of a split line", vec![SPLIT_EMPTY_BG.get()], [2., 2.]),
                    ("the line between the sides", vec![HAIRLINE.get()], [8.5, 5.5]),
                    ("the edge of a comment", vec![NOTE_BORDER.get() << 8 | 0xff], [13., 7.]),
                    ("a block of code in Markdown", vec![CODE_SPAN_BG.get()], [9.5, 4.]),
                ];
                let on_panel = [("the selected row", vec![SELECTION.get()], [8., 4.]), ("the row pointed at", vec![HOVER.get()], [4., 3.])];
                let mut check = |what: &str, least: [f32; 2], mut far: Vec<f32>| {
                    far.sort_unstable_by(f32::total_cmp);
                    // Mesa's sky is as pink as a removed line: there it is told by its number.
                    let least = if pattern == crate::patterns::Pattern::Mesa && what == "a removed line" { 1.5 } else { least[usize::from(light)] };
                    let got = far[far.len() / 50];
                    if got < least {
                        weak.push(format!("{theme:?} light={light}, {pattern:?}: {what} {got:.1}, not {least}"));
                    }
                };
                for (marks, places, on) in [(&on_code[..], &code, 2), (&on_panel[..], &panels, 0)] {
                    for (what, all, least) in marks {
                        let (last, under) = all.split_last().unwrap();
                        let far = |at| {
                            let ground = under.iter().fold(surfaces(at)[on], |g, &top| over(top, g));
                            apart(over(*last, ground), ground)
                        };
                        check(what, *least, places.iter().map(far).collect());
                    }
                }
                check("the head of a card", [4., 2.], code.iter().map(|at| apart(surfaces(at)[1], surfaces(at)[2])).collect());
                let listed = |at| [LISTED_HOVER, LISTED_BG].map(|t| over(t.get(), surfaces(at)[0]));
                check("a listed comment, pointed at", [2.5, 3.], panels.iter().map(listed).map(|[pointed, not]| apart(pointed, not)).collect());
            }
        }
        set_roles(ColorTheme::Default, false);
        assert!(weak.is_empty(), "{} of them: {weak:#?}", weak.len());
    }

    /// How far a surface is from being plain: its color at many places, as the distance between two is measured
    /// by [`apart`].
    fn uneven(all: &[u32]) -> f32 {
        let lab = |x: u32| crate::patterns::to_lab([16, 8, 0].map(|s| crate::patterns::to_linear(((x >> s) & 0xff) as f32 / 255.)));
        let all: Vec<_> = all.iter().map(|&x| lab(x)).collect();
        let mean: [f32; 3] = std::array::from_fn(|i| all.iter().map(|c| c[i]).sum::<f32>() / all.len() as f32);
        (all.iter().map(|c| (0..3).map(|i| (c[i] - mean[i]).powi(2)).sum::<f32>()).sum::<f32>() / all.len() as f32).sqrt() * 100.
    }

    /// The theme that has the background behind code shows the most of it, and the gray one the least.
    #[test]
    fn no_theme_shows_more_of_a_background_than_the_one_that_is_about_it() {
        let mut wrong = Vec::new();
        for light in MODES {
            let of = |theme| {
                set_roles(theme, light);
                let of = |(p, [panels, code]): (crate::patterns::Pattern, [Vec<crate::backdrop::Place>; 2])| {
                    set_over(Some(p));
                    (p, [(0, panels), (1, code)].map(|(what, places)| uneven(&places.iter().map(|at| surfaces(at)[what]).collect::<Vec<_>>())))
                };
                crate::backdrop::places(light, look().behind).into_iter().map(of).collect::<Vec<_>>()
            };
            let [mural, default, spotlight] = [ColorTheme::Mural, ColorTheme::Default, ColorTheme::Spotlight].map(of);
            for ((p, mural), (default, spotlight)) in mural.into_iter().zip(default.into_iter().zip(spotlight)) {
                for (i, what) in ["a panel", "the head of a card"].into_iter().enumerate() {
                    let (most, some, least) = (mural[i], default.1[i], spotlight.1[i]);
                    if some > 0.75 * most || least > 1.1 * some {
                        wrong.push(format!("light={light}, {p:?}: {what} {most:.1}, {some:.1} and {least:.1}"));
                    }
                }
            }
        }
        set_roles(ColorTheme::Default, false);
        assert!(wrong.is_empty(), "{} of them (Mural, Default and Spotlight): {wrong:#?}", wrong.len());
    }

    /// Over most backgrounds glass, and the page in a theme that has the background there, show about as much of
    /// them in the light look as in the dark one; what is selected, which is white there, at least half as much.
    #[test]
    fn the_light_look_is_about_as_clear_as_the_dark_one() {
        type Seen = fn(&crate::backdrop::Place) -> u32;
        let all: [(&str, Seen, f32); 6] = [
            ("a control", |at| over(TINT_CAPSULE.get(), at.glass), 0.9),
            ("a button", |at| over(CLEAR_BUTTON.get(), over(TINT_CAPSULE.get(), at.glass)), 0.9),
            ("a selected segment", |at| over(GLASS_ON.get(), over(TINT_CAPSULE.get(), at.glass)), 0.5),
            ("the bar at the bottom", |at| over(TINT_STRIP.get(), at.glass), 0.9),
            ("the head of a card", |at| surfaces(at)[1], 0.9),
            ("a page", |at| surfaces(at)[2], 0.8),
        ];
        for theme in ColorTheme::ALL {
            let all = &all[..if theme == ColorTheme::Mural { 6 } else { 4 }];
            // How much of a background is left, on average.
            let left = |light: bool| -> Vec<f32> {
                set_roles(theme, light);
                let usual: Vec<_> = crate::backdrop::places(light, look().behind).into_iter().filter(|(p, _)| p.clearness() == Clearness::USUAL).collect();
                let of = |seen: Seen| {
                    let of = |(p, [_, code]): &(crate::patterns::Pattern, [Vec<crate::backdrop::Place>; 2])| {
                        set_over(Some(*p));
                        uneven(&code.iter().map(seen).collect::<Vec<_>>()) / uneven(&code.iter().map(|at| at.sharp).collect::<Vec<_>>())
                    };
                    usual.iter().map(of).sum::<f32>() / usual.len() as f32
                };
                all.iter().map(|(_, seen, _)| of(*seen)).collect()
            };
            for ((what, _, least), (dark, light)) in all.iter().zip(left(false).into_iter().zip(left(true))) {
                assert!(light > least * dark, "{theme:?}: {what} shows {light:.2} of a background in the light look, {dark:.2} in the dark one");
            }
        }
        set_roles(ColorTheme::Default, false);
    }

    /// Whatever the background, what the pointer is on stands out from what it is not.
    #[test]
    fn what_is_hovered_stands_out_over_any_background() {
        let mut weak = Vec::new();
        for (theme, light) in ColorTheme::ALL.iter().flat_map(|&t| MODES.map(|l| (t, l))) {
            set_roles(theme, light);
            for &(p, clear) in behind(light) {
                set_over(p);
                let capsule = over(TINT_CAPSULE.get(), clear);
                let edge = contrast(over(HOVER_EDGE.get(), over(HOVER_STRONG.get(), capsule)), capsule);
                if edge < 2. {
                    weak.push(format!("{theme:?} light={light}, {p:?}: {edge:.2}"));
                }
            }
        }
        assert!(weak.is_empty(), "{} of them: {weak:#?}", weak.len());
    }

    #[test]
    fn repositories_keep_their_colour_and_light_shows_a_darker_shade() {
        set_roles(ColorTheme::Default, false);
        assert_eq!(repo_display(0x5aa9ff), 0x5aa9ff);
        set_roles(ColorTheme::Default, true);
        assert_eq!(repo_display(0x5aa9ff), 0x266bc0);
        assert_eq!(repo_display(0xd9c97c), 0x867109);
        assert_eq!(repo_display(0x123456), 0x123456);
    }

    #[test]
    fn runs_layer_matches_over_emphasis_and_mark_the_current_one() {
        let text = "let total = 1;";
        let m1 = Match { line: 0, start: 4, end: 9 };
        let rs = runs(text, &[], &[[4, 14]], 0x11, &[m1], Some(m1), None);
        assert_eq!(
            rs,
            vec![
                Run { start: 0, end: 4, fg: FG_CODE.get() << 8 | 0xff, bg: None },
                Run { start: 4, end: 9, fg: MATCH_CURRENT_FG.get() << 8 | 0xff, bg: Some(MATCH_CURRENT_BG.get()) },
                Run { start: 9, end: 14, fg: FG_CODE.get() << 8 | 0xff, bg: Some(0x11) },
            ]
        );
        let rs = runs(text, &[], &[], 0, &[m1], None, None);
        assert_eq!(rs[1].bg, Some(MATCH_BG.get()));
        // Selected, as what a search starts from is, the current one still looks like it.
        let rs = runs(text, &[], &[], 0, &[m1], Some(m1), Some(4..12));
        assert_eq!((rs[1].fg >> 8, rs[1].bg), (MATCH_CURRENT_FG.get(), Some(MATCH_CURRENT_BG.get())));
        assert_eq!((rs[2].start, rs[2].end, rs[2].bg), (9, 12, Some(SELECT_BG.get())));
    }

    #[test]
    fn runs_of_a_cut_line_go_by_the_matches_in_it() {
        // A minified line's first 1,000 bytes, with matches all along the line.
        let text = "ab".repeat(500);
        let all: Vec<Match> = (0..100_000u32).map(|i| Match { line: 0, start: 2 * i, end: 2 * i + 1 }).collect();
        let shown: Vec<Match> = all.iter().copied().filter(|m| m.start < 1000).collect();
        let spans = [dv_core::highlight::Span { start: 1, end: 7, style: dv_core::highlight::Style::Keyword }];
        let rs = runs(&text, &spans, &[[5, 9]], 0x11, &all, Some(all[3]), Some(10..13));
        assert_eq!(rs, runs(&text, &spans, &[[5, 9]], 0x11, &shown, Some(all[3]), Some(10..13)));
        assert_eq!((rs[0].start, rs[0].end, rs[0].bg), (0, 1, Some(MATCH_BG.get())));
        assert_eq!((rs[1].start, rs[1].end, rs[1].bg), (1, 2, None));
        assert_eq!(rs.last().map(|r| (r.start, r.end, r.bg)), Some((999, 1000, None)));
    }

    #[test]
    fn run_boundaries_respect_chars() {
        let text = "café ok";
        let m = Match { line: 0, start: 4, end: 7 }; // starts inside "é"
        for r in runs(text, &[], &[], 0, &[m], None, None) {
            assert!(text.is_char_boundary(r.start as usize) && text.is_char_boundary(r.end as usize));
        }
    }

    #[test]
    fn metrics_follow_the_font_sizes() {
        // The defaults reproduce the sizes the layout was designed with.
        let m = Metrics::new(12., 13., 7.2246);
        assert_eq!((m.line_h, m.hunk_h, m.file_h, m.gutter_w, m.sign_w, m.ui), (20., 26., 38., 44., 20., 1.));
        assert_eq!(Metrics::default(), m);
        let big = Metrics::new(16., 15., 9.633);
        assert_eq!((big.line_h, big.hunk_h, big.gutter_w), (27., 33., 56.));
        assert!(big.file_h > m.file_h && big.ui > 1.);
        let small = Metrics::new(9., 11., 5.418);
        assert_eq!((small.line_h, small.hunk_h), (15., 22.), "hunk headers keep room for their button");
    }
}

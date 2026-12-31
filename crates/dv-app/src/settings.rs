//! The settings in effect (a global every view reads), applying them, and the view that edits
//! them, over the window.

use crate::actions::{Dismiss, SETTINGS};
use crate::backdrop::{self, Background};
use crate::editor::{self, Installed};
use crate::system::editors;
use crate::fonts::CodeFont;
use crate::persist::{self, CODE_FONT_SIZES, SCROLL_SPEEDS, Settings, UI_FONT_SIZES};
use crate::glass;
use crate::language_servers as servers;
use crate::markdown::pictures::AT_ONCE;
use crate::review::app_icon;
use crate::theme::*;
use crate::themes::ColorTheme;
use crate::ui::{CONTROL_H, TAG_RADIUS, UNAVAILABLE, RowExt, TipExt, icon_button, inner_button, later, quiet_button, spinner, stepper, switch, tag};
use dv_core::highlight::Style;
use dv_navigation::servers::Known;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, FontFeatures, FontWeight, Global, HighlightStyle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText, Subscription, WeakEntity, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

impl Global for Settings {}

pub fn settings(cx: &App) -> Settings {
    cx.try_global::<Settings>().cloned().unwrap_or_default()
}

fn path() -> std::path::PathBuf {
    persist::dir().join("settings.json")
}

/// Reads `settings.json` and applies it.
pub fn init(cx: &mut App) {
    // The fonts the settings may choose, before they are measured.
    crate::fonts::register(cx.text_system());
    cx.set_reduce_motion(crate::system::desktop().reduce_motion());
    let s = Settings::load(&path());
    apply(&s, cx);
    cx.set_global(s);
}

/// Reads `settings.json` again (edits by hand count) and takes what it holds, if it can be
/// used: while it can't (an edit not finished, say), the settings stay as they are.
pub fn reread(cx: &mut App) {
    if let Some(on_disk) = Settings::read_again(&path())
        && on_disk != settings(cx)
    {
        take(on_disk, cx);
    }
}

/// Changes the settings, saves them and applies them everywhere: the change is made to what is
/// saved now (edited by hand since, say), not saved over it.
pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    reread(cx);
    let mut s = settings(cx);
    f(&mut s);
    let s = s.clamped();
    if s == settings(cx) {
        return;
    }
    if let Err(e) = s.save(&path()) {
        eprintln!("dv: can't save {}: {e}", path().display());
    }
    take(s, cx);
}

/// Makes `s` the settings, applied everywhere: what navigation was doing that it may not any
/// more stops, and servers that are run in another way now.
fn take(s: Settings, cx: &mut App) {
    let was = settings(cx).navigation;
    if was.allows_more_than(&s.navigation) {
        let stop = dv_navigation::cancel();
        cx.background_executor().spawn(async move { stop() }).detach();
    } else {
        for language in was.differs_in(&s.navigation) {
            let stop = dv_navigation::cancel_one(Some(&*language).filter(|l| *l != persist::Navigation::TYPESCRIPT));
            cx.background_executor().spawn(async move { stop() }).detach();
        }
    }
    // A program written in by hand may be one that wasn't looked at.
    let strange = Known::ALL.into_iter().any(|k| {
        let program = s.navigation.tuned(k.language()).program;
        program.is_some_and(|p| was.tuned(k.language()).program.as_ref() != Some(&p) && servers::programs(k, cx).iter().all(|f| f.program != p))
    });
    apply(&s, cx);
    cx.set_global(s);
    if strange && cx.has_global::<servers::Servers>() {
        servers::look_again(cx);
    }
    cx.refresh_windows();
}

/// Light or dark, from the setting or else the system; native window parts follow it.
fn apply_appearance(s: &Settings, cx: &mut App) {
    use gpui::WindowAppearance as W;
    use persist::Appearance;
    cx.set_window_appearance(match s.appearance {
        Appearance::System => None,
        Appearance::Light => Some(W::Light),
        Appearance::Dark => Some(W::Dark),
    });
    let light = match s.appearance {
        Appearance::Light => true,
        Appearance::Dark => false,
        Appearance::System => matches!(cx.window_appearance(), W::Light | W::VibrantLight),
    };
    crate::theme::set_mode(s.theme, light, s.ui_font_size, s.code_font_size, cx);
    backdrop::follow(s.background(light), light, cx);
}

/// A window's appearance changed: the system's, or ours being forced. Only following the
/// system has anything to do (each window reports it: only the first does it).
pub fn appearance_changed(cx: &mut App) {
    let s = settings(cx);
    if s.appearance != persist::Appearance::System {
        return;
    }
    let light = matches!(cx.window_appearance(), gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight);
    if light != is_light() {
        crate::theme::set_mode(s.theme, light, s.ui_font_size, s.code_font_size, cx);
        backdrop::follow(s.background(light), light, cx);
        cx.refresh_windows();
    }
}

/// Applies `s` to all that is drawn: colors, sizes, and how the wheel moves it.
fn apply(s: &Settings, cx: &mut App) {
    apply_appearance(s, cx);
    measure(s, metrics().scale, cx);
    crate::smooth::set_tuning(crate::smooth::Tuning { wheel_speed: s.scroll_speed, glide: s.smooth_scroll });
}

/// Sizes follow the font settings, on a screen with `scale`: measures the code's font and sets the
/// metrics.
fn measure(s: &Settings, scale: f32, cx: &App) {
    let char_w = crate::fonts::char_width(cx.text_system(), s.code_font, s.code_font_size);
    let m = Metrics { font: s.code_font, ligatures: s.ligatures, ..Metrics::new(s.code_font_size, s.ui_font_size, char_w) };
    set_metrics(m.on_screen(scale));
}

/// The window is on a screen with `scale`: all is laid out for it, as for other sizes of the text.
pub fn on_screen(scale: f32, cx: &mut App) {
    if metrics().scale != scale {
        let s = settings(cx);
        measure(&s, scale, cx);
        cx.set_global(s);
        cx.refresh_windows();
    }
}

/// The next value of `steps` above (`up`) or below `v`, within `range`.
fn step(v: f32, up: bool, steps: &[f32]) -> f32 {
    if up {
        steps.iter().copied().find(|&s| s > v + 0.001).unwrap_or(v)
    } else {
        steps.iter().rev().copied().find(|&s| s < v - 0.001).unwrap_or(v)
    }
}

/// The diff's text a size larger or smaller, or as it is without a setting (`None`).
pub fn step_text(up: Option<bool>, cx: &mut App) {
    update(cx, |s| {
        s.code_font_size = match up {
            Some(up) => step(s.code_font_size, up, &sizes(&CODE_FONT_SIZES)),
            None => Settings::default().code_font_size,
        }
    });
}

fn sizes(range: &std::ops::RangeInclusive<f32>) -> Vec<f32> {
    (*range.start() as i32..=*range.end() as i32).map(|v| v as f32).collect()
}

const SPEEDS: [f32; 9] = [0.5, 0.75, 1., 1.25, 1.5, 2., 2.5, 3., 4.];

/// What opens files.
#[derive(Clone, Debug, PartialEq)]
enum Opener {
    Default,
    App(String),
    Command,
}

impl Opener {
    fn of(s: &Settings) -> Opener {
        match (&s.editor_app, &s.editor) {
            (Some(id), _) => Opener::App(id.clone()),
            (None, Some(_)) => Opener::Command,
            (None, None) => Opener::Default,
        }
    }
}

/// The parts of the settings, one under the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Text,
    Reading,
    Editor,
    Navigation,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Appearance, Section::Text, Section::Reading, Section::Editor, Section::Navigation];

    fn title(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Text => "Text",
            Section::Reading => "Reading",
            Section::Editor => "Editor",
            Section::Navigation => "Code navigation",
        }
    }

    /// In scripts and tests, and in the names of its controls.
    pub fn id(self) -> &'static str {
        match self {
            Section::Appearance => "appearance",
            Section::Text => "text",
            Section::Reading => "reading",
            Section::Editor => "editor",
            Section::Navigation => "navigation",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Appearance => "palette",
            Section::Text => "type",
            Section::Reading => "book-open-text",
            Section::Editor => "square-arrow-out-up-right",
            Section::Navigation => "route",
        }
    }

    /// `s` with what is set here as it is by default. Languages and repositories aren't: they are
    /// lists that the user made.
    fn reset(self, s: &Settings) -> Settings {
        let (d, s) = (Settings::default(), s.clone());
        match self {
            Section::Appearance => Settings { appearance: d.appearance, theme: d.theme, background_light: d.background_light, background_dark: d.background_dark, ..s },
            Section::Text => Settings { code_font: d.code_font, ligatures: d.ligatures, code_font_size: d.code_font_size, ui_font_size: d.ui_font_size, ..s },
            Section::Reading => Settings { word_wrap: d.word_wrap, markdown_preview: d.markdown_preview, scroll_speed: d.scroll_speed, smooth_scroll: d.smooth_scroll, ..s },
            Section::Editor => Settings { editor: d.editor, editor_app: d.editor_app, ..s },
            Section::Navigation => s,
        }
    }
}

/// The way to a section picked at the side.
struct Glide {
    to: Section,
    from: f32,
    start: Instant,
}

const GLIDE: Duration = Duration::from_millis(260);
/// A section is the one looked at once its top is this near the view's.
const NEAR: f32 = 90.;

/// The settings were dismissed.
pub struct Closed;

impl EventEmitter<Closed> for SettingsView {}

/// The settings, over the window.
pub struct SettingsView {
    focus: FocusHandle,
    pub navigation: Entity<crate::navigation_settings::Pane>,
    pub scroll: gpui::ScrollHandle,
    /// Where each section starts in what scrolls, as drawn last.
    tops: Rc<[Cell<f32>; Section::ALL.len()]>,
    glide: Option<Glide>,
    /// How many rows of editors were drawn last.
    editor_rows: Cell<usize>,
    wheel_input: crate::smooth::Smooth,
    /// The command that opens files.
    editor: Entity<InputState>,
    /// The user's own backgrounds, and why the last one couldn't be added.
    images: Vec<String>,
    /// How many are being added.
    adding: usize,
    pub image_error: Option<SharedString>,
    /// The look whose background is being chosen (light or not): the one in effect, until the
    /// other is picked.
    look: bool,
    /// The look in effect when last drawn, and the one whose small pictures were asked for.
    in_effect: bool,
    thumbs: Option<bool>,
    _subs: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(workspace: WeakEntity<crate::workspace::Workspace>, window: &mut Window, cx: &mut Context<Self>) -> SettingsView {
        reread(cx);
        let current = settings(cx).editor.unwrap_or_default();
        let editor = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("zed {file}:{line}");
            s.set_value(current, window, cx);
            s
        });
        let subs = vec![
            cx.subscribe_in(&editor, window, |_, input, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let v = input.read(cx).value().trim().to_owned();
                    update(cx, |s| {
                        // Typing a command picks it.
                        if !v.is_empty() {
                            s.editor_app = None;
                        }
                        s.editor = (!v.is_empty()).then_some(v)
                    });
                }
            }),
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe_global::<Installed>(|_, cx| cx.notify()),
        ];
        // One may have been installed since they were looked for.
        servers::look_again(cx);
        editor::look(cx);
        SettingsView {
            focus: cx.focus_handle(),
            navigation: cx.new(|cx| crate::navigation_settings::Pane::new(workspace, window, cx)),
            scroll: gpui::ScrollHandle::new(),
            tops: Rc::new(std::array::from_fn(|i| Cell::new(if i == 0 { 0. } else { f32::MAX }))),
            glide: None,
            editor_rows: Cell::new(0),
            wheel_input: Default::default(),
            editor,
            images: backdrop::images(),
            adding: 0,
            image_error: None,
            look: is_light(),
            in_effect: is_light(),
            thumbs: None,
            _subs: subs,
        }
    }

    /// Goes to a section.
    pub fn show(&mut self, to: Section, cx: &mut Context<Self>) {
        self.wheel_input = Default::default();
        self.glide = Some(Glide { to, from: -f32::from(self.scroll.offset().y), start: Instant::now() });
        cx.notify();
    }

    /// The section that is looked at.
    pub fn shown(&self) -> Section {
        let y = -f32::from(self.scroll.offset().y);
        let near = |s: &Section| self.tops[*s as usize].get() <= y + NEAR;
        self.glide.as_ref().map(|g| g.to).or_else(|| Section::ALL.into_iter().rfind(near)).unwrap_or(Section::Appearance)
    }

    /// The wheel takes over from the way to a section.
    fn wheel(&mut self) -> Option<&mut crate::smooth::Smooth> {
        self.glide = None;
        Some(&mut self.wheel_input)
    }

    /// This frame's step of the way to a section.
    fn step_glide(&mut self, window: &mut Window, cx: &App) {
        let Some(g) = &self.glide else { return };
        let top = self.tops[g.to as usize].get();
        // Not laid out yet.
        if top == f32::MAX {
            return window.request_animation_frame();
        }
        let left = 1. - if cx.reduce_motion() { 1. } else { (g.start.elapsed().as_secs_f32() / GLIDE.as_secs_f32()).min(1.) };
        let to = top.min(f32::from(self.scroll.max_offset().y));
        self.scroll.set_offset(gpui::point(px(0.), px(-(to + (g.from - to) * left.powi(3)))));
        if left > 0. {
            window.request_animation_frame();
        } else {
            self.glide = None;
        }
    }

    /// Takes down where a section starts, as it is laid out.
    fn mark(&self, section: Section, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (tops, scroll, view) = (self.tops.clone(), self.scroll.clone(), cx.entity_id());
        let measure = move |at: gpui::Bounds<gpui::Pixels>, _: &mut Window, cx: &mut App| {
            let top = f32::from(at.top() - scroll.bounds().top() - scroll.offset().y);
            // Record every position for jumps, but only crossing the threshold
            // in shown() can change which section is highlighted.
            let previous = tops[section as usize].replace(top);
            let near = NEAR - f32::from(scroll.offset().y);
            if (previous <= near) != (top <= near) {
                cx.defer(move |cx| cx.notify(view));
            }
        };
        gpui::canvas(measure, |_, _, _, _| ()).absolute().inset_0()
    }

    /// Opens files with the command typed below, or lets the user type one.
    fn pick_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.editor.read(cx).value().trim().to_owned();
        if v.is_empty() {
            self.editor.update(cx, |s, cx| s.focus(window, cx));
        } else {
            update(cx, |s| (s.editor_app, s.editor) = (None, Some(v)));
        }
    }

    /// Asks for an app to open files with.
    fn pick_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) };
        let asked = crate::ui::ask_for_paths(options, window, cx);
        cx.spawn(async move |_, cx| {
            let Some(path) = asked.await.and_then(|paths| paths.into_iter().next()) else { return };
            let Some(app) = cx.background_executor().spawn(async move { editors().at(path) }).await else { return };
            cx.update(|cx| {
                update(cx, |s| s.editor_app = Some(app.id));
                editor::look(cx);
            });
        })
        .detach();
    }

    /// Asks for images to use as backgrounds.
    fn pick_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Add".into()) };
        let asked = crate::ui::ask_for_paths(options, window, cx);
        cx.spawn(async move |this, cx| {
            let Some(paths) = asked.await else { return };
            this.update(cx, |this, cx| this.add_images(paths, cx)).ok();
        })
        .detach();
    }

    /// Keeps copies of images as backgrounds, and shows the last one.
    pub fn add_images(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.image_error = None;
        let (light, count) = (self.look, paths.len());
        self.adding += count;
        cx.notify();
        cx.spawn(async move |this, cx| {
            crate::pause("images").await;
            let added = cx.background_executor().spawn(async move { paths.iter().map(|p| backdrop::import(p)).collect::<Vec<_>>() }).await;
            let new = added.iter().flatten().flat_map(|name| [true, false].map(|light| (Background::Image(name.clone()), light))).collect();
            cx.update(|cx| backdrop::draw_thumbs(new, AT_ONCE, cx)).await;
            this.update(cx, |this, cx| {
                for image in added {
                    match image {
                        Ok(name) => update(cx, |s| *s.background_mut(light) = Background::Image(name)),
                        Err(e) => this.image_error = Some(e.into()),
                    }
                }
                this.adding -= count;
                this.images = backdrop::images();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_image(&mut self, name: &str, cx: &mut Context<Self>) {
        update(cx, |s| {
            for light in [false, true] {
                if *s.background(light) == Background::Image(name.to_owned()) {
                    *s.background_mut(light) = Background::default_for(light);
                }
            }
        });
        backdrop::remove(name, cx);
        self.images = backdrop::images();
        cx.notify();
    }

    /// The backgrounds, as tiles.
    fn render_backgrounds(&self, s: &Settings, cx: &mut Context<Self>) -> impl IntoElement {
        let blank = || div().w_full().h(px(ux(54.))).flex().items_center().justify_center().rounded(px(TAG_RADIUS)).overflow_hidden();
        let glyph = |icon: Icon| blank().bg(ca(GLASS_TRACK)).text_color(c(FG_MUTED)).child(icon.size(px(20.)));
        let light = self.look;
        // Over a picture, or where one will be.
        let turning = |id: String| {
            let circle = div().p(px(5.)).rounded_full().bg(c(POPOVER_BG)).child(spinner());
            div().absolute().inset_0().flex().items_center().justify_center().child(later(id, circle))
        };
        let coming = backdrop::drawing(cx) && light == is_light();
        let mut tiles: Vec<AnyElement> = Vec::new();
        for b in backdrop::offered(light, &self.images) {
            let (id, name) = match &b {
                Background::Desktop => ("desktop".to_owned(), SharedString::from("Desktop")),
                Background::Pattern(p) => (format!("{p:?}").to_lowercase(), format!("{p:?}").into()),
                Background::Image(file) => (file.clone(), file.rsplit_once('.').map_or(file.as_str(), |(stem, _)| stem).to_owned().into()),
            };
            let picture = match (&b, backdrop::thumb(&b, light, cx)) {
                (Background::Desktop, _) => glyph(app_icon("app-window")),
                (_, Some(Some(i))) => blank().child(gpui::img(i).size_full().object_fit(gpui::ObjectFit::Cover).rounded(px(TAG_RADIUS))),
                (_, Some(None)) => blank().bg(ca(GLASS_TRACK)),
                (_, None) => blank().bg(ca(GLASS_TRACK)).relative().child(turning(format!("background-{id}-loading"))),
            };
            let on = *s.background(light) == b;
            let picture = picture.when(on && coming, |d| d.relative().child(turning("background-coming".into())));
            let own = match &b {
                Background::Image(file) => Some(file.clone()),
                _ => None,
            };
            let group: SharedString = format!("background-{id}").into();
            let tile = choice(group.clone(), picture, name, on).px(px(5.)).pt(px(5.)).pb(px(7.));
            tiles.push(
                tile.relative()
                    .group(group.clone())
                    .on_click(move |_: &ClickEvent, _, cx| update(cx, |s| *s.background_mut(light) = b.clone()))
                    .when_some(own, |d, file| {
                        let id: SharedString = format!("remove-{file}").into();
                        d.child(
                            inner_button(id.clone(), Icon::new(IconName::Close))
                                .debug_selector(move || id.to_string())
                                .absolute()
                                .top(px(8.))
                                .right(px(8.))
                                .bg(c(POPOVER_BG))
                                .text_color(c(FG))
                                .opacity(0.)
                                .group_hover(group, |s| s.opacity(1.))
                                .tip("Remove")
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_image(&file, cx);
                                })),
                        )
                    })
                    .into_any_element(),
            );
        }
        tiles.extend((0..self.adding).map(|n| {
            let picture = blank().bg(ca(GLASS_TRACK)).child(spinner());
            let tile = cell(format!("background-turning-{n}"), picture, name_label("Adding…", false).w_full().text_center()).px(px(5.)).pt(px(5.)).pb(px(7.));
            later(format!("background-adding-{n}"), tile).into_any_element()
        }));
        tiles.push(
            choice("background-add", glyph(Icon::new(IconName::Plus)), "Add image…", false)
                .px(px(5.))
                .pt(px(5.))
                .pb(px(7.))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_images(window, cx)))
                .into_any_element(),
        );
        self::tiles(5).children(tiles)
    }

    /// What can open files, as tiles.
    fn render_editors(&self, s: &Settings, cx: &mut Context<Self>) -> impl IntoElement {
        let on = Opener::of(s);
        let glyph = |name: &str| app_icon(name).size(px(24.)).text_color(c(FG_MUTED)).into_any_element();
        let mut tiles = vec![
            tile("editor-default", glyph("app-window"), "Default app", on == Opener::Default)
                .on_click(|_: &ClickEvent, _, cx| update(cx, |s| (s.editor_app, s.editor) = (None, None))),
        ];
        let installed = cx.try_global::<Installed>();
        for e in installed.iter().flat_map(|i| i.editors.iter().flatten()) {
            let icon = installed.and_then(|i| i.icons.get(&e.id)).cloned().flatten();
            let icon = icon.map_or_else(|| div().into_any_element(), |i| gpui::img(i).size(px(TILE_ICON)).into_any_element());
            let id = e.id.clone();
            tiles.push(
                tile(format!("editor-{id}"), icon, short_name(&e.name), on == Opener::App(id.clone()))
                    .on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.editor_app = Some(id.clone()))),
            );
        }
        if installed.is_some_and(|i| i.is_loading(s.editor_app.as_deref())) {
            let turning = div().size(px(TILE_ICON)).flex().items_center().justify_center().child(spinner());
            tiles.push(div().id("editors-coming").child(later("editors-loading", cell("editors-turning", turning, name_label("Loading…", false)))));
        }
        tiles.push(
            tile("editor-other", glyph("ellipsis"), "Other app…", false).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_other(window, cx))),
        );
        tiles.push(
            tile("editor-command", glyph("square-terminal"), "Command", on == Opener::Command)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_command(window, cx))),
        );
        let rows = tiles.len().div_ceil(EDITORS_IN_ROW.into());
        let more = rows as f32 - self.editor_rows.replace(rows) as f32;
        let at = self.scroll.offset();
        // What is read below them stays where it is.
        if more != 0. && self.tops[Section::Navigation as usize].get() <= NEAR - f32::from(at.y) {
            self.scroll.set_offset(gpui::point(at.x, at.y - px(more * (tile_h() + TILES_GAP))));
        }
        self::tiles(EDITORS_IN_ROW).children(tiles)
    }

    /// A section, under its heading.
    fn section(&self, section: Section, s: &Settings, cx: &Context<Self>) -> gpui::Div {
        let id = SharedString::from(format!("reset-{}", section.id()));
        let reset = (section.reset(s) != *s).then(|| {
            quiet_button(id.clone(), "Reset")
                .debug_selector(move || id.to_string())
                .h(px(24.))
                .px(px(10.))
                .text_size(tx(SECONDARY))
                .text_color(c(FG_DIM))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    update(cx, |s| *s = section.reset(s));
                    if section == Section::Editor {
                        this.editor.update(cx, |i, cx| i.set_value("", window, cx));
                    }
                }))
        });
        div().relative().pt(px(24.)).flex().flex_col().child(self.mark(section, cx)).child(
            div()
                .debug_selector(move || format!("section-{}", section.id()))
                .h(px(28.))
                .mb(px(8.))
                .px(px(4.))
                .flex()
                .items_center()
                .child(div().flex_1().text_size(tx(15.)).font_weight(FontWeight::SEMIBOLD).child(section.title()))
                .children(reset),
        )
    }

    fn render_appearance(&self, s: &Settings, cx: &mut Context<Self>) -> gpui::Div {
        use persist::Appearance;
        let mode = |a: Appearance, label: &'static str| {
            crate::ui::segment(SharedString::from(format!("appearance-{label}")), label, s.appearance == a, true).on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.appearance = a))
        };
        let look = |light: bool, id: &'static str, label: &'static str| {
            crate::ui::segment(SharedString::from(id), label, self.look == light, true)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.look = light;
                    cx.notify();
                }))
        };
        let looks = crate::ui::segments().child(look(true, "background-for-light", "In light")).child(look(false, "background-for-dark", "In dark"));
        let error = div().flex_1().min_w_0().text_size(tx(SMALL)).text_right().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(c(FG_DEL)).children(self.image_error.clone());
        let modes = crate::ui::segments().child(mode(Appearance::System, "System")).child(mode(Appearance::Light, "Light")).child(mode(Appearance::Dark, "Dark"));
        let backgrounds = self.render_backgrounds(s, cx).into_any_element();
        self.section(Section::Appearance, s, cx).child(card([
            row("Mode", modes).into_any_element(),
            block("Theme", div(), render_themes(s)).into_any_element(),
            block("Background", div().flex_1().min_w_0().flex().items_center().gap(px(12.)).child(error).child(looks), backgrounds).into_any_element(),
        ]))
    }

    fn render_text(&self, s: &Settings, cx: &Context<Self>) -> gpui::Div {
        let (code_steps, ui_steps) = (sizes(&CODE_FONT_SIZES), sizes(&UI_FONT_SIZES));
        // Kept, dimmed, with a font that has none: its value is there for the next one.
        let has = s.code_font.has_ligatures();
        let size = |id, v: f32, range: &std::ops::RangeInclusive<f32>, set: fn(&mut Settings, bool, &[f32]), steps: Vec<f32>| {
            stepper(id, format!("{v}"), [v > *range.start(), v < *range.end()], move |up, cx| update(cx, |s| set(s, up, &steps)))
        };
        self.section(Section::Text, s, cx).child(card([
            block("Code font", div(), render_code_fonts(s)).into_any_element(),
            row("Ligatures", switch("ligatures", s.ligatures, has, |cx| update(cx, |s| s.ligatures = !s.ligatures))).when(!has, |d| d.opacity(UNAVAILABLE)).into_any_element(),
            row("Code size", size("code", s.code_font_size, &CODE_FONT_SIZES, |s, up, steps| s.code_font_size = step(s.code_font_size, up, steps), code_steps)).into_any_element(),
            row("Interface size", size("ui", s.ui_font_size, &UI_FONT_SIZES, |s, up, steps| s.ui_font_size = step(s.ui_font_size, up, steps), ui_steps)).into_any_element(),
        ]))
    }

    fn render_reading(&self, s: &Settings, cx: &Context<Self>) -> gpui::Div {
        let speed = stepper(
            "speed",
            format!("{}×", (s.scroll_speed * 100.).round() / 100.),
            [s.scroll_speed > *SCROLL_SPEEDS.start(), s.scroll_speed < *SCROLL_SPEEDS.end()],
            |up, cx| update(cx, |s| s.scroll_speed = step(s.scroll_speed, up, &SPEEDS)),
        );
        self.section(Section::Reading, s, cx).child(card([
            row("Word wrap", switch("word-wrap", s.word_wrap, true, |cx| update(cx, |s| s.word_wrap = !s.word_wrap))).into_any_element(),
            row("Markdown as preview", switch("markdown-preview", s.markdown_preview, true, |cx| update(cx, |s| s.markdown_preview = !s.markdown_preview))).into_any_element(),
            row("Scroll speed", speed).into_any_element(),
            row("Smooth scrolling", switch("smooth-scroll", s.smooth_scroll, true, |cx| update(cx, |s| s.smooth_scroll = !s.smooth_scroll))).into_any_element(),
        ]))
    }

    fn render_editor(&self, s: &Settings, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let on = Opener::of(s) == Opener::Command;
        let command = crate::ui::text_field(&self.editor, window, cx).w(px(ux(320.))).when(!on, |d| d.opacity(0.6));
        let editors = self.render_editors(s, cx).into_any_element();
        self.section(Section::Editor, s, cx).child(card([block("Open files with", div(), editors).into_any_element(), row("Command", command).into_any_element()]))
    }

    /// What there is, to go to.
    fn render_side(&self, cx: &Context<Self>) -> gpui::Div {
        let shown = self.shown();
        let item = |section: Section| {
            let (on, id) = (section == shown, SharedString::from(format!("settings-{}", section.id())));
            div()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .h(px(ux(30.)))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(9.))
                .list_row(on)
                .text_size(tx(TEXT))
                .text_color(c(if on { FG } else { FG_MUTED }))
                .whitespace_nowrap()
                .child(app_icon(section.icon()).size(px(15.)).flex_none().text_color(c(if on { ICON_ACTIVE } else { FG_MUTED })))
                .child(section.title())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show(section, cx)))
        };
        div()
            .w(px(ux(SIDE_W)))
            .flex_none()
            .py(px(12.))
            .px(px(10.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .border_r_1()
            .border_color(ca(HAIRLINE))
            .children(Section::ALL.map(item))
    }
}

/// The list of sections.
const SIDE_W: f32 = 188.;

const TILE_ICON: f32 = 36.;
const TILE_PAD: f32 = 10.;
const TILES_GAP: f32 = 4.;
/// Between a tile's picture and its name.
const NAME_GAP: f32 = 6.;
const NAME_H: f32 = 14.;
const EDITORS_IN_ROW: u16 = 5;

/// How high the tile of an app is.
fn tile_h() -> f32 {
    2. * (1. + TILE_PAD) + TILE_ICON + NAME_GAP + f32::from(tx(NAME_H))
}

/// An app's name, as it fits under its icon.
fn short_name(name: &str) -> String {
    name.replace("Visual Studio Code", "VS Code").replace(" - ", " ")
}

/// The colour themes, as tiles.
fn render_themes(s: &Settings) -> impl IntoElement {
    let on = s.theme;
    tiles(5).children(ColorTheme::ALL.map(|t| {
        let id = format!("theme-{}", t.name().to_lowercase());
        choice(id, swatch(t), t.name(), on == t).on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.theme = t))
    }))
}

/// The fonts for the code, as tiles: each writes a line of code in its font, as the code would
/// be (its ligatures on or off); those that join signs say so.
fn render_code_fonts(s: &Settings) -> impl IntoElement {
    tiles(3).children(crate::system::fonts().code().iter().map(|&f| {
        let on = s.code_font == f;
        let id = format!("code-font-{}", f.family().to_lowercase().replace(' ', "-"));
        let label = div()
            .w_full()
            .flex()
            .justify_center()
            .items_center()
            .gap(px(6.))
            .child(name_label(f.family(), on).min_w_0())
            .when(f.has_ligatures(), |d| d.child(tag("ligatures", FG_DIM, NUMBER_BG)));
        choice_with(id, sample(f, s.ligatures), label, on).on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.code_font = f))
    }))
}

/// A font in small: two lines of code in it, in the code's colours. Its letters, the
/// characters a code font tells apart (`0O1lI`), and signs its ligatures join.
fn sample(font: CodeFont, ligatures: bool) -> gpui::Div {
    let color = |style: Style| HighlightStyle { color: Some(c(syntax(style))), ..HighlightStyle::default() };
    let (sign, string) = (color(Style::Keyword), color(Style::String));
    div()
        .w_full()
        .h(px(ux(52.)))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(ca(HAIRLINE))
        .bg(c(WINDOW_BG))
        .overflow_hidden()
        .whitespace_nowrap()
        .font_family(font.family())
        .font_features(if ligatures { FontFeatures::default() } else { FontFeatures::disable_ligatures() })
        .text_size(tx(15.))
        .line_height(tx(20.))
        .text_color(c(FG_CODE))
        .child(StyledText::new("let fig = \"0O1lI\"").with_highlights([(0..3, sign), (8..9, sign), (10..17, string)]))
        .child(StyledText::new("a => a !== b && c").with_highlights([(2..4, sign), (7..10, sign), (13..15, sign)]))
}

/// A theme in small, in the mode in effect: the window with an added and a removed line.
fn swatch(theme: ColorTheme) -> gpui::Div {
    let r = theme.roles(is_light());
    let bar = |w: f32, color: u32| div().h(px(3.)).w(gpui::relative(w)).rounded(px(1.5)).bg(c(color));
    let line = |bg: Option<u32>, w: f32, color: u32| {
        div().h(px(9.)).w_full().px(px(5.)).flex().items_center().when_some(bg, |d, bg| d.bg(ca(bg))).child(bar(w, color))
    };
    div()
        .w_full()
        .h(px(SWATCH_H))
        .flex()
        .rounded(px(5.))
        .border_1()
        .border_color(c(r.edge))
        .overflow_hidden()
        .child(
            div()
                .w(gpui::relative(0.3))
                .h_full()
                .px(px(4.))
                .pt(px(8.))
                .flex()
                .flex_col()
                .gap(px(5.))
                .bg(c(r.chrome))
                .child(bar(1., r.accent))
                .child(bar(0.8, r.faint))
                .child(bar(0.9, r.faint)),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .pt(px(5.))
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(c(r.border))
                .bg(c(r.base))
                .child(line(None, 0.6, r.fg_dim))
                .child(line(Some(r.del_line[2]), 0.8, r.del))
                .child(line(Some(r.add_line[2]), 0.9, r.add))
                .child(line(None, 0.4, r.fg_dim)),
        )
}

const SWATCH_H: f32 = 48.;

/// Something that can open files: its icon over its name.
fn tile(id: impl Into<SharedString>, icon: AnyElement, name: impl Into<SharedString>, on: bool) -> gpui::Stateful<gpui::Div> {
    let icon = div().size(px(TILE_ICON)).flex_none().flex().items_center().justify_center().child(icon);
    choice(id, icon, name, on).px(px(2.))
}

/// One of several to choose from: a picture over its name.
fn choice(id: impl Into<SharedString>, picture: gpui::Div, name: impl Into<SharedString>, on: bool) -> gpui::Stateful<gpui::Div> {
    choice_with(id, picture, name_label(name, on).w_full().text_center(), on)
}

/// A tile's name, brighter when it is the one chosen.
fn name_label(name: impl Into<SharedString>, on: bool) -> gpui::Div {
    div()
        .text_size(tx(SMALL))
        .line_height(tx(NAME_H))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .text_color(c(if on { FG } else { FG_MUTED }))
        .child(name.into())
}

/// One of several to choose from: a picture over what it is.
fn choice_with(id: impl Into<SharedString>, picture: gpui::Div, label: gpui::Div, on: bool) -> gpui::Stateful<gpui::Div> {
    cell(id, picture, label).rounded(px(glass::ROW_RADIUS)).border_color(if on { c(ACCENT) } else { ca(CLEAR) }).list_row(on)
}

/// What a tile has in it, where it has it.
fn cell(id: impl Into<SharedString>, picture: gpui::Div, label: gpui::Div) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .min_w_0()
        .px(px(8.))
        .py(px(TILE_PAD))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(NAME_GAP))
        .border_1()
        .border_color(ca(CLEAR))
        .child(picture)
        .child(label)
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Settings that belong together, a line between each and the next.
pub fn card(rows: impl IntoIterator<Item = AnyElement>) -> gpui::Div {
    let line = || div().h(px(1.)).bg(ca(HAIRLINE)).into_any_element();
    let rows = rows.into_iter().enumerate().flat_map(|(i, row)| (i > 0).then(line).into_iter().chain([row]));
    div().px(px(14.)).flex().flex_col().rounded(px(12.)).border_1().border_color(ca(HAIRLINE)).bg(ca(GLASS_CARD)).children(rows)
}

pub fn row(label: impl Into<SharedString>, control: impl IntoElement) -> gpui::Div {
    div().min_h(px(ux(44.))).flex().items_center().gap(px(16.)).child(div().flex_1().text_size(tx(TEXT)).child(label.into())).child(control)
}

/// One with what there is to choose from under it.
fn block(label: &'static str, control: gpui::Div, choices: impl IntoElement) -> gpui::Div {
    let head = div().min_h(px(CONTROL_H)).mb(px(8.)).flex().items_center().gap(px(16.)).child(div().flex_none().text_size(tx(TEXT)).child(label)).child(control);
    div().pt(px(10.)).pb(px(10.)).child(head).child(choices)
}

/// Tiles, `n` in a row; their pictures are in line with the text over them.
fn tiles(n: u16) -> gpui::Div {
    div().mx(px(-6.)).grid().grid_cols(n).gap(px(TILES_GAP))
}

/// Between the settings and the window's edges, at least.
const MARGIN: f32 = 48.;
const HEAD_H: f32 = 52.;

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        if self.in_effect != is_light() {
            self.in_effect = is_light();
            self.look = is_light();
        }
        if self.thumbs != Some(self.look) {
            self.thumbs = Some(self.look);
            let all = backdrop::offered(self.look, &self.images).into_iter().map(|b| (b, self.look)).collect();
            backdrop::draw_thumbs(all, AT_ONCE, cx).detach();
        }
        self.step_glide(window, cx);
        let s = settings(cx);
        let view = crate::ui::inside(window).size;
        let (w, h) = (px(ux(860.)).min(view.width - px(2. * MARGIN)), px(ux(780.)).min(view.height - px(2. * MARGIN)));
        let title = div()
            .h(px(HEAD_H))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(22.))
            .pr(px(12.))
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .child(div().flex_1().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).child("Settings"))
            .child(
                icon_button("settings-close", Icon::new(IconName::Close))
                    .debug_selector(|| "settings-close".into())
                    .tip_keys("Close", Some("⌘W"))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Closed))),
            );
        let all = div()
            .pl(px(28.))
            .pr(px(26.))
            .flex()
            .flex_col()
            .child(self.render_appearance(&s, cx))
            .child(self.render_text(&s, cx))
            .child(self.render_reading(&s, cx))
            .child(self.render_editor(&s, window, cx))
            // The last one has room to come to the top, as the others do.
            .child(self.section(Section::Navigation, &s, cx).min_h(h - px(HEAD_H + 2.)).pb(px(28.)).child(self.navigation.clone()));
        let rows = div()
            .id("settings")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(crate::smooth::content(div(), cx.entity_id(), cx, Self::wheel).w_full().child(all));
        let panel = glass::popover(
            div()
                .id("settings-panel")
                .track_focus(&self.focus)
                .key_context(SETTINGS)
                .occlude()
                .w(w)
                .h(h)
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(Closed)))
                .on_action(cx.listener(|_, _: &gpui_component::input::Escape, _, cx| cx.emit(Closed)))
                .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| this.add_images(files.paths().to_vec(), cx)))
                .child(title)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(self.render_side(cx))
                        .child(div().relative().flex_1().min_w_0().h_full().child(rows).child(crate::ui::scrollbar("settings-scrollbar", &self.scroll))),
                ),
        );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                crate::glass::to_corners(div(), window, cx)
                    .id("settings-scrim")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(ca(SCRIM_SOFT))
                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_move_to_the_neighbouring_value_and_stop_at_the_ends() {
        assert_eq!(step(1.5, true, &SPEEDS), 2.);
        assert_eq!(step(1.5, false, &SPEEDS), 1.25);
        assert_eq!(step(4., true, &SPEEDS), 4.);
        assert_eq!(step(0.5, false, &SPEEDS), 0.5);
        assert_eq!(step(1.3, true, &SPEEDS), 1.5, "a hand-edited value steps to the next listed one");
        let code = sizes(&CODE_FONT_SIZES);
        assert_eq!((code[0], *code.last().unwrap()), (9., 20.));
        assert_eq!(step(12., true, &code), 13.);
    }
}

//! The settings in effect (a global every view reads), applying them, and the view that edits
//! them, over the window.

use crate::actions::{Dismiss, SETTINGS};
use crate::backdrop::{self, Background};
use crate::editor::Editor;
use crate::fonts::CodeFont;
use crate::persist::{self, CODE_FONT_SIZES, SCROLL_SPEEDS, Settings, UI_FONT_SIZES};
use crate::glass;
use crate::review::app_icon;
use crate::theme::*;
use crate::themes::ColorTheme;
use crate::ui::{TAG_RADIUS, TipExt, heading, icon_button, icon_button_if, inner_button, tag, text_button};
use dv_core::highlight::Style;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, FontFeatures, FontWeight, Global, HighlightStyle, Image,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText, Subscription, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::collections::HashMap;
use std::sync::Arc;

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
    cx.set_reduce_motion(crate::os::reduce_motion());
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
/// more stops.
fn take(s: Settings, cx: &mut App) {
    if settings(cx).navigation.allows_more_than(&s.navigation) {
        let stop = dv_navigation::cancel();
        cx.background_executor().spawn(async move { stop() }).detach();
    }
    apply(&s, cx);
    cx.set_global(s);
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

/// Sizes follow the font settings: measure the code's font and set the metrics, and give Kit
/// controls (inputs) the interface size.
fn apply(s: &Settings, cx: &mut App) {
    apply_appearance(s, cx);
    let char_w = crate::fonts::char_width(cx.text_system(), s.code_font, s.code_font_size);
    set_metrics(Metrics { font: s.code_font, ligatures: s.ligatures, ..Metrics::new(s.code_font_size, s.ui_font_size, char_w) });
    crate::smooth::set_tuning(crate::smooth::Tuning { wheel_speed: s.scroll_speed, glide: s.smooth_scroll });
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

/// Icons of apps by bundle identifier, kept once drawn.
#[derive(Default)]
struct AppIcons(HashMap<String, Option<Arc<Image>>>);

impl Global for AppIcons {}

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Navigation,
}

/// The settings were dismissed.
pub struct Closed;

impl EventEmitter<Closed> for SettingsView {}

/// The settings, over the window.
pub struct SettingsView {
    focus: FocusHandle,
    page: Page,
    /// The page of code navigation, once it was opened.
    navigation: Option<Entity<crate::navigation_settings::Pane>>,
    pub scroll: gpui::ScrollHandle,
    wheel_input: crate::smooth::Smooth,
    /// The command that opens files.
    editor: Entity<InputState>,
    /// The apps to choose from.
    editors: Vec<Editor>,
    /// The user's own backgrounds, and why the last one couldn't be added.
    images: Vec<String>,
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
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> SettingsView {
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
        ];
        let mut view = SettingsView {
            focus: cx.focus_handle(),
            page: Page::General,
            navigation: None,
            scroll: gpui::ScrollHandle::new(),
            wheel_input: Default::default(),
            editor,
            editors: Editor::installed(),
            images: backdrop::images(),
            image_error: None,
            look: is_light(),
            in_effect: is_light(),
            thumbs: None,
            _subs: subs,
        };
        // One picked by hand, if it is still there.
        if let Some(id) = settings(cx).editor_app {
            view.add_editor(Editor::find(&id));
        }
        view.load_icons(cx);
        view
    }

    pub fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if page == self.page {
            return;
        }
        self.page = page;
        if page == Page::Navigation && self.navigation.is_none() {
            self.navigation = Some(cx.new(|cx| crate::navigation_settings::Pane::new(window, cx)));
        }
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        // A field of the other page may have had it.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn add_editor(&mut self, e: Option<Editor>) {
        if let Some(e) = e.filter(|e| self.editors.iter().all(|o| o.id != e.id)) {
            self.editors.push(e);
        }
    }

    /// Draws the icons that weren't yet. AppKit does it on this thread and the first time is
    /// slow, so one at a time, with frames in between.
    fn load_icons(&mut self, cx: &mut Context<Self>) {
        let known = &cx.default_global::<AppIcons>().0;
        let missing: Vec<Editor> = self.editors.iter().filter(|e| !known.contains_key(&e.id)).cloned().collect();
        cx.spawn(async move |this, cx| {
            for e in missing {
                cx.background_executor().timer(std::time::Duration::from_millis(1)).await;
                let drawn = this.update(cx, |_, cx| {
                    let icon = e.icon();
                    cx.default_global::<AppIcons>().0.insert(e.id, icon);
                    cx.notify();
                });
                if drawn.is_err() {
                    return;
                }
            }
        })
        .detach();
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
    fn pick_other(&mut self, cx: &mut Context<Self>) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) };
        let asked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            this.update(cx, |this, cx| {
                let Some(e) = paths.into_iter().next().and_then(Editor::at) else { return };
                let id = e.id.clone();
                this.add_editor(Some(e));
                this.load_icons(cx);
                update(cx, |s| s.editor_app = Some(id));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Every background for the look being chosen for.
    fn backgrounds(&self) -> Vec<Background> {
        let patterns = Background::patterns(self.look).iter().copied().map(Background::Pattern);
        let own = self.images.iter().cloned().map(Background::Image);
        [Background::Desktop].into_iter().chain(patterns).chain(own).collect()
    }

    /// Asks for images to use as backgrounds.
    fn pick_images(&mut self, cx: &mut Context<Self>) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Add".into()) };
        let asked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            this.update(cx, |this, cx| this.add_images(paths, cx)).ok();
        })
        .detach();
    }

    /// Keeps copies of images as backgrounds, and shows the last one.
    pub fn add_images(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.image_error = None;
        let light = self.look;
        cx.spawn(async move |this, cx| {
            let added = cx.background_executor().spawn(async move { paths.iter().map(|p| backdrop::import(p)).collect::<Vec<_>>() }).await;
            this.update(cx, |this, cx| {
                for image in added {
                    match image {
                        Ok(name) => update(cx, |s| *s.background_mut(light) = Background::Image(name)),
                        Err(e) => this.image_error = Some(e.into()),
                    }
                }
                this.images = backdrop::images();
                this.thumbs = None;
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
        let mut tiles: Vec<AnyElement> = Vec::new();
        for b in self.backgrounds() {
            let (id, name) = match &b {
                Background::Desktop => ("desktop".to_owned(), SharedString::from("Desktop")),
                Background::Pattern(p) => (format!("{p:?}").to_lowercase(), format!("{p:?}").into()),
                Background::Image(file) => (file.clone(), file.rsplit_once('.').map_or(file.as_str(), |(stem, _)| stem).to_owned().into()),
            };
            let picture = match (&b, backdrop::thumb(&b, light, cx)) {
                (Background::Desktop, _) => glyph(app_icon("app-window")),
                (_, Some(i)) => blank().child(gpui::img(i).size_full().object_fit(gpui::ObjectFit::Cover).rounded(px(TAG_RADIUS))),
                // An empty space until it is drawn.
                (_, None) => blank().bg(ca(GLASS_TRACK)),
            };
            let on = *s.background(light) == b;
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
        tiles.push(
            choice("background-add", glyph(Icon::new(IconName::Plus)), "Add image…", false)
                .px(px(5.))
                .pt(px(5.))
                .pb(px(7.))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_images(cx)))
                .into_any_element(),
        );
        div().pt(px(6.)).pb(px(8.)).grid().grid_cols(5).gap(px(8.)).children(tiles)
    }

    /// What can open files, as tiles.
    fn render_editors(&self, s: &Settings, cx: &mut Context<Self>) -> impl IntoElement {
        let on = Opener::of(s);
        let glyph = |name: &str| app_icon(name).size(px(24.)).text_color(c(FG_MUTED)).into_any_element();
        let mut tiles = vec![
            tile("editor-default", glyph("app-window"), "Default app", on == Opener::Default)
                .on_click(|_: &ClickEvent, _, cx| update(cx, |s| (s.editor_app, s.editor) = (None, None))),
        ];
        let icons = cx.try_global::<AppIcons>();
        for e in &self.editors {
            let icon = icons.and_then(|i| i.0.get(&e.id)).cloned().flatten();
            // An empty space until it is drawn.
            let icon = icon.map_or_else(|| div().into_any_element(), |i| gpui::img(i).size(px(TILE_ICON)).into_any_element());
            let id = e.id.clone();
            tiles.push(
                tile(format!("editor-{id}"), icon, short_name(&e.name), on == Opener::App(id.clone()))
                    .on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.editor_app = Some(id.clone()))),
            );
        }
        tiles.push(
            tile("editor-other", glyph("ellipsis"), "Other app…", false).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_other(cx))),
        );
        tiles.push(
            tile("editor-command", glyph("square-terminal"), "Command", on == Opener::Command)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_command(window, cx))),
        );
        div().pt(px(6.)).pb(px(8.)).grid().grid_cols(5).gap(px(8.)).children(tiles)
    }

    /// Everything but code navigation.
    fn render_general(&self, s: &Settings, cx: &mut Context<Self>) -> gpui::Div {
        let code_steps = sizes(&CODE_FONT_SIZES);
        let ui_steps = sizes(&UI_FONT_SIZES);
        let fmt_speed = |v: f32| format!("{}×", (v * 100.).round() / 100.);
        let reset_on = {
            let d = Settings { editor: s.editor.clone(), editor_app: s.editor_app.clone(), navigation: s.navigation.clone(), ..Settings::default() };
            d != *s
        };
        div()
            .px(px(24.))
            .pb(px(28.))
            .flex()
            .flex_col()
            .child(section("Theme"))
            .child(render_themes(s))
            .child(row("Appearance", {
                use persist::Appearance;
                let seg = |a: Appearance, label: &'static str| {
                    crate::ui::segment(SharedString::from(format!("appearance-{label}")), label, s.appearance == a, true)
                        .on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.appearance = a))
                };
                crate::ui::segments()
                    .child(seg(Appearance::System, "System"))
                    .child(seg(Appearance::Light, "Light"))
                    .child(seg(Appearance::Dark, "Dark"))
            }))
            .child(
                div()
                    .pt(px(14.))
                    .pb(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(section("Background").pt(px(0.)).pb(px(0.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(tx(SMALL))
                            .text_right()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(c(FG_DEL))
                            .children(self.image_error.clone()),
                    )
                    .child({
                        let seg = |light: bool, id: &'static str, label: &'static str| {
                            crate::ui::segment(SharedString::from(id), label, self.look == light, true)
                                .debug_selector(move || id.into())
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.look = light;
                                    cx.notify();
                                }))
                        };
                        crate::ui::segments()
                            .child(seg(true, "background-for-light", "Light"))
                            .child(seg(false, "background-for-dark", "Dark"))
                    }),
            )
            .child(self.render_backgrounds(s, cx))
            .child(section("Code"))
            .child(render_code_fonts(s))
            .child({
                // Kept, dimmed, with a font that has none: its value is there for the next one.
                let has = s.code_font.has_ligatures();
                row("Ligatures", toggle_if("ligatures", s.ligatures, has, |cx| update(cx, |s| s.ligatures = !s.ligatures))).when(!has, |d| d.opacity(0.4))
            })
            .child(row(
                "Font size",
                stepper(
                    "code",
                    format!("{}", s.code_font_size),
                    s.code_font_size > *CODE_FONT_SIZES.start(),
                    s.code_font_size < *CODE_FONT_SIZES.end(),
                    move |up, cx| update(cx, |s| s.code_font_size = step(s.code_font_size, up, &code_steps)),
                ),
            ))
            .child(row("Word wrap", toggle("word-wrap", s.word_wrap, |cx| update(cx, |s| s.word_wrap = !s.word_wrap))))
            .child(section("Markdown"))
            .child(row("Preview by default", toggle("markdown-preview", s.markdown_preview, |cx| update(cx, |s| s.markdown_preview = !s.markdown_preview))))
            .child(section("Interface"))
            .child(row(
                "Font size",
                stepper(
                    "ui",
                    format!("{}", s.ui_font_size),
                    s.ui_font_size > *UI_FONT_SIZES.start(),
                    s.ui_font_size < *UI_FONT_SIZES.end(),
                    move |up, cx| update(cx, |s| s.ui_font_size = step(s.ui_font_size, up, &ui_steps)),
                ),
            ))
            .child(section("Scrolling"))
            .child(row(
                "Speed",
                stepper(
                    "speed",
                    fmt_speed(s.scroll_speed),
                    s.scroll_speed > *SCROLL_SPEEDS.start(),
                    s.scroll_speed < *SCROLL_SPEEDS.end(),
                    |up, cx| update(cx, |s| s.scroll_speed = step(s.scroll_speed, up, &SPEEDS)),
                ),
            ))
            .child(row("Smooth scrolling", toggle("smooth-scroll", s.smooth_scroll, |cx| update(cx, |s| s.smooth_scroll = !s.smooth_scroll))))
            .child(section("Editor"))
            .child(self.render_editors(s, cx))
            .child(row("Command", {
                let on = Opener::of(s) == Opener::Command;
                div().w(px(ux(320.))).when(!on, |d| d.opacity(0.6)).child(crate::ui::faint_placeholder(&self.editor)).child(Input::new(&self.editor))
            }))
            .child(
                div().pt(px(28.)).flex().child(
                    text_button("settings-reset", "Restore defaults")
                        .when(!reset_on, |d| d.opacity(0.4))
                        .when(reset_on, |d| {
                            d.on_click(|_: &ClickEvent, _, cx| {
                                update(cx, |s| {
                                    *s = Settings { editor: s.editor.clone(), editor_app: s.editor_app.clone(), navigation: s.navigation.clone(), ..Settings::default() }
                                })
                            })
                        }),
                ),
            )
    }
}

const TILE_ICON: f32 = 36.;

/// An app's name, as it fits under its icon.
fn short_name(name: &str) -> String {
    name.replace("Visual Studio Code", "VS Code").replace(" - ", " ")
}

/// The colour themes, as tiles.
fn render_themes(s: &Settings) -> impl IntoElement {
    let on = s.theme;
    div().pt(px(6.)).pb(px(8.)).grid().grid_cols(5).gap(px(8.)).children(ColorTheme::ALL.map(|t| {
        let id = format!("theme-{}", t.name().to_lowercase());
        choice(id, swatch(t), t.name(), on == t).on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.theme = t))
    }))
}

/// The fonts for the code, as tiles: each writes a line of code in its font, as the code would
/// be (its ligatures on or off); those that join signs say so.
fn render_code_fonts(s: &Settings) -> impl IntoElement {
    div().pt(px(6.)).pb(px(8.)).grid().grid_cols(3).gap(px(8.)).children(CodeFont::ALL.map(|f| {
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
        .line_height(tx(14.))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .text_color(c(if on { FG } else { FG_MUTED }))
        .child(name.into())
}

/// One of several to choose from: a picture over what it is.
fn choice_with(id: impl Into<SharedString>, picture: gpui::Div, label: gpui::Div, on: bool) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .min_w_0()
        .px(px(8.))
        .pt(px(10.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .rounded(px(glass::ROW_RADIUS))
        .border_1()
        .border_color(if on { c(ACCENT) } else { ca(HAIRLINE) })
        .when(on, |d| d.bg(ca(SELECTION)))
        .when(!on, |d| d.hover(|s| s.bg(ca(HOVER))))
        .cursor_pointer()
        .child(picture)
        .child(label)
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub fn section(title: &'static str) -> gpui::Div {
    heading(title)
        .pt(px(22.))
        .pb(px(6.))
}

fn row(label: &'static str, control: impl IntoElement) -> gpui::Div {
    div()
        .min_h(px(ux(40.)))
        .flex()
        .items_center()
        .gap(px(16.))
        .border_b_1()
        .border_color(ca(HAIRLINE))
        .child(div().flex_1().text_size(tx(TEXT)).child(label))
        .child(control)
}

/// `[−] value [+]`; the value column has a fixed width so stepping never shifts the row.
fn stepper(
    id: &'static str,
    value: String,
    can_down: bool,
    can_up: bool,
    on: impl Fn(bool, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let down = on.clone();
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            icon_button_if(if id == "code" { "code-down" } else if id == "ui" { "ui-down" } else { "speed-down" }, Icon::new(IconName::Minus), can_down)
                .when(can_down, |d| d.on_click(move |_: &ClickEvent, _, cx| down(false, cx))),
        )
        .child(div().w(px(ux(52.))).text_center().font_family(MONO_FONT).text_size(tx(TEXT)).child(value))
        .child(
            icon_button_if(if id == "code" { "code-up" } else if id == "ui" { "ui-up" } else { "speed-up" }, Icon::new(IconName::Plus), can_up)
                .when(can_up, |d| d.on_click(move |_: &ClickEvent, _, cx| on(true, cx))),
        )
}

pub fn toggle(id: impl Into<SharedString>, on: bool, f: impl Fn(&mut App) + 'static) -> impl IntoElement {
    toggle_if(id, on, true, f)
}

/// A switch that does nothing unless it is `enabled`.
fn toggle_if(id: impl Into<SharedString>, on: bool, enabled: bool, f: impl Fn(&mut App) + 'static) -> impl IntoElement {
    let id: SharedString = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .w(px(34.))
        .h(px(20.))
        .flex_none()
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end())
        .bg(c(if on { ACCENT } else { SWITCH_OFF }))
        .when(enabled, |d| d.cursor_pointer().on_click(move |_: &ClickEvent, _, cx| f(cx)))
        .child(div().size(px(16.)).rounded_full().bg(c(ON_ACCENT)))
}

/// Between the settings and the window's edges, at least.
const MARGIN: f32 = 48.;

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        if self.in_effect != is_light() {
            self.in_effect = is_light();
            self.look = is_light();
        }
        if self.thumbs != Some(self.look) {
            self.thumbs = Some(self.look);
            backdrop::draw_thumbs(self.backgrounds(), self.look, cx);
        }
        let s = settings(cx);
        let view = window.viewport_size();
        let title = div()
            .h(px(52.))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(24.))
            .pr(px(14.))
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .child(div().flex_1().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).child("Settings"))
            .child({
                let seg = |page: Page, id: &'static str, label: &'static str| {
                    crate::ui::segment(SharedString::from(id), label, self.page == page, true)
                        .debug_selector(move || id.into())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(page, window, cx)))
                };
                crate::ui::segments()
                    .child(seg(Page::General, "settings-general", "General"))
                    .child(seg(Page::Navigation, "settings-navigation", "Code Navigation"))
            })
            .child(div().flex_1().flex().justify_end().child(
                icon_button("settings-close", Icon::new(IconName::Close))
                    .debug_selector(|| "settings-close".into())
                    .tip_keys("Close", Some("⌘W"))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Closed))),
            ));
        let page = match (&self.navigation, self.page) {
            (Some(pane), Page::Navigation) => div().px(px(24.)).pb(px(28.)).child(pane.clone()),
            _ => self.render_general(&s, cx),
        };
        let rows = div()
            .id("settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(crate::smooth::content(div(), cx, |v| Some(&mut v.wheel_input)).w_full().child(page));
        let panel = glass::popover(
            div()
                .id("settings-panel")
                .track_focus(&self.focus)
                .key_context(SETTINGS)
                .occlude()
                .w(px(ux(620.)).min(view.width - px(2. * MARGIN)))
                .h(px(ux(780.)).min(view.height - px(2. * MARGIN)))
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(Closed)))
                .on_action(cx.listener(|_, _: &gpui_component::input::Escape, _, cx| cx.emit(Closed)))
                .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| this.add_images(files.paths().to_vec(), cx)))
                .child(title)
                .child(div().relative().flex_1().min_h_0().flex().flex_col().child(rows).child(crate::ui::scrollbar("settings-scrollbar", &self.scroll))),
        );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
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

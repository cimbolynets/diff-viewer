//! What the interface is made of: controls, fields, rows, tags, what opens over the window, scrollbars,
//! and the widths of the resizable panels. `gallery.rs` shows them all.

use crate::review::app_icon;
use crate::glass::{self, Glass};
use crate::theme::*;
use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, App, AppContext, Context, Div, ElementId, FontWeight, Global, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{Icon, IconName};
use std::time::Duration;

/// How wide `text` is drawn.
pub fn text_width(text: impl Into<SharedString>, font: gpui::Font, size: gpui::Pixels, window: &Window) -> gpui::Pixels {
    let text = text.into();
    let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text, size, &[run], None).width
}

/// What `input` says while it is empty is fainter than Kit has it, which styles its fields as they are
/// rendered: goes before the field in the same box, to be asked before that is drawn.
pub fn faint_placeholder<M: gpui_base::input::InputModeKind>(input: &gpui::Entity<gpui_base::input::InputBaseState<M>>) -> impl gpui::IntoElement + use<M> {
    let input = input.clone();
    let style = move |_: gpui::Bounds<gpui::Pixels>, _: &mut Window, cx: &mut App| {
        let k = gpui_component::ActiveTheme::theme(cx);
        let style = gpui_base::input::InputEditorStyle {
            foreground: k.foreground,
            muted_foreground: c(FG_PLACEHOLDER),
            background: k.background,
            border: k.border,
            selection: k.selection,
            caret: k.caret,
            ..Default::default()
        };
        input.update(cx, |s, _| s.set_editor_style(style));
    };
    gpui::canvas(style, |_, _, _, _| {}).absolute().size_0()
}

/// Where a control was drawn last, for what opens under it.
pub type Bounds = std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>;

/// Goes into a control whose bounds are kept, inside its outline; `view` draws what is under it,
/// before this.
pub fn measured(bounds: &Bounds, view: gpui::EntityId) -> impl IntoElement + use<> {
    measured_if(true, bounds, view)
}

/// [`measured`], in what scrolls: `view` is drawn for where the control is only if something is open at
/// it. Drawn for every place it scrolls to, all of the view would be made several times for each step.
pub fn measured_if(open: bool, bounds: &Bounds, view: gpui::EntityId) -> impl IntoElement + use<> {
    let bounds = bounds.clone();
    let measure = move |b, _: &mut Window, cx: &mut App| {
        if bounds.replace(Some(b)) != Some(b) && open {
            cx.defer(move |cx| cx.notify(view));
        }
    };
    gpui::canvas(measure, |_, _, _, _| ()).absolute().inset_0()
}

const TIP_DELAY: Duration = Duration::from_millis(300);

/// A tooltip: what the control does, and its shortcut.
pub struct Tip {
    label: SharedString,
    keys: Option<SharedString>,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let label = self.label.clone();
        // The outer padding keeps the card off the pointer.
        div().pl(px(10.)).pt(px(14.)).child(
            glass::bar(div()
                .debug_selector(move || format!("tip: {label}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(24.))
                .px(px(8.))
                .font_family(ui_font())
                .text_size(tx(SECONDARY))
                .text_color(c(FG))
                .whitespace_nowrap()
                .child(self.label.clone())
                .when_some(self.keys.clone(), |d, k| d.child(div().text_color(c(FG_DIM)).child(k)))),
        )
    }
}

pub trait TipExt: StatefulInteractiveElement + Sized {
    /// A tooltip shown after a short hover.
    fn tip(self, label: impl Into<SharedString>) -> Self {
        self.tip_keys(label, None)
    }

    /// A tooltip with the shortcut beside the label.
    fn tip_keys(self, label: impl Into<SharedString>, keys: Option<&'static str>) -> Self {
        let label = label.into();
        let keys = keys.map(|keys| crate::system::keys().written(keys));
        self.tooltip_show_delay(TIP_DELAY)
            .tooltip(move |_, cx| cx.new(|_| Tip { label: label.clone(), keys: keys.clone() }).into())
    }
}

impl<T: StatefulInteractiveElement> TipExt for T {}

/// Asks for files or folders. Says so if the system has nothing to ask with: `None`, as when the
/// user picks nothing.
pub fn ask_for_paths(options: gpui::PathPromptOptions, window: &mut Window, cx: &mut App) -> gpui::Task<Option<Vec<std::path::PathBuf>>> {
    let asked = cx.prompt_for_paths(options);
    window.spawn(cx, async move |cx| match asked.await.ok()? {
        Ok(paths) => paths,
        Err(e) => {
            let said = cx.update(|window, cx| window.prompt(gpui::PromptLevel::Warning, "Can't ask for a file", Some(&format!("{e:#}")), &["OK"], cx));
            said.ok()?.await.ok();
            None
        }
    })
}

/// Why something couldn't be shown: a title, git's (or the system's) message, and actions.
pub fn error_panel(title: impl Into<SharedString>, detail: impl Into<SharedString>, actions: Vec<AnyElement>) -> gpui::Div {
    let detail: SharedString = detail.into();
    div().size_full().flex().items_center().justify_center().p(px(24.)).child(
        div()
            .max_w(px(560.))
            .flex()
            .gap(px(12.))
            .p(px(16.))
            .rounded(radius(glass::SURFACE_RADIUS))
            .border_1()
            .border_color(ca(ERROR_BORDER))
            .bg(c(TOAST_BG))
            .child(app_icon("triangle-alert").size(px(18.)).flex_none().text_color(c(ERROR_FG)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child(title.into()))
                    .when(!detail.is_empty(), |d| {
                        d.child(div().font_family(mono_font()).text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).child(detail))
                    })
                    .when(!actions.is_empty(), |d| d.child(div().flex().gap(px(8.)).pt(px(6.)).children(actions))),
            ),
    )
}

// ---- controls --------------------------------------------------------------------------
//
// Each kind of thing has one look, wherever it is. Corners: controls are round, surfaces 14, rows
// and what is like them 9, tags and keys 5. Icons: 16 as a button, 14 beside text or in a field.

/// How high a control is, and one that is in a field, in a tab or in a line of text.
pub const CONTROL_H: f32 = 28.;
/// An icon that is a button by itself.
pub const ICON: f32 = 16.;
/// An icon beside text or in a field.
pub const SMALL_ICON: f32 = 14.;
pub const INNER_H: f32 = 22.;
/// The top of a panel: its name or its tabs, in line with a file's header.
pub const PANEL_HEAD_H: f32 = 40.;
/// In the side panel: from its edge to all that is in it, tabs, fields and rows alike, and from
/// there to the text in them; from one part of its head to the next, of which the first leaves
/// some below itself.
pub const PANEL_INSET: f32 = 6.;
pub const PANEL_TEXT: f32 = PANEL_INSET + 10.;
/// From what a row of its lists ends with to the row's end.
pub const ROW_END: f32 = 8.;
pub const PANEL_GAP: f32 = 8.;
pub const UNDER_PANEL_HEAD: f32 = PANEL_GAP - (PANEL_HEAD_H - CONTROL_H - 2.) / 2.;
/// Of a tag's corners.
pub const TAG_RADIUS: f32 = 5.;

/// How much of a control that can't be used now is seen, where its text has no colour for that.
pub const UNAVAILABLE: f32 = 0.4;

fn round(id: impl Into<ElementId>, size: f32) -> Stateful<Div> {
    div().id(id.into()).size(px(size)).flex_none().flex().items_center().justify_center().rounded_control()
}

/// A control the pointer is on; it has room for the outline (see [`outlined`]). Rows of lists
/// only have a fill.
pub fn pointed(s: StyleRefinement) -> StyleRefinement {
    s.bg(ca(HOVER_STRONG)).border_color(ca(HOVER_EDGE))
}

/// An icon to click whose panel or menu is open.
pub fn lit(el: Stateful<Div>, open: bool) -> Stateful<Div> {
    el.when(open, |d| d.bg(ca(HOVER_STRONG)))
}

/// With room for the outline it has while the pointer is on it.
fn outlined(el: Stateful<Div>) -> Stateful<Div> {
    el.border_1().border_color(ca(CLEAR))
}

/// An icon to click.
pub fn icon_button(id: impl Into<ElementId>, icon: Icon) -> Stateful<Div> {
    icon_button_if(id, icon, true)
}

/// One that may have nothing to do now.
pub fn icon_button_if(id: impl Into<ElementId>, icon: Icon, enabled: bool) -> Stateful<Div> {
    icon_box(id, enabled).child(icon.size(px(ICON)))
}

/// One whose work isn't done yet: that shows in place of the icon, as `loading`.
pub fn icon_button_busy(id: impl Into<ElementId>, icon: Icon, loading: impl Into<SharedString>) -> Stateful<Div> {
    icon_box(id, true).child(later(loading, spinner()).after(icon.size(px(ICON))))
}

fn icon_box(id: impl Into<ElementId>, enabled: bool) -> Stateful<Div> {
    outlined(round(id, CONTROL_H))
        .text_color(c(if enabled { FG_MUTED } else { FG_DISABLED }))
        .when(enabled, |d| d.cursor_pointer().hover(pointed))
}

/// An icon to click in a field, in a tab or in a line of text.
pub fn inner_button(id: impl Into<ElementId>, icon: Icon) -> Stateful<Div> {
    round(id, INNER_H).text_color(c(FG_DIM)).cursor_pointer().hover(|s| s.bg(ca(HOVER_STRONG)).text_color(c(FG))).child(icon.size(px(SMALL_ICON)))
}

/// A sign to turn something on and off with, in a field.
pub fn sign_toggle(id: impl Into<ElementId>, sign: &'static str, on: bool) -> Stateful<Div> {
    round(id, INNER_H)
        .font_family(mono_font())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(tx(SMALL))
        .text_color(c(if on { FG_ACTIVE } else { FG_DIM }))
        .bg(ca(if on { ACTIVE_SCOPE } else { CLEAR }))
        .cursor_pointer()
        .when(!on, |d| d.hover(|s| s.bg(ca(HOVER_STRONG))))
        .child(sign)
}

fn button_box(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id.into()).h(px(CONTROL_H)).px(px(12.)).flex().flex_none().items_center().gap(px(6.)).text_size(tx(TEXT)).whitespace_nowrap()
}

/// A button, to be given what it says.
pub fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    button_box(id).glass_button().text_color(c(FG)).cursor_pointer().hover(button_pointed)
}

fn button_pointed<S: Styled>(s: S) -> S {
    s.bg(ca(GLASS_BUTTON_HOVER)).border_color(ca(HOVER_EDGE))
}

/// [`button`], or one that can't be used now.
pub fn button_if(id: impl Into<ElementId>, enabled: bool) -> Stateful<Div> {
    if enabled { button(id) } else { button_box(id).glass_button().text_color(c(FG_DISABLED)) }
}

pub fn text_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    button(id).child(label.into())
}

/// A button that opens what to choose from under it, to be given what is chosen and, after that,
/// the [`arrow`]; while it is `open` it looks as pointed at.
pub fn picker_button(id: impl Into<ElementId>, open: bool) -> Stateful<Div> {
    button(id).relative().min_w_0().gap(px(7.)).pl(px(10.)).pr(px(8.)).when(open, button_pointed)
}

pub fn arrow() -> Icon {
    Icon::new(IconName::ChevronDown).size(px(SMALL_ICON)).flex_none().text_color(c(FG_MUTED))
}

/// A small button in a line of text, or in another button.
pub fn pill(id: impl Into<ElementId>, fg: Hsla, bg: Hsla) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .h(px(ux(20.)))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_control()
        .border_1()
        .border_color(ca(CLEAR))
        .bg(bg)
        .text_color(fg)
        .text_size(tx(SMALL))
        .whitespace_nowrap()
}

/// A button that opens a menu under it: `gpui_component`'s dropdown menus, on one of ours. Its tip
/// is there only while the menu isn't, as the funnel's.
pub struct MenuButton {
    button: Stateful<Div>,
    tip: SharedString,
    open: bool,
}

impl MenuButton {
    pub fn new(button: Stateful<Div>, tip: impl Into<SharedString>) -> MenuButton {
        MenuButton { button, tip: tip.into(), open: false }
    }
}

impl Styled for MenuButton {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.button.style()
    }
}

impl InteractiveElement for MenuButton {
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.button.interactivity()
    }
}

impl IntoElement for MenuButton {
    type Element = Stateful<Div>;

    fn into_element(self) -> Stateful<Div> {
        if self.open { self.button } else { self.button.tip(self.tip) }
    }
}

impl gpui_component::Selectable for MenuButton {
    /// Open, it looks as the funnel does with its menu.
    fn selected(self, open: bool) -> Self {
        MenuButton { button: lit(self.button, open), open, ..self }
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl gpui_component::menu::DropdownMenu for MenuButton {}

/// The way out, before the one that does something.
pub fn quiet_button(id: impl Into<ElementId>, says: impl IntoElement) -> Stateful<Div> {
    outlined(button_box(id)).rounded_control().text_color(c(FG_MUTED)).cursor_pointer().hover(|s| pointed(s).text_color(c(FG))).child(says)
}

/// The one that does what is asked about, the last of them.
pub fn main_button(id: impl Into<ElementId>, label: impl Into<SharedString>, enabled: bool) -> Stateful<Div> {
    if !enabled {
        return button_if(id, false).child(label.into());
    }
    button_box(id)
        .glass_button()
        .bg(c(ACCENT))
        .border_color(c(ICON_ACTIVE))
        .text_color(c(ON_ACCENT))
        .cursor_pointer()
        .hover(|s| s.opacity(POINTED))
        .child(label.into())
}

/// How much is seen of a control filled with a colour of its own while the pointer is on it.
pub const POINTED: f32 = 0.9;

/// Around the segments of a control of which one is on.
pub fn segments() -> Div {
    div().flex().gap(px(SEGMENTS_GAP)).p(px(SEGMENTS_PAD)).glass_track()
}

pub const SEGMENTS_GAP: f32 = 2.;
const SEGMENTS_PAD: f32 = 2.;
pub const SEGMENT_PAD: f32 = 9.;

/// How wide [`segments`] of [`segment`]s saying `says` are, none of them cut off.
pub fn segments_width<'a>(says: impl IntoIterator<Item = &'a str>, window: &Window) -> f32 {
    let font = gpui::font(ui_font());
    let widths: Vec<f32> = says.into_iter().map(|text| f32::from(text_width(text.to_owned(), font.clone(), tx(TEXT), window))).collect();
    // Each in its border and padding; the track's around them, and the gaps between.
    let each: f32 = widths.iter().map(|w| w + 2. + 2. * SEGMENT_PAD).sum();
    each + 2. + 2. * SEGMENTS_PAD + SEGMENTS_GAP * widths.len().saturating_sub(1) as f32
}

pub fn segment(id: impl Into<ElementId>, says: impl IntoElement, on: bool, enabled: bool) -> Stateful<Div> {
    outlined(div().id(id.into()))
        .h(px(CONTROL_H - 4.))
        .px(px(SEGMENT_PAD))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .glass_segment(on)
        .text_size(tx(TEXT))
        .whitespace_nowrap()
        .text_color(c(if on { FG_ON } else { FG_MUTED }))
        .when(!enabled, |d| d.opacity(UNAVAILABLE))
        .when(enabled, |d| d.cursor_pointer())
        .when(enabled && !on, |d| d.hover(pointed))
        .child(says)
}

/// A segment as wide as the others, whatever it says.
pub fn equal(segment: Stateful<Div>) -> Stateful<Div> {
    segment.flex_1().flex_basis(px(0.)).min_w_0().px(px(0.)).overflow_hidden()
}

pub trait RowExt: Sized {
    /// A row of a list to click, chosen (`on`) or not.
    fn list_row(self, on: bool) -> Self;
}

impl RowExt for Stateful<Div> {
    fn list_row(self, on: bool) -> Self {
        self.glass_row(on).cursor_pointer().when(!on, |d| d.hover(|s| s.bg(ca(HOVER))))
    }
}

const LIST_LINE_H: f32 = 20.;

/// Over a list of the side panel: what is listed.
pub fn list_line() -> Div {
    div()
        .h(px(LIST_LINE_H))
        .mb(px(4.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(PANEL_TEXT))
        .text_size(tx(SECONDARY))
        .text_color(c(FG_DIM))
        .whitespace_nowrap()
}

/// How long the mark of answers just seen takes to fade out.
pub const NEW_FADES: Duration = Duration::from_millis(400);

/// The mark of answers not seen yet where they are shown: "New", or how many there are, in the
/// accent's colours as the tags beside it are in theirs.
pub fn new_tag(n: usize) -> Div {
    tag(new_tag_says(n), FG_ACTIVE, ACTIVE_SCOPE)
}

pub fn new_tag_says(n: usize) -> String {
    if n == 1 { "New".to_owned() } else { format!("{n} new") }
}

/// A mark of new answers as it is (at 1), or fading out once they were seen.
pub fn fading(mark: Div, opacity: f32) -> Div {
    if opacity < 1. { mark.opacity(opacity) } else { mark }
}

/// A count in a round box, after a comment's icon or not; while `new`, the counter of comments
/// with new answers, in the accent's colours. As wide for `room` characters whatever it says, so
/// nothing moves when it becomes the counter or stops being one. `name` tells which it is, and
/// what it says, to the tests.
pub fn count_box(name: String, icon: bool, says: String, new: bool, room: usize) -> Div {
    let kind = format!("{name}-{}", if new { "new" } else { "count" });
    let said = format!("{name}-says-{says}");
    let sizer = div().invisible().font_weight(FontWeight::MEDIUM).child("8".repeat(room.max(says.chars().count())));
    let says = div().absolute().inset_0().flex().items_center().justify_center().debug_selector(move || said).child(says);
    div()
        .debug_selector(move || kind)
        .flex_none()
        .h(px(ux(16.)))
        .min_w(px(ux(16.)))
        .px(px(3.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .rounded_control()
        .text_size(tx(SMALL))
        .whitespace_nowrap()
        .when(new, |d| d.bg(ca(ACTIVE_SCOPE)).text_color(c(FG_ACTIVE)).font_weight(FontWeight::MEDIUM))
        .when(icon, |d| d.child(app_icon("message-square").size(px(SMALL_ICON))))
        .child(div().relative().flex_none().child(sizer).child(says))
}

/// A box, ticked or not, as menus and file headers have them.
pub fn check_box(on: bool) -> Div {
    div()
        .size(px(14.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(TAG_RADIUS))
        .border_1()
        .border_color(c(if on { ACCENT } else { CHECK_BORDER }))
        .when(on, |d| d.bg(c(ACCENT)).child(Icon::new(IconName::Check).size(px(11.)).text_color(c(ON_ACCENT))))
}

/// Turns something on and off; does nothing unless it is `enabled`.
pub fn switch(id: impl Into<SharedString>, on: bool, enabled: bool, turn: impl Fn(&mut App) + 'static) -> Stateful<Div> {
    let id: SharedString = id.into();
    let (high, around) = (snap(20.), snap(2.));
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .w(px(34.))
        .h(px(high))
        .flex_none()
        .p(px(around))
        .rounded_control()
        .flex()
        .when(on, |d| d.justify_end())
        .bg(c(if on { ACCENT } else { SWITCH_OFF }))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(POINTED)).on_click(move |_: &gpui::ClickEvent, _, cx| turn(cx)))
        .child(div().size(px(high - 2. * around)).rounded_control().bg(c(ON_ACCENT)))
}

/// `[−] value [+]`: the value has a width of its own, so stepping never shifts the row. `can` it go
/// down, and up; `step` is told whether it is up.
pub fn stepper(id: &'static str, value: String, can: [bool; 2], step: impl Fn(bool, &mut App) + Clone + 'static) -> Div {
    let button = |up: bool| {
        let (name, icon, step, can) = (if up { "up" } else { "down" }, if up { IconName::Plus } else { IconName::Minus }, step.clone(), can[usize::from(up)]);
        let id = SharedString::from(format!("{id}-{name}"));
        icon_button_if(id, Icon::new(icon), can).when(can, |d| d.on_click(move |_: &gpui::ClickEvent, _, cx| step(up, cx)))
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(button(false))
        .child(div().w(px(ux(52.))).text_center().font_family(mono_font()).text_size(tx(TEXT)).child(value))
        .child(button(true))
}

/// To type a line in, monospaced.
pub fn text_field(input: &gpui::Entity<InputState>, window: &Window, cx: &App) -> Div {
    div()
        .h(px(CONTROL_H))
        .px(px(12.))
        .flex()
        .items_center()
        .glass_field(gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window))
        .child(typed_in(input, cx))
}

/// The text of a field that has a look of its own.
pub fn typed_in(input: &gpui::Entity<InputState>, cx: &App) -> Div {
    let text = bare_input(input, CONTROL_H - 2. * hairline_w(), mono_font(), tx(SECONDARY), cx).px(px(0.));
    div().flex_1().min_w_0().child(faint_placeholder(input)).child(text)
}

/// Kit's input without a look of its own, `high`, its line in the middle.
pub fn bare_input(input: &gpui::Entity<InputState>, high: f32, font: &'static str, text: gpui::Pixels, cx: &App) -> Input {
    // Whole points, as Kit rounds it, near to what it takes by itself, and with as many pixels of the
    // screen over it as under it.
    let (own, pixels) = ((1.25 * 13. * metrics().ui).round(), |v: f32| (snap(v) * metrics().scale).round());
    let even = |line: &f32| (pixels(high) - pixels(*line)) % 2. == 0.;
    let line = [0., 1., -1., 2., -2.].map(|more| own + more).into_iter().find(even).unwrap_or(own);
    let lower = line_lower(pixels(high), line, font, text, cx);
    Input::new(input).appearance(false).font_family(font).text_size(text).h(px(high)).py(px(0.)).line_height(px(line)).top(px(lower))
}

/// How much lower a line of an input has to be for its capitals to be in the middle of the `high` pixels
/// of the screen around it, as [`gpui::TextSystem::capital_middle`] has them in other text.
fn line_lower(high: f32, line: f32, font: &'static str, text: gpui::Pixels, cx: &App) -> f32 {
    let (scale, fonts) = (metrics().scale, cx.text_system());
    let id = fonts.resolve_font(&gpui::font(font));
    let Some(capitals) = (scale < 2.).then(|| fonts.capital_middle(id, text, scale)).flatten() else { return 0. };
    let [over, under] = [fonts.ascent(id, text), fonts.descent(id, text)].map(|v| f32::from(v).abs() * scale);
    // As GPUI places it: from the top of the line, which is in whole pixels.
    let top = (high - (snap(line) * scale).round()) / 2.;
    let painted = snap_at(top + (line * scale - over - under) / 2. + over, 1.);
    ((high / 2. + capitals).round() - painted) / scale
}

/// A repository's colour.
pub fn repo_dot(color: u32) -> Div {
    div().size(px(8.)).flex_none().rounded_full().bg(c(repo_display(color)))
}

/// A state, or what something is called, in a few letters.
pub fn tag(says: impl IntoElement, fg: Tone, bg: Tone) -> Div {
    div()
        .flex_none()
        .h(px(ux(16.)))
        .px(px(5.))
        .flex()
        .items_center()
        .rounded(px(TAG_RADIUS))
        .bg(ca(bg))
        .text_size(tx(SMALL))
        .text_color(c(fg))
        .whitespace_nowrap()
        .child(says)
}

/// What the things after it are.
pub fn heading(text: impl Into<SharedString>) -> Div {
    div().flex_none().whitespace_nowrap().text_size(tx(SECONDARY)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG_DIM)).child(text.into())
}

/// In place of a list of the side panel, where the line over it ([`list_line`]) would be.
pub fn note(text: impl Into<SharedString>) -> Div {
    div().px(px(PANEL_TEXT)).text_size(tx(TEXT)).line_height(px(LIST_LINE_H)).text_color(c(FG_DIM)).child(text.into())
}

/// Something is going on.
pub fn spinner() -> impl IntoElement {
    let turns = Animation::new(Duration::from_millis(900)).repeat();
    app_icon("loader-circle").size(px(SMALL_ICON)).flex_none().text_color(c(ICON_ACTIVE)).with_animation("spinner", turns, |icon, done| icon.rotate(gpui::percentage(done)))
}

/// How long nothing is said of what is going on: if it is over by then, that would only flash.
pub const PATIENCE: Duration = Duration::from_millis(200);
/// How long it takes to appear then: of what is over soon after, no more than a trace is seen.
const APPEARS: Duration = Duration::from_millis(200);

/// What says that something is going on, shown once it has been there for [`PATIENCE`]. It has its room
/// from the start.
#[derive(IntoElement)]
pub struct Later {
    id: SharedString,
    says: AnyElement,
    until_then: Option<AnyElement>,
}

pub fn later(id: impl Into<SharedString>, says: impl IntoElement) -> Later {
    Later { id: id.into(), says: says.into_any_element(), until_then: None }
}

impl Later {
    /// `el` is there until then, and keeps its room.
    pub fn after(mut self, el: impl IntoElement) -> Later {
        self.until_then = Some(el.into_any_element());
        self
    }
}

impl gpui::RenderOnce for Later {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let long = window.use_keyed_state(ElementId::Name(self.id.clone()), cx, |_, cx| {
            cx.spawn(async move |long, cx| {
                cx.background_executor().timer(PATIENCE).await;
                long.update(cx, |long, cx| {
                    *long = true;
                    cx.notify();
                })
                .ok();
            })
            .detach();
            false
        });
        let (long, id) = (*long.read(cx), self.id);
        let instead = self.until_then.is_some();
        let says = div().when(instead, |d| d.absolute().inset_0().flex().items_center().justify_center()).child(self.says);
        let says = if !long {
            says.opacity(0.).into_any_element()
        } else {
            let name = ElementId::Name(format!("{id}-appears").into());
            let says = says.debug_selector(move || id.to_string());
            match cx.reduce_motion() {
                true => says.into_any_element(),
                false => says.with_animation(name, Animation::new(APPEARS), |d, done| d.opacity(done)).into_any_element(),
            }
        };
        match self.until_then {
            Some(el) => div().relative().child(div().when(long, |d| d.opacity(0.)).child(el)).child(says),
            None => div().child(says),
        }
    }
}

/// What is said in few signs, such as a count: `now`, or while that isn't known, what was said before.
/// Once that has taken [`PATIENCE`], it is `meanwhile`.
pub fn said(id: impl Into<ElementId>, now: Option<SharedString>, meanwhile: impl FnOnce() -> SharedString, window: &mut Window, cx: &mut App) -> SharedString {
    #[derive(Default)]
    struct Said {
        last: SharedString,
        long: bool,
        waits: Option<gpui::Task<()>>,
    }
    window.use_keyed_state(id, cx, |_, _| Said::default()).update(cx, |said, cx| {
        if let Some(now) = now {
            *said = Said { last: now.clone(), ..Said::default() };
            return now;
        }
        if said.waits.is_none() {
            said.waits = Some(cx.spawn(async move |said, cx| {
                cx.background_executor().timer(PATIENCE).await;
                said.update(cx, |said: &mut Said, cx| {
                    said.long = true;
                    cx.notify();
                })
                .ok();
            }));
        }
        if said.long { meanwhile() } else { said.last.clone() }
    })
}

/// `says` what is going on, beside something that turns.
pub fn busy(id: impl Into<SharedString>, says: impl Into<SharedString>) -> Later {
    busy_with(id, says, 8.)
}

fn busy_with(id: impl Into<SharedString>, says: impl Into<SharedString>, gap: f32) -> Later {
    later(id, div().flex().items_center().gap(px(gap)).whitespace_nowrap().text_color(c(FG_DIM)).child(spinner()).child(says.into()))
}

/// That where a [`note`] would be. What turns is under the icon of the search field, and the text under
/// what is typed there.
pub fn busy_note(id: impl Into<SharedString>, says: impl Into<SharedString>) -> Div {
    let line = div().h(px(LIST_LINE_H)).flex().items_center().child(busy_with(id, says, 6.));
    div().pl(px(PANEL_INSET + 7.)).text_size(tx(TEXT)).child(line)
}

/// How many files aren't committed.
pub fn uncommitted(files: usize) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .text_size(tx(SECONDARY))
        .text_color(c(FG_HIT_COUNT))
        .child(div().size(px(6.)).rounded_full().bg(c(WIP)))
        .child(files.to_string())
}

/// A transient message above the status bar, with a close button: something done (`done`), or
/// something that went wrong or couldn't be. Round as the tabs are. It rises into place as it
/// appears, so that it is seen, and sinks away as it goes (`leaving`); one with another `key`
/// rises again.
pub fn toast(text: SharedString, done: bool, key: u64, leaving: bool, on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let (icon, tint) = if done { ("circle-check", FG_ADD) } else { ("triangle-alert", ERROR_FG) };
    let says = div()
        .debug_selector(|| "toast".into())
        .flex()
        .items_center()
        .gap(px(10.))
        .max_w(px(640.))
        .pl(px(14.))
        .pr(px(6.))
        .py(px(6.))
        .text_size(tx(TEXT))
        .text_color(c(FG))
        .child(app_icon(icon).size(px(SMALL_ICON)).flex_none().text_color(c(tint)))
        .child(div().min_w_0().child(text))
        .child(inner_button("toast-close", Icon::new(IconName::Close)).debug_selector(|| "toast-close".into()).on_click(on_close));
    let toast = div().relative().child(glass::message(says, !done));
    if leaving {
        return toast
            .with_animation(
                ElementId::NamedInteger("toast-leaves".into(), key),
                Animation::new(TOAST_LEAVES).with_easing(|t| t * t),
                |toast, t| toast.top(px(t * TOAST_RISE / 2.)).opacity(1. - t),
            )
            .into_any_element();
    }
    toast
        .with_animation(
            ElementId::NamedInteger("toast".into(), key),
            Animation::new(Duration::from_millis(TOAST_RISE_MS)).with_easing(overshoot),
            |toast, t| toast.top(px((1. - t) * TOAST_RISE)).opacity(t.clamp(0., 1.)),
        )
        .into_any_element()
}

/// What is going on and shows nowhere else, where a toast says how it ended.
pub fn under_way(says: SharedString, key: u64) -> impl IntoElement {
    let says = div().flex().items_center().gap(px(10.)).max_w(px(640.)).px(px(14.)).py(px(9.)).text_size(tx(TEXT)).text_color(c(FG)).child(spinner()).child(div().min_w_0().child(says));
    later(format!("under-way-{key}"), glass::message(says, false))
}

/// How far a toast rises as it appears, and in how long; how long it takes to go.
const TOAST_RISE: f32 = 24.;
const TOAST_RISE_MS: u64 = 360;
pub const TOAST_LEAVES: Duration = Duration::from_millis(220);

/// Eases out past the end and back: what rises with it settles into place.
fn overshoot(t: f32) -> f32 {
    const C: f32 = 1.70158;
    let u = t - 1.;
    1. + (C + 1.) * u * u * u + C * u * u
}

// ---- over the window --------------------------------------------------------------------
//
// One is open at a time. A press beside it closes it and does nothing else: so its own control closes
// it too, instead of opening it again.

/// Behind what is open, over all else in the window; `close` is told where the press was.
pub fn backdrop(id: &'static str, close: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    // Also over the title bar, which isn't in the view that has what is open.
    div().id(id).absolute().inset_0().top(px(-TITLE_BAR_H)).block_mouse_except_scroll().on_any_mouse_down(close)
}

/// `panel` under the control that is at `at` ([`measured`]), in the window; `from` is the corner of both
/// that are over each other.
pub fn under(at: gpui::Bounds<gpui::Pixels>, from: Anchor, backdrop: Stateful<Div>, panel: impl IntoElement) -> AnyElement {
    let at = at.dilate(px(1.));
    let corner = if from == Anchor::TopRight { at.bottom_right() } else { at.bottom_left() };
    let place = gpui::anchored().anchor(from).position(corner + gpui::point(px(0.), px(4.))).snap_to_window_with_margin(px(8.));
    div().absolute().inset_0().child(backdrop).child(place.child(panel)).into_any_element()
}

/// `panel` in the middle, from its own top.
pub fn dialog(backdrop: Stateful<Div>, panel: impl IntoElement) -> Div {
    div().absolute().inset_0().flex().justify_center().items_start().child(backdrop).child(panel)
}

// ---- scrollbars -----------------------------------------------------------------------

/// Top and height of a scrollbar thumb in a track `track` tall, for a list `content` tall
/// scrolled to `y` with `view` of it visible; at least 24 px so it can be grabbed.
/// A list's scrollbar thumb is never shorter than this, so a long list's stays easy to grab.
pub const THUMB_MIN: f32 = 40.;

pub fn thumb(track: f32, view: f32, content: f32, y: f32) -> (f32, f32) {
    let h = (track * view / content.max(1.)).clamp(THUMB_MIN.min(track), track);
    let max = (content - view).max(0.);
    let top = if max > 0. { (y / max).clamp(0., 1.) * (track - h) } else { 0. };
    (top, h)
}

/// The scroll position that puts the thumb's top at `top` (inverse of [`thumb`]).
pub fn thumb_scroll(track: f32, view: f32, content: f32, h: f32, top: f32) -> f32 {
    let max = (content - view).max(0.);
    if track - h <= 0. { 0. } else { (top / (track - h)).clamp(0., 1.) * max }
}

/// A drag of a list's scrollbar thumb. Every scrollbar on screen sees every such drag
/// (GPUI's drag-move fires everywhere), so each one acts only on its own `id`.
pub struct ScrollDrag {
    id: &'static str,
    handle: gpui::ScrollHandle,
}

thread_local! {
    /// Where in the thumb the current drag took it. The scrollbar is rebuilt every frame
    /// (the press itself re-renders it), so this can't live in the element; one drag at a time.
    static GRAB: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// A thin scrollbar over the right edge of the list `handle` scrolls (put it in a
/// `relative` parent beside the scrolling element). Nothing when the list fits. It ends above the
/// round corner that the list has under it.
pub fn scrollbar(id: &'static str, handle: &gpui::ScrollHandle) -> impl IntoElement + use<> {
    let handle = handle.clone();
    // Made once the list is laid out: the handle has the sizes of this frame then.
    let make = move |at: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut App| {
        let mut bar = div().relative().size_full().child(scrollbar_now(id, &handle)?).into_any_element();
        bar.prepaint_as_root(at.origin, at.size.map(gpui::AvailableSpace::Definite), window, cx);
        Some(bar)
    };
    gpui::canvas(make, |_, bar, window, cx| bar.into_iter().for_each(|mut b| b.paint(window, cx))).absolute().inset_0()
}

fn scrollbar_now(id: &'static str, handle: &gpui::ScrollHandle) -> Option<impl IntoElement + use<>> {
    let b = handle.bounds();
    let view = f32::from(b.size.height);
    let max = f32::from(handle.max_offset().y);
    if max < 1. || view < 1. {
        return None;
    }
    let content = max + view;
    let y = (-f32::from(handle.offset().y)).clamp(0., max);
    let track = (view - crate::glass::SURFACE_RADIUS).max(0.);
    let (top, h) = thumb(track, view, content, y);
    let group: SharedString = format!("{id}-group").into();
    let press = {
        let handle = handle.clone();
        move |ev: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let b = handle.bounds();
            let at = f32::from(ev.position.y - b.origin.y);
            let g = if (top..=top + h).contains(&at) { at - top } else { h / 2. };
            GRAB.set(g);
            let y = thumb_scroll(track, view, content, h, at - g);
            handle.set_offset(gpui::point(px(0.), px(-y)));
            window.refresh();
        }
    };
    let bar = div()
        .id(id)
        .group(group.clone())
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(14.))
        .on_mouse_down(gpui::MouseButton::Left, press)
        .on_drag(ScrollDrag { id, handle: handle.clone() }, |_, _, _, cx| cx.new(|_| Nothing))
        .on_drag_move(move |ev: &gpui::DragMoveEvent<ScrollDrag>, window, cx| {
            let d = ev.drag(cx);
            if d.id != id {
                return;
            }
            let b = d.handle.bounds();
            let at = f32::from(ev.event.position.y - b.origin.y);
            let y = thumb_scroll(track, view, content, h, at - GRAB.get());
            d.handle.set_offset(gpui::point(px(0.), px(-y)));
            window.refresh();
        })
        .child(
            div()
                .debug_selector(move || format!("{id}-thumb"))
                .absolute()
                .top(px(top))
                // Beside the rows, which end further in.
                .right(px(1.))
                .w(px(5.))
                .h(px(h))
                .rounded(px(5.))
                .bg(ca(THUMB))
                .group_hover(group, |s| s.w(px(10.)).bg(ca(THUMB_HOVER))),
        );
    Some(bar)
}

// ---- panel widths ---------------------------------------------------------------------

pub const SIDEBAR_W: f32 = 256.;
pub const SIDE_PANEL_W: f32 = 320.;
const SIDEBAR_MIN: f32 = 210.;
const SIDEBAR_MAX: f32 = 520.;
const SIDE_PANEL_MIN: f32 = 250.;
const SIDE_PANEL_MAX: f32 = 720.;
/// What the diff keeps when the panels grow.
const DIFF_MIN: f32 = 320.;

/// Widths of the workspace sidebar and the Files/Commits panel, shared by every tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panels {
    pub sidebar_open: bool,
    pub sidebar_w: f32,
    pub side_w: f32,
    pub side_open: bool,
}

impl Default for Panels {
    fn default() -> Panels {
        Panels { sidebar_open: true, sidebar_w: SIDEBAR_W, side_w: SIDE_PANEL_W, side_open: true }
    }
}

impl Global for Panels {}

// Keep the stored preference separate from the space the controls need at today's font size.
fn minimum(edge: Edge) -> f32 {
    match edge {
        Edge::Sidebar => SIDEBAR_MIN.max(ux(190.)),
        Edge::SidePanel => SIDE_PANEL_MIN.max(ux(230.)),
    }
}

pub fn panels(cx: &App) -> Panels {
    let mut p = cx.try_global::<Panels>().copied().unwrap_or_default();
    p.sidebar_w = p.sidebar_w.clamp(minimum(Edge::Sidebar), SIDEBAR_MAX);
    p.side_w = p.side_w.clamp(minimum(Edge::SidePanel), SIDE_PANEL_MAX);
    p
}

pub fn set_panels(cx: &mut App, f: impl FnOnce(&mut Panels)) {
    let mut p = panels(cx);
    f(&mut p);
    cx.set_global(p);
}

/// Which edge a resize handle drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Sidebar,
    SidePanel,
}

/// The drag of a resize handle (GPUI needs a view to draw; it draws nothing).
pub struct Resize(pub Edge);

pub struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A handle on the right edge of a panel (which must be `relative`); double-click resets it. It shows
/// between the panel's round corners.
pub fn resize_handle(edge: Edge) -> gpui::Stateful<gpui::Div> {
    let id = match edge {
        Edge::Sidebar => "resize-sidebar",
        Edge::SidePanel => "resize-side-panel",
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .group(id)
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(-3.))
        .w(px(6.))
        .cursor_col_resize()
        .child(
            div()
                .debug_selector(move || format!("{id}-strip"))
                .absolute()
                .top(px(crate::glass::SURFACE_RADIUS))
                .bottom(px(crate::glass::SURFACE_RADIUS))
                .w_full()
                .group_hover(id, |s| s.bg(ca(RESIZE_HOVER))),
        )
        .on_drag(Resize(edge), |_, _, _, cx| cx.new(|_| Nothing))
        .on_click(move |ev, _, cx| {
            if ev.click_count() == 2 {
                set_panels(cx, |p| match edge {
                    Edge::Sidebar => p.sidebar_w = SIDEBAR_W,
                    Edge::SidePanel => p.side_w = SIDE_PANEL_W,
                });
            }
        })
}

/// The part of the window that the app draws in: not its shadow and its border, where those are the app's
/// to draw. Only at the edges of the screen does it have none.
pub fn inside(window: &Window) -> gpui::Bounds<gpui::Pixels> {
    const BORDER: f32 = 1.;
    let around = gpui_component::window_paddings(window).map(|shadow| if *shadow > px(0.) { *shadow + px(BORDER) } else { px(0.) });
    let gpui::Size { width, height } = window.viewport_size();
    gpui::Bounds {
        origin: gpui::point(around.left, around.top),
        size: gpui::size(width - around.left - around.right, height - around.top - around.bottom),
    }
}

/// How far from the frame's line on both of its sides a press takes the window by its edge: as
/// `gpui_component::WindowBorder` shows it by the pointer.
const EDGE_GRIP: f32 = 4.;

/// The edge or the corner of a frame of the app's own that the window is resized by at `at`.
fn window_edge(at: gpui::Point<gpui::Pixels>, window: &Window) -> Option<gpui::ResizeEdge> {
    use gpui::ResizeEdge::*;
    let gpui::Decorations::Client { tiling } = window.window_decorations() else { return None };
    let (frame, grip) = (gpui_component::window_paddings(window), px(EDGE_GRIP));
    let gpui::Size { width, height } = window.viewport_size();
    // How far inside of each line, and whether it is at the screen's edge, where nothing is to be resized.
    let sides = [(at.y - frame.top, tiling.top), (width - frame.right - at.x, tiling.right), (height - frame.bottom - at.y, tiling.bottom), (at.x - frame.left, tiling.left)];
    if sides.iter().any(|&(inside, _)| inside < -grip) {
        return None;
    }
    match sides.map(|(inside, tiled)| !tiled && inside <= grip) {
        [true, _, _, true] => Some(TopLeft),
        [true, true, ..] => Some(TopRight),
        [_, _, true, true] => Some(BottomLeft),
        [_, true, true, _] => Some(BottomRight),
        [true, ..] => Some(Top),
        [_, true, ..] => Some(Right),
        [_, _, true, _] => Some(Bottom),
        [.., true] => Some(Left),
        _ => None,
    }
}

/// Takes presses on the edges of a frame of the app's own before anything that lies there does: the title
/// bar would move the window, a button or what closes a pop-up would be pressed.
pub fn window_edges() -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|ev: &gpui::MouseDownEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture || ev.button != gpui::MouseButton::Left || !window.is_resizable() {
                    return;
                }
                if let Some(edge) = window_edge(ev.position, window) {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                }
            });
        },
    )
    .absolute()
}

/// [`resized`], by the pointer at `x` in the window.
pub fn dragged(p: Panels, edge: Edge, x: gpui::Pixels, left: f32, window: &Window) -> Panels {
    let inside = inside(window);
    resized(p, edge, f32::from(x - inside.left()), left, inside.size.width.into())
}

/// New widths after dragging `edge` to `x` in the window; `left` is where its panel starts.
fn resized(p: Panels, edge: Edge, x: f32, left: f32, window_w: f32) -> Panels {
    let mut p = p;
    let min = minimum(edge);
    match edge {
        Edge::Sidebar => {
            let others = if p.side_open { p.side_w } else { 0. };
            p.sidebar_w = (x - left).clamp(min, SIDEBAR_MAX.min(window_w - others - DIFF_MIN).max(min));
        }
        Edge::SidePanel => {
            p.side_w = (x - left).clamp(min, SIDE_PANEL_MAX.min(window_w - left - DIFF_MIN).max(min));
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_follows_the_scroll_and_maps_back() {
        // 400 px of a 2,000 px list in a 400 px track.
        assert_eq!(thumb(400., 400., 2000., 0.), (0., 80.));
        assert_eq!(thumb(400., 400., 2000., 1600.), (320., 80.), "at the end");
        assert_eq!(thumb(400., 400., 2000., 800.), (160., 80.));
        assert_eq!(thumb(400., 400., 100_000., 0.).1, THUMB_MIN, "never shorter than THUMB_MIN");
        assert_eq!(THUMB_MIN, 40.);
        assert_eq!(thumb_scroll(400., 400., 2000., 80., 160.), 800.);
        assert_eq!(thumb_scroll(400., 400., 2000., 80., 999.), 1600., "clamped");
        assert_eq!(thumb_scroll(400., 400., 2000., 80., -5.), 0.);
    }

    #[test]
    fn resizing_stays_within_limits_and_leaves_room_for_the_diff() {
        let p = Panels::default();
        assert_eq!(resized(p, Edge::SidePanel, 256. + 410., 256., 1600.).side_w, 410.);
        assert_eq!(resized(p, Edge::SidePanel, 256. + 50., 256., 1600.).side_w, SIDE_PANEL_MIN);
        assert_eq!(resized(p, Edge::SidePanel, 1500., 256., 1600.).side_w, SIDE_PANEL_MAX);
        // A narrow window: the diff keeps DIFF_MIN.
        assert_eq!(resized(p, Edge::SidePanel, 900., 256., 1000.).side_w, 1000. - 256. - DIFF_MIN);
        assert_eq!(resized(p, Edge::Sidebar, 330., 0., 1600.).sidebar_w, 330.);
        assert_eq!(resized(p, Edge::Sidebar, 90., 0., 1600.).sidebar_w, SIDEBAR_MIN);
    }
}

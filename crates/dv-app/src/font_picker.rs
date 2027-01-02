//! Which font the code is in: the button in the settings, the pop-up with every monospaced font, and
//! some code in the one that is chosen, or pointed out in the pop-up.

use crate::actions::*;
use crate::fonts::{self, CodeFont, Face, Faces};
use crate::glass;
use crate::persist::Settings;
use crate::popup;
use crate::settings::{SettingsView, settings, update};
use crate::smooth::Smooth;
use crate::theme::*;
use crate::ui::{SMALL_ICON, TipExt, arrow, inner_button, later, measured_if, picker_button, quiet_button, tag};
use crate::vlist::{At, Layout, Scroll, Wanted};
use dv_core::highlight::Style;
use gpui::{
    Anchor, AnyElement, AppContext, BorrowAppContext, ClickEvent, Context, Div, Entity, HighlightStyle, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::cell::Cell;
use std::path::PathBuf;

const WIDTH: f32 = 320.;
const BUTTON_W: f32 = 230.;
const VISIBLE_ROWS: usize = 9;
const ROW_H: f32 = 32.;
const FOOT_H: f32 = 42.;

/// The code font of the settings.
#[derive(Default)]
pub struct FontChoice {
    pub open: Option<FontPicker>,
    button: crate::ui::Bounds,
    /// How many files are being added.
    adding: usize,
    pub error: Option<SharedString>,
    /// Whether the font the code is in has ligatures, as it was found last.
    joins: Cell<Option<(CodeFont, bool)>>,
}

impl FontChoice {
    /// This frame's step of the list, if it is open.
    pub fn scroll(&mut self, window: &mut Window) {
        if let Some(p) = &mut self.open {
            crate::smooth::apply(&mut p.wheel_input, &p.scroll, window);
        }
    }
}

pub struct FontPicker {
    pub input: Entity<InputState>,
    pub faces: Vec<Face>,
    pub selected: usize,
    scroll: Scroll,
    wheel_input: Smooth,
    _sub: Subscription,
}

impl FontPicker {
    fn layout(&self) -> Layout {
        Layout::new(std::iter::repeat_n(ux(ROW_H), self.faces.len()))
    }
}

/// Those with every word of `query` in their names.
fn matching(all: &[Face], query: &str) -> Vec<Face> {
    let query = query.to_lowercase();
    let has = |f: &&Face| query.split_whitespace().all(|w| f.font.family().to_lowercase().contains(w));
    all.iter().filter(has).copied().collect()
}

impl SettingsView {
    pub fn toggle_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.font.open.is_some() {
            return self.close_fonts(window, cx);
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Font"));
        let _sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.list_fonts(None, cx);
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.font.error = None;
        self.font.open = Some(FontPicker { input, faces: Vec::new(), selected: 0, scroll: Scroll::default(), wheel_input: Smooth::default(), _sub });
        self.list_fonts(Some(settings(cx).code_font), cx);
    }

    fn close_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.font.open.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Lists the fonts for the text typed: `on` is selected, or what is in its place once it is gone;
    /// without one, the first.
    fn list_fonts(&mut self, on: Option<CodeFont>, cx: &mut Context<Self>) {
        let Some(p) = self.font.open.as_mut() else { return };
        let query = p.input.read(cx).value().to_string();
        p.faces = cx.try_global::<Faces>().and_then(|f| f.all.as_deref()).map(|all| matching(all, &query)).unwrap_or_default();
        let gone = p.selected.min(p.faces.len().saturating_sub(1));
        p.selected = on.map_or(0, |on| p.faces.iter().position(|f| f.font == on).unwrap_or(gone));
        let layout = p.layout();
        p.scroll.show(Wanted { top: layout.top(p.selected), bottom: layout.top(p.selected + 1), at: At::Middle });
        cx.notify();
    }

    /// Others were found: the one selected stays so.
    pub fn fonts_found(&mut self, cx: &mut Context<Self>) {
        let on = self.font.open.as_ref().map(|p| p.faces.get(p.selected).map_or(settings(cx).code_font, |f| f.font));
        self.list_fonts(on, cx);
        cx.notify();
    }

    fn move_font(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(p) = self.font.open.as_mut().filter(|p| !p.faces.is_empty()) else { return };
        p.selected = (p.selected as isize + delta).rem_euclid(p.faces.len() as isize) as usize;
        popup::reveal(&p.scroll, &p.layout(), p.selected, p.selected);
        cx.notify();
    }

    fn pick_font(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(face) = self.font.open.as_ref().and_then(|p| p.faces.get(ix.unwrap_or(p.selected))).copied() else { return };
        self.close_fonts(window, cx);
        update(cx, |s| s.code_font = face.font);
    }

    /// Asks for font files to add.
    fn pick_font_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_fonts(window, cx);
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Add".into()) };
        let asked = crate::ui::ask_for_paths(options, window, cx);
        cx.spawn(async move |this, cx| {
            let Some(paths) = asked.await else { return };
            this.update(cx, |this, cx| this.add_fonts(paths, cx)).ok();
        })
        .detach();
    }

    /// Keeps copies of font files, and shows the code in the last one.
    pub fn add_fonts(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.font.error = None;
        let count = paths.len();
        self.font.adding += count;
        cx.notify();
        cx.spawn(async move |this, cx| {
            crate::pause("font files").await;
            let added = cx.background_executor().spawn(async move { paths.iter().map(|p| fonts::import(p)).collect::<Vec<_>>() }).await;
            cx.update(|cx| {
                // Once for each family, however many files it has.
                for font in added.iter().flatten().collect::<std::collections::HashSet<_>>() {
                    fonts::read_again(*font, cx);
                }
                if let Some(&font) = added.iter().flatten().next_back() {
                    update(cx, |s| s.code_font = font);
                }
                fonts::look(cx);
            });
            this.update(cx, |this, cx| {
                this.font.adding -= count;
                this.font.error = added.into_iter().filter_map(Result::err).next_back().map(Into::into);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_font(&mut self, font: CodeFont, cx: &mut Context<Self>) {
        fonts::remove(font);
        update(cx, |s| {
            if s.code_font == font {
                s.code_font = CodeFont::default();
            }
        });
        // Gone from the list at once; one of the same name may be installed.
        cx.update_default_global(|here: &mut Faces, _| here.all.iter_mut().for_each(|all| all.retain(|f| f.font != font)));
        fonts::look(cx);
    }

    // ---- drawing ------------------------------------------------------------------------

    /// Whether the font the code is in has ligatures to turn off.
    pub fn has_ligatures(&self, cx: &Context<Self>) -> bool {
        let font = metrics().font;
        let known = self.font.joins.get().filter(|(of, _)| *of == font);
        let (_, has) = known.unwrap_or_else(|| (font, fonts::has_ligatures(cx.text_system(), font)));
        self.font.joins.set(Some((font, has)));
        has
    }

    /// The button with the chosen font's name, what went wrong beside it.
    pub fn render_font_button(&self, s: &Settings, cx: &Context<Self>) -> Div {
        let missing = metrics().font != s.code_font;
        let state = match &self.font.error {
            Some(e) => div().text_color(c(FG_DEL)).child(e.clone()).into_any_element(),
            None if self.font.adding > 0 => later("font-adding", div().text_color(c(FG_DIM)).child("Adding…")).into_any_element(),
            None => div().into_any_element(),
        };
        let open = self.font.open.is_some();
        let button = picker_button("code-font", open)
            .debug_selector(|| "code-font".into())
            .w(px(ux(BUTTON_W)))
            .flex_none()
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(s.code_font.family()))
            .when(missing, |d| d.child(tag("not installed", FG_DEL, NUMBER_BG)))
            .child(arrow())
            .child(measured_if(open, &self.font.button, cx.entity_id()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_fonts(window, cx)));
        let state = div().flex_1().min_w_0().text_size(tx(SMALL)).text_right().whitespace_nowrap().overflow_hidden().text_ellipsis().child(state);
        div().flex_1().min_w_0().flex().items_center().gap(px(12.)).child(state).child(button)
    }

    /// Code in the font that is chosen, or in the one that is selected in the pop-up.
    pub fn render_font_sample(&self, s: &Settings) -> Div {
        let selected = self.font.open.as_ref().and_then(|p| p.faces.get(p.selected)).map(|f| f.font);
        sample(selected.unwrap_or(metrics().font), s.ligatures)
    }

    /// The pop-up, under the button.
    pub fn render_fonts(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (p, button) = (self.font.open.as_ref()?, self.font.button.get()?);
        let chosen = settings(cx).code_font;
        let looking = cx.try_global::<Faces>().is_none_or(|f| f.all.is_none());
        let row = |ix: usize, cx: &mut Context<Self>| {
            let Face { font, ligatures, added } = p.faces[ix];
            let group: SharedString = format!("font-row-{}", font.family()).into();
            popup::row(crate::diff_pane::eid("font-item", ix), ix == p.selected)
                .debug_selector(move || format!("font-{}", font.family()))
                .relative()
                .group(group.clone())
                .child(popup::mark().when(font == chosen, |d| d.child(Icon::new(IconName::Check).size(px(SMALL_ICON)).text_color(c(ICON_ACTIVE)))))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().font_family(font.family()).text_size(tx(14.)).child(font.family()))
                .when(ligatures, |d| d.child(tag("ligatures", FG_DIM, NUMBER_BG)))
                .when(added, |d| {
                    let remove = inner_button(crate::diff_pane::eid("font-remove", ix), Icon::new(IconName::Close))
                        .debug_selector(move || format!("remove-font-{}", font.family()))
                        .absolute()
                        .right(px(8.))
                        .bg(c(POPOVER_BG))
                        .text_color(c(FG))
                        .opacity(0.)
                        .group_hover(group.clone(), |s| s.opacity(1.))
                        .tip("Remove")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.remove_font(font, cx);
                        }));
                    // In place of what says so.
                    d.child(tag("added", FG_DIM, NUMBER_BG).group_hover(group.clone(), |s| s.opacity(0.))).child(remove)
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_font(Some(ix), window, cx)))
                .into_any_element()
        };
        let layout = p.layout();
        // What the window has room for, under the button.
        let room = f32::from(crate::ui::inside(window).bottom() - button.bottom()) - ux(42. + FOOT_H) - 12. - 16.;
        let most = ((room / ux(ROW_H)) as usize).clamp(3, VISIBLE_ROWS);
        let height = ux(ROW_H) * p.faces.len().min(most) as f32;
        let rows = (!p.faces.is_empty()).then(|| popup::rows("font-list", (&layout, height), &p.scroll, |v: &mut Self| v.font.open.as_mut().map(|p| &mut p.wheel_input), cx, row));
        let add = quiet_button("font-add", Icon::new(IconName::Plus).size(px(SMALL_ICON)))
            .debug_selector(|| "font-add".into())
            .child("Add font file…")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_font_files(window, cx)));
        let menu = glass::popover(
            popup::frame("fonts", ux(WIDTH))
                .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_font(-1, cx)))
                .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_font(1, cx)))
                .on_action(cx.listener(|this, _: &PaletteConfirm, window, cx| this.pick_font(None, window, cx)))
                .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_fonts(window, cx)))
                .child(popup::search(&p.input, None, cx))
                .when(looking, |d| d.child(popup::busy_note("fonts-loading", "Looking for fonts…")))
                .when(!looking && p.faces.is_empty(), |d| d.child(popup::note("No font matches")))
                .children(rows)
                .child(div().h(px(ux(FOOT_H))).flex_none().px(px(8.)).flex().items_center().border_t_1().border_color(ca(HAIRLINE)).child(add)),
        );
        let backdrop = crate::ui::backdrop("fonts-backdrop", cx.listener(|this, _, window, cx| this.close_fonts(window, cx)));
        Some(crate::ui::under(button, Anchor::TopRight, backdrop, menu))
    }
}

/// Some code, in the code's colours: with the characters a code font tells apart (`0O1lI`), and signs
/// that ligatures join. As high in every font and at every size of the code.
fn sample(font: CodeFont, ligatures: bool) -> Div {
    let color = |style: Style| HighlightStyle { color: Some(c(syntax(style))), ..HighlightStyle::default() };
    let (sign, name, string, number) = (color(Style::Keyword), color(Style::Function), color(Style::String), color(Style::Constant));
    let line = |text: &'static str, parts: &[(&'static str, HighlightStyle)]| {
        let mut from = 0;
        let parts = parts.iter().map(|(part, style)| {
            let at = from + text[from..].find(part).unwrap_or(0);
            from = at + part.len();
            (at..from, *style)
        });
        div().h(tx(21.)).child(StyledText::new(text).with_highlights(parts.collect::<Vec<_>>()))
    };
    let code = font_with(font, ligatures);
    div()
        .debug_selector(|| "font-sample".into())
        .w_full()
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_col()
        .rounded(px(glass::ROW_RADIUS))
        .border_1()
        .border_color(ca(HAIRLINE))
        .bg(c(WINDOW_BG))
        .overflow_hidden()
        .whitespace_nowrap()
        .font_family(code.family)
        .font_features(code.features)
        .text_size(tx(13.))
        .line_height(tx(21.))
        .text_color(c(FG_CODE))
        .child(line("fn nearest(tiles: &[Tile]) -> Option<&Tile> {", &[("fn", sign), ("nearest", name), ("->", sign)]))
        .child(line("    tiles.find(|t| t.z >= 12 && t.id != \"0O1lI\")", &[("find", name), (">=", sign), ("12", number), ("&&", sign), ("!=", sign), ("\"0O1lI\"", string)]))
        .child(line("}", &[]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_is_found_by_parts_of_its_name() {
        let all = ["Fira Code", "JetBrains Mono", "PT Mono"].map(|n| Face { font: CodeFont::named(n), ligatures: false, added: false });
        let found = |query| matching(&all, query).iter().map(|f| f.font.family()).collect::<Vec<_>>();
        assert_eq!(found(""), ["Fira Code", "JetBrains Mono", "PT Mono"]);
        assert_eq!(found("mono"), ["JetBrains Mono", "PT Mono"]);
        assert_eq!(found("mono jet"), ["JetBrains Mono"]);
        assert!(found("serif").is_empty());
    }
}

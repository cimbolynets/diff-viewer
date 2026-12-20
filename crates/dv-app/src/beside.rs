//! What shows beside a name in the code: where it is defined, or why that can't be told.

use crate::diff_pane::{eid, expand_tabs};
use crate::glass;
use crate::language_servers::State;
use crate::navigation::{Beside, Need, Peek, Shows, spot_of};
use crate::review::{Review, app_icon, kbd};
use crate::theme::*;
use crate::ui::{TAG_RADIUS, main_button, quiet_button};
use dv_core::model::LineKind;
use dv_navigation::Hit;
use dv_navigation::servers::Known;
use gpui::{
    AnimationExt, AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, div, font, prelude::FluentBuilder, px,
};
use std::time::Duration;

/// From the edges of the diff, at least.
const MARGIN: f32 = 10.;
/// Under (or over) the name.
const OFF: f32 = 6.;
const H_HEADER: f32 = 34.;
const H_PLACE: f32 = 46.;
const H_TIP: f32 = 30.;

/// Something to show, and how large it is.
struct Card {
    el: AnyElement,
    w: f32,
    h: f32,
}

/// Something is going on.
pub fn spinner() -> impl IntoElement {
    let turns = gpui::Animation::new(Duration::from_millis(900)).repeat();
    app_icon("loader-circle").size(px(14.)).text_color(c(ICON_ACTIVE)).with_animation("spinner", turns, |icon, done| icon.rotate(gpui::percentage(done)))
}

/// A path with its folder dimmed, and a line.
fn place(path: &str, line: u32) -> gpui::Div {
    let (dir, name) = path.rsplit_once('/').map_or(("", path), |(d, n)| (d, n));
    let dir: SharedString = if dir.is_empty() { "".into() } else { format!("{dir}/").into() };
    div()
        .flex()
        .min_w_0()
        .items_center()
        .whitespace_nowrap()
        .child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG_DIM)).child(dir))
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
        .child(div().flex_none().font_family(MONO_FONT).text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(format!(":{line}")))
}

impl Review {
    fn status_letter(&self, beside: &Beside, path: &str) -> Option<impl IntoElement + use<>> {
        let base = self.side_of(&beside.name.spot.version).filter(|_| self.file.is_none())?;
        let status = self.doc.as_ref()?.diff.files[self.file_of(path, base)?].status;
        Some(crate::file_mark::letter(status))
    }

    /// A definition's first lines, under where they are.
    fn peek_card(&self, beside: &Beside, hit: &Hit, peek: Option<&Peek>, room: f32) -> Card {
        let m = metrics();
        let mono = font(MONO_FONT);
        let mut widest = 0f32;
        let lines: Vec<AnyElement> = peek.iter().flat_map(|p| p.lines.clone().map(move |l| (p, l as usize))).map(|(p, l)| {
            let line = &p.doc.diff.lines[l];
            let text = p.doc.display_text(l);
            let (shown, map) = expand_tabs(text);
            widest = widest.max(self.width_of(&shown));
            let at = |o: u32| crate::diff_pane::expanded_offset(text, map.as_deref(), o as usize);
            let runs = runs(text, p.doc.highlights.line(l), [0, 0], 0, &[], None, None).iter().map(|r| TextRun {
                len: at(r.end) - at(r.start),
                font: mono.clone(),
                color: ca(r.fg),
                background_color: None,
                underline: None,
                strikethrough: None,
            }).collect();
            let colors = line_colors(if p.added.contains(&line.new_no) { LineKind::Added } else { LineKind::Context });
            div()
                .h(px(m.line_h))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .when_some(colors.bg, |d, bg| d.bg(ca(bg)))
                .child(div().w(px(m.gutter_w)).flex_none().text_right().text_color(c(colors.number)).child(line.new_no.to_string()))
                .child(div().ml(px(16.)).child(StyledText::new(SharedString::from(shown.into_owned())).with_runs(runs)))
                .into_any_element()
        }).collect();
        let n = lines.len() as f32;
        let header = 250. + hit.path.len() as f32 * 7.;
        let w = (widest + m.gutter_w + 40.).max(header).clamp(320., 760.).min(room);
        let hint = |keys: &'static str, label: &'static str| div().flex().flex_none().items_center().gap(px(6.)).child(kbd(keys)).child(div().text_color(c(FG_DIM)).child(label));
        let code_h = if n > 0. { n * m.line_h + 12. } else { 0. };
        let el = glass::popover(
            div()
                .debug_selector(|| "peek".into())
                .w(px(w))
                .flex()
                .flex_col()
                .overflow_hidden()
                .text_size(tx(TEXT))
                .child(
                    div()
                        .h(px(H_HEADER))
                        .px(px(13.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .children(self.status_letter(beside, &hit.path))
                        .child(place(&hit.path, hit.line).flex_1())
                        .child(hint("⌘ click", "Go"))
                        .child(hint("R", "References")),
                )
                .when(n > 0., |d| {
                    d.child(
                        div()
                            .py(px(6.))
                            .border_t_1()
                            .border_color(ca(HAIRLINE))
                            .bg(c(WINDOW_BG))
                            // Inside the popover's edge.
                            .rounded_b(px(glass::SURFACE_RADIUS - 1.))
                            .font_family(MONO_FONT)
                            .text_size(px(m.code))
                            .overflow_hidden()
                            .children(lines),
                    )
                }),
        );
        Card { el: el.into_any_element(), w, h: H_HEADER + code_h }
    }

    /// Several definitions to choose from.
    fn places_card(&self, beside: &Beside, hits: &[Hit], room: f32, high: f32, cx: &mut Context<Self>) -> Card {
        let version = beside.name.spot.version.clone();
        let rows: Vec<AnyElement> = hits.iter().enumerate().map(|(i, hit)| {
            let to = spot_of(hit, &version);
            let rev = beside.name.rev.clone();
            div()
                .id(eid("definition", i))
                .debug_selector(move || format!("definition-{i}"))
                .h(px(ux(H_PLACE)))
                .px(px(10.))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(2.))
                .rounded(px(glass::ROW_RADIUS))
                .cursor_pointer()
                .hover(|s| s.bg(ca(HOVER_STRONG)))
                .child(div().flex().gap(px(7.)).text_size(tx(TEXT)).children(self.status_letter(beside, &hit.path)).child(place(&hit.path, hit.line)))
                .child(div().font_family(MONO_FONT).text_size(tx(SECONDARY)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(hit.text.trim().to_owned()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to(to.clone(), rev.clone(), cx)))
                .into_any_element()
        }).collect();
        let longest = hits.iter().map(|h| (h.path.len() as f32 * 7.2).max(self.width_of(h.text.trim()))).fold(0., f32::max);
        let w = (longest + 70.).clamp(320., 620.).min(room);
        let h = (hits.len() as f32 * ux(H_PLACE) + 10.).min(high);
        let el = glass::popover(div().id("definitions").w(px(w)).h(px(h)).p(px(5.)).flex().flex_col().overflow_y_scroll().children(rows));
        Card { el: el.into_any_element(), w, h }
    }

    /// A few words.
    fn tip_card(&self, text: SharedString, busy: bool, search: bool, cx: &mut Context<Self>) -> Card {
        let w = text.chars().count() as f32 * 7.2 + 30. + if busy { 24. } else { 0. } + if search { 150. } else { 0. };
        let el = glass::bar(
            div()
                .debug_selector(|| "note".into())
                .h(px(ux(H_TIP)))
                .px(px(13.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(tx(TEXT))
                .whitespace_nowrap()
                .when(busy, |d| d.child(spinner()))
                .child(text)
                .when(search, |d| {
                    d.child(div().text_color(c(FG_DIM)).child("·")).child(
                        div()
                            .id("note-search")
                            .debug_selector(|| "note-search".into())
                            .text_color(c(ICON_ACTIVE))
                            .cursor_pointer()
                            .child("Search repository")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                let symbol = this.nav.beside.as_ref().map(|b| b.name.symbol().to_owned());
                                this.search_repository_for(symbol, window, cx);
                            })),
                    )
                }),
        );
        Card { el: el.into_any_element(), w, h: ux(H_TIP) }
    }

    /// What a language server needs before it can be asked: to be there, and to be allowed here.
    fn need_card(&self, need: &Need, room: f32, cx: &mut Context<Self>) -> Card {
        let w = 400f32.min(room);
        let repository = need.repository.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let runs = match need.known {
            Some(Known::RustAnalyzer) => "Runs the build scripts and macros of ",
            Some(Known::Gopls) => "Runs go in ",
            _ => "Runs in ",
        };
        let size: SharedString = match need.install.map(Known::download_size) {
            Some(Some(mb)) => format!("{mb} MB").into(),
            Some(None) => "Built by your Go".into(),
            None => "".into(),
        };
        let installing = need.state == State::Installing;
        let failed = if let State::Failed(e) = &need.state { Some(e.clone()) } else { None };
        let label = match (need.install, &failed) {
            (None, _) => "Allow",
            (Some(_), None) => "Install and Allow",
            (Some(_), Some(_)) => "Try Again",
        };
        let asked = need.clone();
        let el = glass::popover(
            div()
                .debug_selector(|| "need".into())
                .w(px(w))
                .px(px(17.))
                .py(px(14.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(div().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).child(need.title.clone()))
                        .child(div().flex_1().font_family(MONO_FONT).text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(need.server.clone()))
                        .child(div().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(size)),
                )
                .child(
                    div()
                        .pt(px(8.))
                        .pb(px(13.))
                        .text_size(tx(TEXT))
                        .text_color(c(FG_DIM))
                        .map(|d| match &failed {
                            Some(e) => d.text_color(c(FG_DEL)).child(e.clone()),
                            None => d.flex().whitespace_nowrap().child(runs).child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG)).child(repository)).child("."),
                        }),
                )
                .child(
                    div()
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .when(installing, |d| d.text_size(tx(TEXT)).child(spinner()).child("Installing…"))
                        .when(!installing, |d| {
                            d.child(quiet_button("need-later", "Not Now").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.dismiss_beside(cx);
                            })))
                            .child(
                                main_button("need-allow", label, true)
                                    .debug_selector(|| "need-allow".into())
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.allow_server(&asked, cx))),
                            )
                        }),
                ),
        );
        Card { el: el.into_any_element(), w, h: 126. + if failed.is_some() { 20. } else { 0. } }
    }

    /// What shows beside the name that is pointed at or was asked about, over the diff.
    pub fn render_beside(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let beside = self.nav.beside.as_ref().filter(|b| b.visible)?.clone();
        let (row, side) = self.row_of_spot(&beside.name.spot)?;
        let at = *self.boxes(row, side, &beside.name.spot.range).first()?;
        let (height, line_h) = (self.viewport_height(), metrics().line_h);
        let y = at.y - self.scroll_y();
        if y < self.head_h() - line_h || y > height {
            return None;
        }
        let room = self.area_w - 2. * MARGIN;
        let (below, above) = (height - y - line_h - OFF - MARGIN, y - self.head_h() - OFF);
        let card = match &beside.shows {
            Shows::Nothing | Shows::Discovering | Shows::Previewing => return None,
            Shows::Looking => {
                let busy = dv_navigation::progress().map_or_else(|| "Looking up…".into(), SharedString::from);
                self.tip_card(busy, true, false, cx)
            }
            Shows::Note(text, search) => self.tip_card(text.clone(), false, *search && beside.stays, cx),
            Shows::Needs(need) => self.need_card(need, room, cx),
            Shows::Answer(a) => match &a.results.definitions[..] {
                [] => return None,
                [one] => self.peek_card(&beside, one, a.peek.as_ref(), room),
                many => self.places_card(&beside, many, room, below.max(above), cx),
            },
        };
        let left = (at.x - 12.).min(self.area_w - card.w - MARGIN).max(MARGIN);
        let top = if card.h <= below || below >= above { y + line_h + OFF } else { y - card.h - OFF };
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .when(beside.stays, |d| d.occlude().on_mouse_down(MouseButton::Left, |_, window, cx| {
                    // The diff keeps the keys.
                    window.prevent_default();
                    cx.stop_propagation();
                }))
                .child(card.el)
                .into_any_element(),
        )
    }

    /// The link under the pointer and the name gone to, over the code; `clip` is where the rows
    /// drawn start.
    pub fn render_marks(&self, clip: f32) -> Vec<AnyElement> {
        let line_h = metrics().line_h;
        let mut out = Vec::new();
        let link = self.nav.beside.as_ref().filter(|b| !matches!(&b.shows, Shows::Note(..)) || b.stays);
        // While ⌘ points at a name that was not looked up yet there is no telling.
        let link = link.filter(|b| b.stays || matches!(b.shows, Shows::Answer(_)) || !self.will_look_up(&b.name));
        if let Some(b) = link
            && let Some((row, side)) = self.row_of_spot(&b.name.spot)
        {
            let color = self.color_of(row, side, b.name.spot.range.start);
            for at in self.boxes(row, side, &b.name.spot.range) {
                out.push(
                    div()
                        .debug_selector(|| "link".into())
                        .absolute()
                        .left(px(at.x))
                        .top(px(at.y - clip))
                        .w(px(at.w))
                        .h(px(line_h))
                        .when(!b.stays, |d| d.cursor_pointer())
                        .child(div().absolute().left_0().right_0().bottom(px(1.)).h(px(1.5)).rounded(px(1.)).bg(color))
                        .into_any_element(),
                );
            }
        }
        if let Some(spot) = &self.nav.landed
            && let Some((row, side)) = self.row_of_spot(spot)
        {
            for at in self.boxes(row, side, &spot.range) {
                out.push(
                    div()
                        .debug_selector(|| "landed".into())
                        .absolute()
                        .left(px(at.x - 3.))
                        .top(px(at.y - clip + 1.))
                        .w(px(at.w + 6.))
                        .h(px(line_h - 2.))
                        .rounded(px(TAG_RADIUS))
                        .border_2()
                        .border_color(c(MATCH_EDGE))
                        .bg(ca(LANDED_BG))
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The colour that byte `at` of a row's text is drawn in.
    fn color_of(&self, row: usize, side: crate::selection::SelSide, at: usize) -> gpui::Hsla {
        let Some(doc) = &self.doc else { return c(FG) };
        let Some(line) = crate::selection::side_line(doc, row, side) else { return c(FG) };
        let text = doc.display_text(line as usize);
        let runs = runs(text, doc.highlights.line(line as usize), [0, 0], 0, &[], None, None);
        runs.iter().find(|r| (r.start as usize..r.end as usize).contains(&at)).map_or(c(FG), |r| ca(r.fg))
    }
}

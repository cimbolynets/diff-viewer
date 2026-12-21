//! What shows beside a name in the code: where it is defined, or why that can't be told.

use crate::diff_pane::{HBAR_H, eid, expand_tabs};
use crate::glass;
use crate::language_servers::State;
use crate::navigation::{Beside, Need, Peek, PeekPos, Shows, selected_in, spot_of};
use crate::review::{Review, app_icon, kbd};
use crate::theme::*;
use crate::ui::{TAG_RADIUS, main_button, quiet_button};
use dv_core::model::LineKind;
use dv_navigation::Hit;
use dv_navigation::servers::Known;
use gpui::{
    AnimationExt, AnyElement, AppContext, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, div, prelude::FluentBuilder, px,
};
use std::time::Duration;

/// Over the card, a wheel that goes sideways is the card's ([`Review::card_wheel`]), before what is
/// in it has it: its list takes one with shift (no sideways in it) for down.
fn sideways_first(review: gpui::WeakEntity<Review>) -> impl IntoElement {
    let listen = move |bounds: gpui::Bounds<gpui::Pixels>, _: (), window: &mut gpui::Window, _: &mut gpui::App| {
        window.on_mouse_event(move |ev: &gpui::ScrollEvent, phase, _, cx| {
            if phase == gpui::DispatchPhase::Capture && bounds.contains(&ev.position) && crate::smooth::sideways(ev).is_some() {
                cx.stop_propagation();
                review.update(cx, |this, cx| this.card_wheel(ev, cx)).ok();
            }
        });
    };
    gpui::canvas(|_, _, _| (), listen).absolute().inset_0()
}

/// From the edges of the diff, at least.
const MARGIN: f32 = 10.;
/// Under (or over) the name.
const OFF: f32 = 6.;
const H_HEADER: f32 = 34.;
const H_PLACE: f32 = 46.;
const H_TIP: f32 = 30.;
/// How many lines of a definition its card shows: the rest scroll.
const PEEK_SHOWN: usize = 16;
/// Between a line's number and its text there.
pub const PEEK_GAP: f32 = 16.;
/// After its widest line's end.
const PEEK_PAD: f32 = 24.;

/// Where the bar under a card's lines is (from the card's left edge), how long, and what of
/// how much it shows; the thumb's length.
#[derive(Clone, Copy)]
pub struct PeekBar {
    left: f32,
    track: f32,
    view: f32,
    content: f32,
    thumb: f32,
}

impl PeekBar {
    fn new(left: f32, track: f32, view: f32, content: f32) -> PeekBar {
        PeekBar { left, track, view, content, thumb: crate::ui::thumb(track, view, content, 0.).1 }
    }
}

/// Something to show, and how large it is.
struct Card {
    el: AnyElement,
    w: f32,
    h: f32,
}

impl Review {
    /// Under a card's lines wider than it: how far they are scrolled sideways, and a thumb to
    /// drag (a press beside it takes it there).
    fn peek_bar(&self, bar: PeekBar, x: f32, cx: &mut Context<Self>) -> AnyElement {
        let (start, thumb) = crate::ui::thumb(bar.track, bar.view, bar.content, x);
        div()
            .id("peek-hbar")
            .debug_selector(|| "peek-hbar".into())
            .group("peek-hbar")
            .absolute()
            .bottom_0()
            .left(px(bar.left))
            .w(px(bar.track))
            .h(px(HBAR_H))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.peek_bar_to(bar, f32::from(ev.position.x), true, cx);
                }),
            )
            .on_drag(bar, |_, _, _, cx| cx.new(|_| crate::ui::Nothing))
            .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<PeekBar>, _, cx| {
                let bar = *ev.drag(cx);
                this.peek_bar_to(bar, f32::from(ev.event.position.x), false, cx);
            }))
            .child(
                div()
                    .absolute()
                    .left(px(start))
                    .w(px(thumb))
                    .bottom(px(2.))
                    .h(px(6.))
                    .rounded(px(5.))
                    .bg(ca(THUMB))
                    .group_hover("peek-hbar", |s| s.h(px(9.)).bg(ca(THUMB_HOVER))),
            )
            .into_any_element()
    }

    /// The pointer, at window x `at`, pressed (`press`) or dragged the card's bar.
    fn peek_bar_to(&mut self, bar: PeekBar, at: f32, press: bool, cx: &mut Context<Self>) {
        let Some(b) = self.nav.beside.as_mut() else { return };
        let Some(code) = b.view.code_at.get() else { return };
        let at = at - f32::from(code.left()) - bar.left;
        if press {
            let start = crate::ui::thumb(bar.track, bar.view, bar.content, b.view.x).0;
            b.view.grab = if (start..=start + bar.thumb).contains(&at) { at - start } else { bar.thumb / 2. };
        }
        let x = crate::ui::thumb_scroll(bar.track, bar.view, bar.content, bar.thumb, at - b.view.grab);
        self.set_card_x(x, cx);
    }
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

    /// A definition's lines, under where they are: as many as it has, up to [`PEEK_SHOWN`] and
    /// the room `high`; the rest scroll.
    fn peek_card(&self, beside: &Beside, hit: &Hit, peek: Option<&Peek>, room: f32, high: f32, cx: &mut Context<Self>) -> Card {
        let m = metrics();
        let n = peek.map_or(0, |p| p.lines.len());
        // As wide as its widest line, in columns of the code's font.
        let cols = |p: &Peek, l: u32| expand_tabs(p.doc.display_text(l as usize)).0.chars().map(crate::wrap::char_cols).sum::<usize>();
        let widest = peek.iter().flat_map(|p| p.lines.clone().map(move |l| cols(p, l))).max().unwrap_or(0) as f32 * m.char_w;
        let header = 250. + hit.path.len() as f32 * 7.;
        let w = (widest + m.gutter_w + PEEK_GAP + PEEK_PAD).max(header).clamp(320., 760.).min(room);
        // Lines wider than it has room for (inside its edge) scroll sideways.
        let view_w = w - 2. - m.gutter_w - PEEK_GAP;
        let x_max = (widest + PEEK_PAD - view_w).max(0.);
        beside.view.x_max.set(x_max);
        let x = beside.view.x.min(x_max);
        let bar = x_max > 0.;
        let hint = |keys: &'static str, label: &'static str| div().flex().flex_none().items_center().gap(px(6.)).child(kbd(keys)).child(div().text_color(c(FG_DIM)).child(label));
        let fits = ((high - H_HEADER - 12.) / m.line_h).floor().max(1.) as usize;
        let shown = n.min(PEEK_SHOWN).min(fits);
        // Its bar goes under the lines.
        let below = if bar { HBAR_H } else { 6. };
        let code_h = if n > 0 { shown as f32 * m.line_h + 6. + below } else { 0. };
        let code = peek.filter(|_| n > 0).cloned().map(|p| {
            let sel = beside.view.sel;
            let mut lines = gpui::uniform_list("peek-lines", n, move |range, _, _| range.map(|i| peek_line(&p, i, sel, x)).collect::<Vec<_>>())
                .track_scroll(&beside.view.scroll)
                .h(px(shown as f32 * m.line_h))
                // Text to select, as the diff's is; its numbers keep the arrow.
                .cursor_text()
                .debug_selector(|| "peek-code".into());
            // Sideways is the card's own (`card_wheel`): the list would take it for down.
            lines.style().restrict_scroll_to_axis = Some(true);
            let handle = beside.view.scroll.0.borrow().base_handle.clone();
            div()
                .relative()
                .pt(px(6.))
                .pb(px(below))
                .border_t_1()
                .border_color(ca(HAIRLINE))
                .bg(c(WINDOW_BG))
                // Inside the popover's edge.
                .rounded_b(px(glass::SURFACE_RADIUS - 1.))
                .in_code_font()
                .text_size(px(m.code))
                .overflow_hidden()
                .child(div().relative().child(lines).child(crate::ui::scrollbar("peek-vbar", &handle)).child(crate::ui::measured(&beside.view.code_at, cx.entity_id())))
                .when(bar, |d| d.child(self.peek_bar(PeekBar::new(m.gutter_w + PEEK_GAP, view_w - 6., view_w, view_w + x_max), x, cx)))
        });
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
                .children(code),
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
                .child(div().in_code_font().text_size(tx(SECONDARY)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(hit.text.trim().to_owned()))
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
                            d.child(quiet_button("need-later", "Not Now").debug_selector(|| "need-later".into()).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.not_now(cx))))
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
                // Where it is defined its lines are there already; a click lists where it is used.
                defs if defs.iter().any(|d| beside.name.is_at(d)) => return None,
                [] => return None,
                [one] => self.peek_card(&beside, one, a.peek.as_ref(), room, below.max(above), cx),
                many => self.places_card(&beside, many, room, below.max(above), cx),
            },
        };
        let left = (at.x - 12.).min(self.area_w - card.w - MARGIN).max(MARGIN);
        let top = if card.h <= below || below >= above { y + line_h + OFF } else { y - card.h - OFF };
        Some(
            div()
                .id("beside")
                .absolute()
                .left(px(left))
                .top(px(top))
                // It takes the pointer: what is under it is neither pointed at, clicked nor scrolled.
                .occlude()
                .on_hover(cx.listener(|this, over: &bool, window, cx| this.on_card(*over, window.mouse_position(), window, cx)))
                // Held, it stays till let go, wherever the pointer goes meanwhile.
                .capture_any_mouse_down(cx.listener(|this, ev: &gpui::MouseDownEvent, _, _| {
                    if ev.button == MouseButton::Left {
                        this.hold_card();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    // The diff keeps the keys.
                    window.prevent_default();
                    cx.stop_propagation();
                    this.card_press(ev, cx);
                }))
                .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.card_drag(ev.position, cx);
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseUpEvent, window, cx| this.card_release(ev.position, window, cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseUpEvent, window, cx| this.card_release(ev.position, window, cx)))
                .child(card.el)
                .child(sideways_first(cx.entity().downgrade()))
                .child(crate::ui::measured(&beside.view.card_at, cx.entity_id()))
                .into_any_element(),
        )
    }

    /// The link under the pointer (with ⌘) and the name gone to, over the code; `clip` is where
    /// the rows drawn start.
    pub fn render_marks(&self, clip: f32) -> Vec<AnyElement> {
        let line_h = metrics().line_h;
        let mut out = Vec::new();
        let link = self.nav.beside.as_ref().filter(|b| b.stays || b.link && !matches!(&b.shows, Shows::Note(..)));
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

/// Line `i` of a definition's card, with what of it is selected.
fn peek_line(p: &Peek, i: usize, sel: Option<(PeekPos, PeekPos)>, x: f32) -> AnyElement {
    let m = metrics();
    let l = p.lines.start as usize + i;
    let line = &p.doc.diff.lines[l];
    let text = p.doc.display_text(l);
    let (shown, map) = expand_tabs(text);
    let at = |o: u32| crate::diff_pane::expanded_offset(text, map.as_deref(), o as usize);
    let mono = code_font();
    let runs = runs(text, p.doc.highlights.line(l), [0, 0], 0, &[], None, selected_in(sel, i as u32, text.len()))
        .iter()
        .map(|r| TextRun { len: at(r.end) - at(r.start), font: mono.clone(), color: ca(r.fg), background_color: r.bg.map(ca), underline: None, strikethrough: None })
        .collect();
    let colors = line_colors(if p.added.contains(&line.new_no) { LineKind::Added } else { LineKind::Context });
    let text = div().debug_selector(move || format!("peek-text-{i}")).flex_none().relative().left(px(-x)).child(StyledText::new(SharedString::from(shown.into_owned())).with_runs(runs));
    div()
        .debug_selector(move || format!("peek-line-{i}"))
        .w_full()
        .h(px(m.line_h))
        .flex()
        .items_center()
        .whitespace_nowrap()
        .when_some(colors.bg, |d, bg| d.bg(ca(bg)))
        .child(div().debug_selector(move || format!("peek-number-{i}")).w(px(m.gutter_w)).flex_none().text_right().text_color(c(colors.number)).cursor_default().child(line.new_no.to_string()))
        // Scrolled sideways, the text goes under its edge; the numbers stay.
        .child(div().ml(px(PEEK_GAP)).flex_1().min_w_0().h_full().flex().items_center().overflow_hidden().child(text))
        .into_any_element()
}

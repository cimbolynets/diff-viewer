//! Development only (`--features dev-tools`): every shared piece of the interface in each of its
//! states, over the window. The script step `gallery` opens it (see `dev.rs`). The pieces are in
//! cells of one size, so that a script can point at any of them.

use crate::glass::{self, Glass};
use crate::popup;
use crate::review::{app_icon, kbd};
use crate::theme::*;
use crate::ui::*;
use gpui::{AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window, div, px};
use gpui_component::input::InputState;
use gpui_component::{Icon, IconName};

/// Where the cells start, their size, and how many are in a line.
const AT: (f32, f32) = (24., 64.);
const CELL: (f32, f32) = (236., 58.);
const COLUMNS: usize = 7;

pub struct Gallery {
    empty: Entity<InputState>,
    typed: Entity<InputState>,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Gallery {
        Gallery {
            empty: cx.new(|cx| InputState::new(window, cx).placeholder("Placeholder")),
            typed: cx.new(|cx| InputState::new(window, cx).default_value("typed in")),
        }
    }

    fn pieces(&self, window: &Window, cx: &mut Context<Self>) -> Vec<(&'static str, AnyElement)> {
        let icon = || app_icon("sliders-horizontal");
        let plus = || Icon::new(IconName::Plus);
        let row = |id: &'static str, on: bool| div().w(px(200.)).h(px(30.)).child(popup::row(id, on).child(popup::mark().child(repo_dot(0x5aa9ff))).child("Row").child(div().flex_1()).child(popup::aside("aside")));
        let segs = |id: &'static str, on: bool, enabled: bool| {
            let one = |n: &'static str, on: bool| segment(gpui::SharedString::from(format!("{id}-{n}")), n, on, enabled);
            segments().child(one("One", on)).child(one("Two", false))
        };
        let line = || div().flex().items_center().gap(px(8.));
        vec![
            ("icon_button", icon_button("g-icon", icon()).into_any_element()),
            ("icon_button_if, off", icon_button_if("g-icon-off", icon(), false).into_any_element()),
            ("lit", lit(icon_button("g-lit", icon()), true).into_any_element()),
            ("icon_button, capsule", line().child(glass::capsule(icon_button("g-capsule", icon()))).into_any_element()),
            ("icon_button_busy", icon_button_busy("g-icon-busy", icon(), "g-icon-turning").into_any_element()),
            ("busy", busy("g-busy", "Loading…").into_any_element()),
            ("inner_button", inner_button("g-inner", Icon::new(IconName::Close)).into_any_element()),
            ("sign_toggle", sign_toggle("g-sign", "Aa", false).into_any_element()),
            ("sign_toggle, on", sign_toggle("g-sign-on", "Aa", true).into_any_element()),
            ("text_button", text_button("g-text", "Button").into_any_element()),
            ("button with an icon", button("g-with-icon").child(plus().size(px(14.))).child("Button").into_any_element()),
            ("button_if, off", button_if("g-off", false).child("Button").into_any_element()),
            ("picker_button", picker_button("g-picker", false).child("Picked").child(arrow()).into_any_element()),
            ("picker_button, open", picker_button("g-picker-open", true).child("Picked").child(arrow()).into_any_element()),
            ("quiet_button", quiet_button("g-quiet", "Cancel").into_any_element()),
            ("main_button", main_button("g-main", "Comment", true).into_any_element()),
            ("main_button, off", main_button("g-main-off", "Comment", false).into_any_element()),
            ("pill", pill("g-pill", c(LOCAL_FG), ca(LOCAL_BG)).child("Pill").into_any_element()),
            ("segments", segs("g-segs", true, true).into_any_element()),
            ("segments, off", segs("g-segs-off", false, false).into_any_element()),
            ("equal segments", div().w(px(200.)).child(segments().child(equal(segment("g-eq-1", "One", true, true))).child(equal(segment("g-eq-2", "The other", false, true)))).into_any_element()),
            ("check_box", line().child(check_box(false)).child(check_box(true)).into_any_element()),
            ("radio", line().child(radio(false)).child(radio(true)).into_any_element()),
            ("switch", switch("g-switch", false, true, |_| ()).into_any_element()),
            ("switch, on", switch("g-switch-on", true, true, |_| ()).into_any_element()),
            ("switch, off", switch("g-switch-off", true, false, |_| ()).opacity(UNAVAILABLE).into_any_element()),
            ("stepper", stepper("g-step", "13".into(), [true, true], |_, _| ()).into_any_element()),
            ("stepper, at its end", stepper("g-step-end", "20".into(), [true, false], |_, _| ()).into_any_element()),
            ("text_field", text_field(&self.empty, window, cx).w(px(200.)).into_any_element()),
            ("text_field, typed in", text_field(&self.typed, window, cx).w(px(200.)).into_any_element()),
            ("popup::row", row("g-row", false).into_any_element()),
            ("popup::row, on", row("g-row-on", true).into_any_element()),
            ("popup::label", div().w(px(200.)).h(px(30.)).child(popup::label("Label", 1234)).into_any_element()),
            ("heading", heading("Heading").into_any_element()),
            ("note", note("A note").into_any_element()),
            ("kbd", line().child(kbd("esc")).child(kbd("⇧⌘P")).into_any_element()),
            ("glass::label", glass::label("On the background").into_any_element()),
            ("tag", line().child(tag("generated", FG_DIM, NUMBER_BG)).child(tag("unpushed", OUTDATED_FG, OUTDATED_BG)).into_any_element()),
            ("new_tag", line().child(new_tag(1)).child(new_tag(12)).into_any_element()),
            (
                "count_box",
                line()
                    .child(count_box("g-count".into(), false, "3".into(), false, 1))
                    .child(count_box("g-count-new".into(), false, "3".into(), true, 1))
                    .child(count_box("g-count-icon".into(), true, "12".into(), true, 2))
                    .into_any_element(),
            ),
            ("uncommitted", uncommitted(7).into_any_element()),
            ("repo_dot", line().children([0x5aa9ff, 0xffb340, 0xc49bff, 0x5fd17a, 0xff8a80].map(repo_dot)).into_any_element()),
            ("glass_field, bare", div().w(px(200.)).h(px(CONTROL_H)).glass_field(false).into_any_element()),
        ]
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cells = self.pieces(window, cx).into_iter().enumerate().map(|(i, (name, piece))| {
            div()
                .absolute()
                .left(px(AT.0 + (i % COLUMNS) as f32 * CELL.0))
                .top(px(AT.1 + (i / COLUMNS) as f32 * CELL.1))
                .w(px(CELL.0))
                .h(px(CELL.1))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(4.))
                .child(div().text_size(tx(SMALL)).text_color(c(FG_DIM)).child(name))
                .child(piece)
        });
        let cells: Vec<_> = cells.collect();
        let wide = AT.0 + COLUMNS as f32 * CELL.0;
        let below = AT.1 + cells.len().div_ceil(COLUMNS) as f32 * CELL.1 + 16.;
        let toasts = [("Fetched origin: 2 updated", true), ("Can't fetch origin", false)];
        let toasts = toasts.into_iter().enumerate().map(|(i, (says, done))| toast(says.into(), done, i as u64, false, |_, _, _| ()));
        glass::popover(
            div()
                .id("gallery")
                .absolute()
                .left(px(24.))
                .top(px(24.))
                .occlude()
                .w(px(wide))
                .h(px(below + 170.))
                .text_size(tx(TEXT))
                .text_color(c(FG))
                .child(div().absolute().left(px(AT.0)).top(px(20.)).text_size(tx(HEADLINE)).child("Gallery"))
                .children(cells)
                .child(div().absolute().left(px(AT.0)).top(px(below)).flex().flex_col().items_start().gap(px(12.)).children(toasts))
                .child(div().absolute().left(px(AT.0 + 2. * CELL.0)).top(px(below - 24.)).w(px(620.)).h(px(180.)).child(error_panel(
                    "Can't read the repository",
                    "fatal: not a git repository",
                    vec![text_button("g-again", "Try again").into_any_element()],
                )))
                .child(
                    div().absolute().left(px(AT.0 + 5. * CELL.0)).top(px(below)).child(glass::popover(
                        popup::frame("g-popup", 400.).child(popup::search(&self.empty, false, None)).child(popup::note("Nothing found")).child(popup::foot(&[("↵", "Open")])),
                    )),
                ),
        )
    }
}

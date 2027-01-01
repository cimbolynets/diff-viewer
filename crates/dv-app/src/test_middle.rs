//! Whether what is in a control is in its middle, on screens of every scale: measured on the pixels drawn.

use crate::theme::{FG, HOVER_STRONG, Metrics, TEXT, set_metrics, set_mode, tx};
use crate::{popup, side_panel, ui};
use gpui::{AnyElement, App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Pixels, Render, Styled, Window, black, canvas, div, px, relative, size, transparent_black, white};
use gpui_component::{Icon, IconName, Theme, input::InputState};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// From one control to the next, and their room: whole pixels at every scale.
const STEP: f32 = 48.;
const LEFT: f32 = 8.;
const WIDE: f32 = 200.;

/// Capitals have as much room over them in a line as under them.
const SAYS: &str = "HHH";

struct Sheet {
    input: Entity<InputState>,
    /// How far into a pixel of the screen the controls start.
    into: f32,
    drawn: Drawn,
}

/// Where each control was drawn.
type Drawn = Rc<RefCell<Vec<(&'static str, Bounds<Pixels>)>>>;

fn controls(input: &Entity<InputState>, window: &Window, cx: &App) -> Vec<(&'static str, AnyElement)> {
    let cross = || Icon::new(IconName::Plus);
    vec![
        ("icon button", ui::icon_button("icon", cross()).into_any_element()),
        ("icon held by another", div().size(px(ui::CONTROL_H)).flex().items_center().justify_center().child(div().child(cross().size(px(16.)))).into_any_element()),
        ("icon in a field", ui::inner_button("inner", cross()).into_any_element()),
        ("knob of a switch", ui::switch("switch", true, true, |_| ()).into_any_element()),
        ("sign", ui::sign_toggle("sign", "H", false).font_family("JetBrains Mono").into_any_element()),
        ("button", ui::quiet_button("button", SAYS).into_any_element()),
        ("pill", ui::pill("pill", black(), transparent_black()).child(SAYS).into_any_element()),
        ("segment", ui::segments().child(ui::segment("segment", SAYS, false, true)).into_any_element()),
        ("tag", ui::tag(SAYS, FG, HOVER_STRONG).into_any_element()),
        ("field", ui::text_field(input, window, cx).w(px(WIDE)).into_any_element()),
        ("search", side_panel::search_field(input, window, cx).w(px(WIDE)).into_any_element()),
        ("search in a menu", popup::menu_search(input, None, cx).w(px(WIDE)).into_any_element()),
    ]
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // As the root of the app's window does.
        window.set_rem_size(Theme::global(cx).font_size);
        self.drawn.borrow_mut().clear();
        let into = |room: f32| relative(self.into / (room * window.scale_factor()));
        let put = |(i, (name, control)): (usize, (&'static str, AnyElement))| {
            let drawn = self.drawn.clone();
            let keep = canvas(move |bounds, _, _| drawn.borrow_mut().push((name, bounds)), |_, _, _, _| {}).absolute().inset_0();
            let control = div().absolute().left(into(WIDE)).top(into(STEP)).child(control).child(keep);
            div().absolute().left(px(LEFT)).top(px(LEFT + STEP * i as f32)).w(px(WIDE)).h(px(STEP)).child(control)
        };
        let all = controls(&self.input, window, cx).into_iter().enumerate().map(put).collect::<Vec<_>>();
        div().size_full().relative().font_family("JetBrains Mono").bg(white()).text_size(tx(TEXT)).text_color(black()).children(all)
    }
}

/// How far right and down of the middle of `area` (from the left, from the top, width, height) the ink
/// in it is, in pixels, leaving out so much on the left, on the right, and over and under it. Its edges count by how much they
/// cover of their pixels. None without any.
fn off(image: &image::RgbaImage, [x, y, w, h]: [f32; 4], [left, right, edge]: [f32; 3]) -> Option<[f32; 2]> {
    let of = |from: f32, to: f32| from.round() as u32..to.round() as u32;
    let (across, down) = (of(x + left, x + w - right), of(y + edge, y + h - edge));
    let light = |x, y| image.get_pixel(x, y).0[..3].iter().map(|&v| v as i32).sum::<i32>();
    // The ground can change from top to bottom.
    let ink = |x, y| (light(x, y) - light(across.start, y)).abs() as f32;
    let columns: Vec<f32> = across.clone().map(|x| down.clone().map(|y| ink(x, y)).fold(0., f32::max)).collect();
    let rows: Vec<f32> = down.clone().map(|y| across.clone().map(|x| ink(x, y)).fold(0., f32::max)).collect();
    let most = rows.iter().copied().fold(0., f32::max);
    if most < 60. {
        return None;
    }
    let middle = |lines: &[f32], from: u32| {
        let inked = |v: &f32| *v > 0.08 * most;
        let (first, last) = (lines.iter().position(inked).unwrap(), lines.iter().rposition(inked).unwrap());
        from as f32 + (first as f32 + 1. - lines[first] / most + last as f32 + lines[last] / most) / 2.
    };
    Some([middle(&columns, across.start) - x - w / 2., middle(&rows, down.start) - y - h / 2.])
}

/// As far as whole pixels allow: an icon exactly, a line of text to half a pixel. Text can be one off
/// where the screen has two pixels for one, and in a control that starts within a pixel: as high as its
/// line, it is laid out like what only holds the text.
#[test]
fn what_is_in_a_control_is_in_its_middle_at_every_scale_of_the_screen() {
    let mut cx = crate::test_render::context_with(crate::system::renderer, Arc::new(crate::assets::Assets));
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx.text_system());
        set_mode(crate::themes::ColorTheme::Default, true, 13., 12., cx);
    });
    let drawn = Drawn::default();
    let kept = drawn.clone();
    let window = cx.open_window(size(px(WIDE + 2. * LEFT), px(STEP * 13.)), |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value("HHHH"));
        cx.new(|_| Sheet { input, into: 0., drawn: kept })
    }).unwrap();
    let mut apart = Vec::new();
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        cx.simulate_window_scale_factor_change(window.into(), scale);
        for (ui, into) in [12., 13., 14., 16.].into_iter().flat_map(|ui| [(ui, 0.), (ui, 0.5)]) {
            cx.update(|cx| {
                set_mode(crate::themes::ColorTheme::Default, true, ui, 12., cx);
                set_metrics(Metrics::new(12., ui, 7.2).on_screen(scale));
                window.update(cx, |sheet, _, cx| {
                    sheet.into = into;
                    cx.notify();
                }).unwrap();
            });
            cx.run_until_parked();
            let image = cx.capture_screenshot(window.into()).unwrap();
            for &(name, b) in drawn.borrow().iter() {
                let mut area = [b.left(), b.top(), b.size.width, b.size.height].map(|v| f32::from(v) * scale);
                if name == "search in a menu" {
                    // Without the line under it.
                    area[3] -= crate::theme::hairline_w() * scale;
                }
                // Without its outline, and a field's magnifier and key.
                let aside = match name {
                    "field" => [10., 60., 4.],
                    "search" => [27., 60., 4.],
                    "search in a menu" => [40., 60., 4.],
                    "knob of a switch" => [11., 9., 1.],
                    _ => [4., 4., 2.],
                };
                let [x, y] = off(&image, area, aside.map(|v| v * scale)).unwrap_or_else(|| panic!("{name}, text {ui} at {scale}: nothing is drawn"));
                let fine = if name.starts_with("icon") { x.abs().max(y.abs()) < 0.05 } else if name.starts_with("knob") { y.abs() < 0.1 } else { y.abs() < if scale == 2. { 1.3 } else if into > 0. { 1. } else { 0.6 } };
                if !fine {
                    apart.push(format!("{name}, text {ui} at {scale}, {into} into a pixel: {x:+.2} {y:+.2}"));
                }
            }
        }
    }
    assert!(apart.is_empty(), "{} are off:\n{}", apart.len(), apart.join("\n"));
}

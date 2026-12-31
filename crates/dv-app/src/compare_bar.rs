//! The comparison bar (presets, base and target with LOCAL/REMOTE, swap) and the
//! compare options popover (⌘L).

use crate::commits_view::plural;
use crate::diff_pane::eid;
use crate::ref_picker::PickSide;
use crate::review::{Review, app_icon, kbd};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::{
    CONTROL_H, UNAVAILABLE, RowExt, TipExt, arrow, button, check_box, heading, icon_button, icon_button_if, lit, picker_button, pill, radio, segment,
    segments, text_button, uncommitted,
};
use dv_core::compare::{Comparison, Loc, Preset, Side};
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};

/// Advance of the mono font at 12 px, for widths reserved in characters.
const MONO_CH: f32 = 7.25;
/// How wide LOCAL and REMOTE are, and the room beside them in a ref's button.
const LOC_W: f32 = 56.;
const LOC_GAPS: f32 = 11.;

fn loc_colors(loc: Loc) -> (Hsla, Hsla) {
    match loc {
        Loc::Local => (ca(LOCAL_BG), c(LOCAL_FG)),
        Loc::Remote => (ca(REMOTE_BG), c(REMOTE_FG)),
    }
}

pub fn preset_key(p: Preset) -> &'static str {
    match p {
        Preset::Uncommitted => "⌥1",
        Preset::LocalBase => "⌥2",
        Preset::RemoteBase => "⌥3",
        Preset::Upstream => "⌥4",
        Preset::RemotePr => "⌥5",
        Preset::Custom => "",
    }
}

impl Review {
    pub fn render_compare_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Over the files, from their cards' edge to the other, beside the panels.
        let edges = 2. * crate::diff_pane::CARD_INSET + crate::ruler::RULER_W + crate::ruler::RULER_INSET;
        let bar = div().flex_none().pl(px(crate::diff_pane::CARD_INSET)).pr(px(edges - crate::diff_pane::CARD_INSET)).pb(px(UNDER_COMPARE_BAR - crate::diff_pane::CARD_GAP));
        let line = || div().h(px(COMPARE_BAR_H)).pt(px(crate::glass::GAP)).flex().items_center().gap(px(10.));
        let Some(subject) = &self.subject else { return bar.child(line()) };
        let p = crate::ui::panels(cx);
        let room = f32::from(crate::ui::inside(window).size.width) - if p.sidebar_open { p.sidebar_w } else { 0. } - if p.side_open { p.side_w } else { 0. };
        let ctx = subject.ref_context();
        let cmp = self.cmp;
        let explicit = self.explicit.is_some();

        let custom_on = explicit || cmp.preset == Preset::Custom;
        // The one in use stays in view, until they are scrolled by hand.
        let used = if custom_on { Preset::ALL.len() } else { Preset::ALL.iter().position(|&p| p == cmp.preset).unwrap_or(0) };
        if self.presets_scrolled.get() != Some(used) {
            self.presets_scrolled.set(None);
            self.preset_scroll.scroll_to_item(used);
        }
        // In a narrow window the refs are cut short first, then the bar takes two lines: the
        // presets scroll only where even a line of their own is too narrow for them.
        let gives_way = |mut el: gpui::Div| {
            el.style().flex_shrink = Some(100.);
            el
        };
        // Room for any one of them, the one in use in view.
        let presets_least = ux(110.);
        // How many files are uncommitted, of the branch itself: not of what is checked out instead.
        let uncommitted_files = if subject.is_available(Preset::Uncommitted) { self.dirty } else { 0 };
        // And for all of them, each with its padding rounded to whole pixels.
        let presets_full = crate::ui::segments_width(Preset::ALL.iter().chain([&Preset::Custom]).map(|p| p.label()), window) + 5.
            + if uncommitted_files > 0 { 16. + uncommitted_files.to_string().len() as f32 * MONO_CH * metrics().ui } else { 0. };
        // Short of a little room in a line of their own, they move closer together.
        let own_line = room - edges - CONTROL_H - 2. - 2. * 10.;
        let pad = crate::ui::SEGMENT_PAD - ((presets_full - own_line) / (2. * (Preset::ALL.len() + 1) as f32)).clamp(0., 4.);
        let presets = div().id("presets").flex().gap(px(crate::ui::SEGMENTS_GAP)).min_w_0().overflow_x_scroll().track_scroll(&self.preset_scroll);
        let presets = presets.on_scroll(cx.listener(move |this, _, _, _| this.presets_scrolled.set(Some(used)))).children(Preset::ALL.iter().map(|&p| {
            let on = !explicit && cmp.preset == p;
            let enabled = subject.is_available(p);
            segment(eid("preset", p as usize), p.label(), on, enabled)
                .debug_selector(move || format!("preset-{}", p as usize))
                .flex_none()
                .px(px(pad))
                .when(p == Preset::Uncommitted && uncommitted_files > 0, |d| d.child(uncommitted(uncommitted_files).text_color(c(if on { FG_ON } else { WIP_ON_CLEAR })).debug_selector(|| "preset-uncommitted-count".into())))
                .when(enabled, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_preset(p, cx))))
        }));
        let presets = presets.child(
            segment("preset-custom", "Custom", custom_on, true)
                .debug_selector(|| "preset-custom".into())
                .flex_none()
                .px(px(pad))
                .tip("Pick base and target refs")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_ref_picker(PickSide::Base, window, cx))),
        );

        let (base_label, target_label, base_loc, target_loc, wip) = match &self.explicit {
            Some(spec) => (
                spec.base.clone(),
                match &spec.target {
                    dv_core::Target::Rev(r) => r.clone(),
                    dv_core::Target::WorkingTree => "working tree".to_owned(),
                },
                None,
                None,
                false,
            ),
            None => {
                let s = cmp.sides(&ctx);
                let wip = s.target == Side::WorkingTree && cmp.preset != Preset::Uncommitted;
                // With the working tree included, the target chip still names the branch.
                let target = if wip { ctx.branch.to_owned() } else { s.target.label().to_owned() };
                let target_loc = if wip { Some(Loc::Local) } else { s.target.loc() };
                (s.base.label().to_owned(), target, s.base.loc(), target_loc, wip)
            }
        };
        // Reserve the longer of the local and remote spelling so toggling never shifts the bar.
        let reserve = |label: &str, loc: Option<Loc>| {
            let extra = if loc == Some(Loc::Local) { ctx.remote.len() + 1 } else { 0 };
            (label.chars().count() + extra) as f32 * MONO_CH * metrics().ui
        };
        // A ref's width, its badge included: that sits in the width reserved for the remote
        // spelling when there is room, so it doesn't widen the chip.
        let ref_w = |label: &str, loc: Option<Loc>, max_w: f32, badge: f32| {
            // The badge is beside the local spelling.
            let remote = if loc == Some(Loc::Remote) { (ctx.remote.len() + 1) as f32 * MONO_CH * metrics().ui } else { 0. };
            reserve(label, loc).min(max_w).max((reserve(label, None) - remote).min(max_w) + badge)
        };
        let badge_w = |chars: f32| 6. + chars * MONO_CH * metrics().ui;
        // The target's: its uncommitted changes. The base's: its upstream's commits that show, with
        // room for two digits from when there can be any. The remote base, as wide, has that too.
        let wip_w = if wip { 10. + badge_w(self.dirty.to_string().len() as f32 + 0.5) } else { 0. };
        let behind = self.base_behind();
        let digits = behind.map_or(0, |b| b.commits.to_string().len()).max(2);
        let can_be = self.base_upstream().is_some() || base_loc.is_some() && subject.has.base && subject.has.remote_base;
        let (behind_w, behind_room) = if can_be { (badge_w(1. + digits as f32), badge_w(3.)) } else { (0., 0.) };
        // How narrow a chip may get: a few characters of the ref, after what it is (unless `bare`).
        let least = |label: &str, loc: Option<Loc>, max_w: f32, badge: f32, bare: bool| {
            let fixed = px(if bare { 0. } else { ux(46.) }) + px(37. + if loc.is_some() { 62. } else { 0. });
            fixed + px(ref_w(label, loc, max_w, badge).min(ux(44.)))
        };
        let in_line = |bare: bool| {
            let refs = least(&base_label, base_loc, 190., 0., bare) + px(behind_room) + least(&target_label, target_loc, 210., wip_w, bare);
            f32::from(refs) + presets_full + 5. + ux(34.) + 2. * CONTROL_H + 6. * 10. + edges
        };
        // Too narrow beside the panels for all of it in a line: the presets and the options over
        // the refs, which don't say which they are (".." does).
        let two_lines = room < in_line(false);
        let (base_least, target_least) = (least(&base_label, base_loc, 190., 0., two_lines), least(&target_label, target_loc, 210., wip_w, two_lines));
        // What the refs take in a line of their own, at least, with what is between and after them.
        let refs_w = |base: gpui::Pixels| f32::from(base + target_least) + ux(34.) + CONTROL_H + 3. * 10.;
        // The base's badge is beside as much of the ref, but where there is no room at all for that.
        let with_badge = base_least + px(behind_room);
        let base_least = if two_lines && refs_w(with_badge) > room - edges { base_least } else { with_badge };
        let (base_w, target_w) = (ref_w(&base_label, base_loc, 190., behind_w), ref_w(&target_label, target_loc, 210., wip_w));
        let chip = |id: &'static str, side: PickSide, title: &'static str, label: String, loc: Option<AnyElement>, width: f32, max_w: f32, badge: Option<AnyElement>| {
            let open = self.ref_picker.as_ref().is_some_and(|p| p.side == side);
            let after = if loc.is_some() { LOC_W + LOC_GAPS } else { 0. };
            picker_button(id, open)
                .on_clear(open)
                .debug_selector(move || id.into())
                .when(!two_lines, |d| d.child(heading(title).font_weight(FontWeight::NORMAL).text_color(c(FG_MUTED))))
                .when(two_lines && !open, |d| d.tip(title))
                .child(
                    div()
                        .w(px(width))
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .max_w(px(max_w))
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .font_family(mono_font())
                                .text_size(tx(SECONDARY))
                                .text_color(c(FG))
                                .child(label),
                        )
                        .children(badge),
                )
                .child(arrow())
                .children(loc)
                .when(after > 0., |d| d.pr(px(LOC_GAPS - 6.)))
                // What a press on it opens the picker from: not the toggle in it.
                .child(div().absolute().top_0().bottom_0().left_0().right(px(after)).child(crate::ui::measured(self.ref_chip(side), cx.entity_id())))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_ref_picker(side, window, cx)))
        };
        let loc_toggle = |id: &'static str, loc: Option<Loc>, base: bool| {
            let loc = loc?;
            let (bg, fg) = loc_colors(loc);
            let changes = self.has_loc(base, loc.toggled());
            let toggle = pill(id, fg, bg)
                .debug_selector(move || id.into())
                .w(px(LOC_W))
                .h(px(18.))
                .px(px(0.))
                .ml(px(6.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(loc.label())
                .when(changes, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.border_color(fg.opacity(0.6)))
                        // Not the button's click as well.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_loc(base, cx)))
                });
            Some(toggle.into_any_element())
        };
        let op = if explicit {
            self.explicit.as_ref().is_some_and(|s| s.merge_base)
        } else {
            cmp.merge_base && cmp.has_mode()
        };
        let can_swap = self.can_swap();
        let presets = crate::soft_ends::soft_ends(&self.preset_scroll, false, presets).clear_of(used);
        let presets = glass::capsule(segments().debug_selector(|| "presets".into()).min_w(px(presets_least)).child(presets));
        let wip = wip.then(|| uncommitted(self.dirty).text_color(c(WIP_ON_CLEAR)).into_any_element());
        let behind = behind.map(|b| {
            let shown = plural(b.commits, "commit", "commits") + &if b.files > 0 { format!(" and {}", plural(b.files, "file", "files")) } else { String::new() };
            let are = if b.commits == 1 && b.files == 0 { "is" } else { "are" };
            div()
                .id("base-behind")
                .debug_selector(|| "base-behind".into())
                .flex_none()
                .font_family(mono_font())
                .text_size(tx(SECONDARY))
                .text_color(c(WIP_ON_CLEAR))
                .child(format!("↓{}", b.commits))
                .tip(format!("{base_label} is behind: {shown} here {are} in {} already", b.upstream))
                .into_any_element()
        });
        let base = gives_way(div())
                    .relative()
                    .debug_selector(|| "base-side".into())
                    .min_w(base_least)
                    .child(glass::capsule(chip("base-chip", PickSide::Base, "Base", base_label, loc_toggle("base-loc", base_loc, true), base_w, 190., behind)));
        let range = glass::capsule(div()
                    .w(px(ux(34.)))
                    .rounded_full()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_center()
                    .font_family(mono_font())
                    .text_size(tx(TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG))
                    .child(if op { "..." } else { ".." }));
        let target = gives_way(div())
                    .relative()
                    .debug_selector(|| "target-side".into())
                    .min_w(target_least)
                    .child(glass::capsule(chip("target-chip", PickSide::Target, "Target", target_label, loc_toggle("target-loc", target_loc, false), target_w, 210., wip)));
        let swap = glass::capsule(icon_button_if("swap", app_icon("arrow-left-right"), can_swap)
            .debug_selector(|| "swap".into())
            .tip("Swap base and target")
            .when(can_swap, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.swap(cx)))));
        let options = icon_button("compare-options", app_icon("sliders-horizontal"))
            .debug_selector(|| "compare-options".into())
            .when(!self.compare_open, |d| d.tip_keys("Compare options", Some("⌘L")));
        let options = glass::capsule(lit(options, self.compare_open)
            .relative()
            .child(crate::ui::measured(&self.compare_options_at, cx.entity_id()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_compare(window, cx))));
        if two_lines {
            // Swapping goes with what it swaps, where there is room for it: it is among the options too.
            let swap = (refs_w(base_least) <= room - 2. * crate::glass::GAP).then_some(swap);
            return bar
                .child(line().child(presets).child(div().flex_1()).child(options))
                .child(line().h(px(crate::glass::GAP + CONTROL_H)).child(base).child(range).child(target).children(swap));
        }
        bar.child(
            line()
                .child(presets)
                .child(div().flex_none().w(px(1.)).h(px(22.)).mx(px(2.)).bg(ca(HAIRLINE)))
                .child(base)
                .child(range)
                .child(target)
                .child(swap)
                .child(options),
        )
    }

    pub fn render_compare_popover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (subject, at) = (self.subject.as_ref().filter(|_| self.compare_open)?, self.compare_options_at.get()?);
        let ctx = subject.ref_context();
        let cmp = self.cmp;
        let sides = cmp.sides(&ctx);
        let label = |t: &'static str| div().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(t);
        let ref_box = |id: &'static str, side: PickSide, text: String| {
            picker_button(id, false)
                .w_full()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_ref_picker(side, window, cx)))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().font_family(mono_font()).text_size(tx(SECONDARY)).child(text))
                .child(arrow())
        };
        // Custom refs have no local/remote spelling, but do have a mode.
        let explicit = self.explicit.as_ref();
        let has_locs = self.has_locs();
        // Explicit refs show as they are; the presets' sides otherwise.
        let (base_text, target_text) = match self.spec().filter(|_| self.explicit.is_some()) {
            Some(s) => (s.base.clone(), match s.target {
                dv_core::Target::Rev(r) => r,
                dv_core::Target::WorkingTree => "working tree".to_owned(),
            }),
            None => (sides.base.label().to_owned(), sides.target.label().to_owned()),
        };
        let loc_seg = |base: bool, current: Option<Loc>| {
            let on = |l: Loc| current == Some(l);
            segments()
                .child(
                    segment(eid(if base { "base-local" } else { "target-local" }, 0), "Local", on(Loc::Local), self.has_loc(base, Loc::Local))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_loc(base, Loc::Local, cx))),
                )
                .child(
                    segment(eid(if base { "base-remote" } else { "target-remote" }, 0), "Remote", on(Loc::Remote), self.has_loc(base, Loc::Remote))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_loc(base, Loc::Remote, cx))),
                )
        };
        let row = |l: &'static str| div().flex().items_center().gap(px(12.)).child(div().w(px(84.)).flex_none().child(label(l)));

        let preset_rows = div().flex().flex_col().gap(px(2.)).child(
            heading("Presets").px(px(10.)).pb(px(4.)),
        );
        let preset_rows = preset_rows.children(Preset::ALL.iter().map(|&p| {
            let on = self.explicit.is_none() && cmp.preset == p;
            let enabled = subject.is_available(p);
            div()
                .id(eid("preset-row", p as usize))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(6.))
                .map(|d| if enabled { d.list_row(on) } else { d.glass_row(on).opacity(UNAVAILABLE) })
                .text_size(tx(TEXT))
                .child(radio(on))
                .child(div().w(px(96.)).flex_none().font_weight(FontWeight::SEMIBOLD).child(p.label()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_family(mono_font())
                        .text_size(tx(SECONDARY))
                        .text_color(c(FG_RANGE))
                        .child(Comparison::new(p).range_label(&ctx)),
                )
                .child(kbd(preset_key(p)))
                .when(enabled, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_preset(p, cx))))
        }));

        let has_mode = explicit.is_some() || cmp.has_mode();
        let merge_base = explicit.map_or(cmp.merge_base, |e| e.merge_base);
        let can_wip = cmp.can_include_wip(&ctx);
        let wip_label = include_label(can_wip, self.dirty);
        let fetch_note = self.fetch_note();
        let base_note = if self.info.as_ref().is_some_and(|i| i.base.is_some()) {
            format!("Base: {} (detected)", subject.base)
        } else {
            format!("Base: {}", subject.base)
        };
        let mode_seg = |id: &'static str, label: &'static str, from_merge_base: bool| {
            segment(id, label, has_mode && merge_base == from_merge_base, has_mode)
                .debug_selector(move || id.into())
                .when(has_mode, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_merge_base(from_merge_base, cx))))
        };
        let mode = segments().child(mode_seg("mode-mb", "Merge-base a...b", true)).child(mode_seg("mode-direct", "Direct a..b", false));
        let panel = glass::popover(div()
            .id("compare-popover")
            .occlude()
            .w(px(600.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(16.))
            .py(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).child("Compare"))
                    .child(div().flex_1().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(format!("{} › {}", self.project, self.branch)))
                    .child(
                        icon_button("compare-close", Icon::new(IconName::Close))
                            .tip_keys("Close", Some("esc"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_compare(window, cx))),
                    ),
            )
            .child(preset_rows)
            .child(div().h(px(1.)).bg(ca(HAIRLINE)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(row("Base").child(div().flex_1().min_w_0().child(ref_box("popover-base", PickSide::Base, base_text.clone()))).child(loc_seg(true, sides.base.loc().filter(|_| has_locs))))
                    .child(row("Target").child(div().flex_1().min_w_0().child(ref_box("popover-target", PickSide::Target, target_text.clone()))).child(loc_seg(false, sides.target.loc().or(if sides.target == Side::WorkingTree && cmp.preset != Preset::Uncommitted { Some(Loc::Local) } else { None }).filter(|_| has_locs))))
                    .child(
                        row("Mode").child(mode).child(div().flex_1()).when(self.can_swap(), |d| {
                            d.child(
                                button("swap-sides")
                                    .child(app_icon("arrow-left-right").size(px(14.)))
                                    .child("Swap sides")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.swap(cx))),
                            )
                        }),
                    )
                    .when(explicit.is_none() && cmp.preset != Preset::Uncommitted, |d| {
                        d.child(
                            row("Working tree").child(
                                div()
                                    .id("include-wip")
                                    .h(px(CONTROL_H))
                                    .px(px(8.))
                                    .ml(px(-8.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded_full()
                                    .text_size(tx(TEXT))
                                    .when(!can_wip, |d| d.opacity(UNAVAILABLE))
                                    .when(can_wip, |d| d.cursor_pointer().hover(|s| s.bg(ca(HOVER_STRONG))))
                                    .child(check_box(cmp.include_wip))
                                    .child(wip_label)
                                    .when(can_wip, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_wip(cx)))),
                            ),
                        )
                    }),
            )
            .child(div().h(px(1.)).bg(ca(HAIRLINE)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .text_size(tx(SECONDARY))
                    .text_color(c(FG_MUTED))
                    .child(div().flex().items_center().gap(px(10.)).child(div().flex_1().child(base_note)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().flex_1().child(fetch_note))
                            .child(text_button("popover-fetch", "Fetch").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fetch(cx)))),
                    ),
            ));
        // As far right as the button is.
        let backdrop = crate::ui::backdrop("compare-backdrop", cx.listener(|this, _, window, cx| this.toggle_compare(window, cx)));
        Some(crate::ui::under(at, Anchor::TopRight, backdrop, panel))
    }
}

/// What the working tree's checkbox says: with the files it would add, if it can.
fn include_label(can_wip: bool, dirty: usize) -> String {
    if can_wip && dirty > 0 { format!("Include ({})", crate::commits_view::plural(dirty, "file", "files")) } else { "Include".to_owned() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_file_of_the_working_tree_is_one_file() {
        assert_eq!(super::include_label(true, 1), "Include (1 file)");
        assert_eq!(super::include_label(true, 2), "Include (2 files)");
        assert_eq!(super::include_label(true, 0), "Include");
        assert_eq!(super::include_label(false, 3), "Include");
    }
}

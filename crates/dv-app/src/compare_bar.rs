//! The comparison bar (presets, base and target with LOCAL/REMOTE, swap) and the
//! compare options popover (⌘L).

use crate::diff_pane::eid;
use crate::ref_picker::PickSide;
use crate::review::{FetchState, Review, app_icon, kbd};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::TipExt;
use dv_core::compare::{Comparison, Loc, Preset, Side};
use gpui::{
    ClickEvent, Context, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, deferred, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};

/// Advance of the mono font at 12 px, for widths reserved in characters.
const MONO_CH: f32 = 7.25;

fn loc_colors(loc: Loc) -> (Hsla, Hsla) {
    match loc {
        Loc::Local => (ca(LOCAL_BG), c(LOCAL_FG)),
        Loc::Remote => (ca(REMOTE_BG), c(REMOTE_FG)),
    }
}

pub fn preset_key(p: Preset) -> &'static str {
    match p {
        Preset::Uncommitted => "⌘1",
        Preset::LocalBase => "⌘2",
        Preset::RemoteBase => "⌘3",
        Preset::Upstream => "⌘4",
        Preset::RemotePr => "⌘5",
        Preset::Custom => "",
    }
}

/// A segmented control's container.
pub(crate) fn segments() -> gpui::Div {
    div().flex().gap(px(2.)).p(px(2.)).glass_track()
}

pub(crate) fn segment(id: gpui::ElementId, label: impl Into<SharedString>, on: bool, enabled: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(24.))
        .px(px(10.))
        .flex()
        .items_center()
        .glass_segment(on)
        .text_size(tx(12.))
        .whitespace_nowrap()
        .text_color(c(if on { FG_ON } else { FG_MUTED }))
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled && !on, |d| d.cursor_pointer().hover(|s| s.bg(ca(HOVER))))
        .child(label.into())
}

fn small_button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .glass_button()
        .text_size(tx(12.))
        .text_color(c(FG))
        .cursor_pointer()
        .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
        .child(label)
}

impl Review {
    pub fn render_compare_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = div()
            .h(px(COMPARE_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.));
        let Some(subject) = &self.subject else { return bar };
        let ctx = subject.ref_context();
        let cmp = self.cmp;
        let explicit = self.explicit.is_some();

        // In a narrow window the refs are cut short first, then the presets scroll.
        let gives_way = |mut el: gpui::Div| {
            el.style().flex_shrink = Some(100.);
            el
        };
        let presets = segments().id("presets").min_w(px(110.)).overflow_x_scroll().children(Preset::ALL.iter().map(|&p| {
            let on = !explicit && cmp.preset == p;
            let enabled = subject.is_available(p);
            div()
                .id(eid("preset", p as usize))
                .flex_none()
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .glass_segment(on)
                .text_size(tx(12.5))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(c(if on { FG_ON } else { FG_MUTED }))
                .when(!enabled, |d| d.opacity(0.4))
                .when(enabled && !on, |d| d.cursor_pointer().hover(|s| s.bg(ca(HOVER))))
                .child(p.label())
                .when(enabled, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_preset(p, cx))))
        }));
        let custom_on = explicit || cmp.preset == Preset::Custom;
        let presets = presets.child(
            div()
                .id("preset-custom")
                .flex_none()
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .glass_segment(custom_on)
                .text_size(tx(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(if custom_on { FG_ON } else { FG_CUSTOM_OFF }))
                .cursor_pointer()
                .child("Custom")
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
        let base_picker = self.render_ref_picker(PickSide::Base, cx).map(|p| deferred(p).with_priority(1));
        let target_picker = self.render_ref_picker(PickSide::Target, cx).map(|p| deferred(p).with_priority(1));
        // A ref's width, the badge of the uncommitted changes included: it sits in the width
        // reserved for the remote spelling when there is room, so it doesn't widen the chip.
        let dirty = self.dirty.to_string();
        let ref_w = |label: &str, loc: Option<Loc>, max_w: f32, wip: bool| {
            let badge = if wip { 16. + (dirty.len() as f32 + 0.5) * MONO_CH * metrics().ui } else { 0. };
            reserve(label, loc).min(max_w).max(reserve(label, None).min(max_w) + badge)
        };
        // How narrow a chip may get: a few characters of the ref.
        let least = |label: &str, loc: Option<Loc>, max_w: f32, wip: bool| {
            let fixed = px(ux(46.)) + px(37. + if loc.is_some() { 62. } else { 0. });
            fixed + px(ref_w(label, loc, max_w, wip).min(ux(44.)))
        };
        let (base_least, target_least) = (least(&base_label, base_loc, 190., false), least(&target_label, target_loc, 210., wip));
        let chip = |id: &'static str, side: PickSide, title: &'static str, label: String, loc: Option<Loc>, max_w: f32, wip: bool| {
            let width = ref_w(&label, loc, max_w, wip);
            div()
                .flex()
                .items_center()
                .min_w_0()
                .h(px(30.))
                .glass_button()
                .overflow_hidden()
                .child(
                    div()
                        .id(id)
                        .h_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .pl(px(10.))
                        .pr(px(8.))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER_FAINT)))
                        .child(div().flex_none().text_size(tx(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG_MUTED)).child(title))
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
                                        .font_family(MONO_FONT)
                                        .text_size(tx(12.))
                                        .text_color(c(FG))
                                        .child(label),
                                )
                                .when(wip, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .text_size(tx(11.5))
                                            .text_color(c(FG_HIT_COUNT))
                                            .child(div().size(px(6.)).rounded(px(3.)).bg(c(WIP)))
                                            .child(dirty.clone()),
                                    )
                                }),
                        )
                        .child(Icon::new(IconName::ChevronDown).size(px(12.)).flex_none().text_color(c(FG_MUTED)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_ref_picker(side, window, cx))),
                )
        };
        let loc_toggle = |id: &'static str, loc: Option<Loc>, base: bool| {
            let Some(loc) = loc else { return div().into_any_element() };
            let (bg, fg) = loc_colors(loc);
            div()
                .id(id)
                .w(px(56.))
                .h(px(22.))
                .mx(px(3.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(bg)
                .text_color(fg)
                .text_size(tx(10.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .child(loc.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_loc(base, cx)))
                .into_any_element()
        };
        let op = if explicit {
            self.explicit.as_ref().is_some_and(|s| s.merge_base)
        } else {
            cmp.merge_base && cmp.has_mode()
        };
        let toolbar_button = |id: &'static str, icon: &str, active: bool, enabled: bool, tip: &'static str, keys: Option<&'static str>| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .tip_keys(tip, keys)
                .size(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_color(c(FG_MUTED))
                .when(active, |d| d.bg(ca(PRESSED)))
                .when(!enabled, |d| d.opacity(0.35))
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(ca(HOVER_STRONG))))
                .child(app_icon(icon).size(px(16.)))
        };
        let can_swap = self.can_swap();
        bar.child(glass::capsule(presets))
            .child(div().flex_none().w(px(1.)).h(px(22.)).mx(px(2.)).bg(ca(HAIRLINE)))
            .child(
                gives_way(div())
                    .relative()
                    .min_w(base_least)
                    .child(glass::capsule(chip("base-chip", PickSide::Base, "BASE", base_label, base_loc, 190., false).child(loc_toggle("base-loc", base_loc, true))))
                    .children(base_picker),
            )
            .child(
                glass::capsule(div()
                    .w(px(ux(34.)))
                    .rounded_full()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_center()
                    .font_family(MONO_FONT)
                    .text_size(tx(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG))
                    .child(if op { "..." } else { ".." })),
            )
            .child(
                gives_way(div())
                    .relative()
                    .min_w(target_least)
                    .child(glass::capsule(chip("target-chip", PickSide::Target, "TARGET", target_label, target_loc, 210., wip).child(loc_toggle("target-loc", target_loc, false))))
                    .children(target_picker),
            )
            .child(
                glass::capsule(toolbar_button("swap", "arrow-left-right", false, can_swap, "Swap base and target", None)
                    .when(can_swap, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.swap(cx))))),
            )
            .child(
                glass::capsule(toolbar_button("compare-options", "sliders-horizontal", self.compare_open, true, "Compare options", Some("⌘L"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_compare(cx)))),
            )
    }

    pub fn render_compare_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(subject) = &self.subject else { return div() };
        let ctx = subject.ref_context();
        let cmp = self.cmp;
        let sides = cmp.sides(&ctx);
        let label = |t: &'static str| div().text_size(tx(12.)).text_color(c(FG_FAINT)).child(t);
        let ref_box = |id: &'static str, side: PickSide, text: String| {
            div()
                .id(id)
                .cursor_pointer()
                .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_ref_picker(side, window, cx)))
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .glass_button()
                .font_family(MONO_FONT)
                .text_size(tx(12.))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(text)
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
                .when(!has_locs, |d| d.opacity(0.4))
                .child(
                    segment(eid(if base { "base-local" } else { "target-local" }, 0), "Local", on(Loc::Local), has_locs)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_loc(base, Loc::Local, cx))),
                )
                .child(
                    segment(eid(if base { "base-remote" } else { "target-remote" }, 0), "Remote", on(Loc::Remote), has_locs)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_loc(base, Loc::Remote, cx))),
                )
        };
        let row = |l: &'static str| div().flex().items_center().gap(px(12.)).child(div().w(px(84.)).flex_none().child(label(l)));

        let preset_rows = div().flex().flex_col().gap(px(2.)).child(
            div().px(px(10.)).pb(px(4.)).text_size(tx(11.)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG_DIM)).child("PRESETS"),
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
                .glass_row(on)
                .text_size(tx(12.5))
                .when(!enabled, |d| d.opacity(0.4))
                .when(enabled && !on, |d| d.cursor_pointer().hover(|s| s.bg(ca(HOVER))))
                .child(
                    div()
                        .size(px(14.))
                        .flex_none()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(if on { c(ACCENT) } else { c(CHECK_BORDER) })
                        .when(on, |d| d.border_4()),
                )
                .child(div().w(px(96.)).flex_none().font_weight(FontWeight::SEMIBOLD).child(p.label()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_family(MONO_FONT)
                        .text_size(tx(11.5))
                        .text_color(c(FG_RANGE))
                        .child(Comparison::new(p).range_label(&ctx)),
                )
                .child(kbd(preset_key(p)))
                .when(enabled, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_preset(p, cx))))
        }));

        let has_mode = explicit.is_some() || cmp.has_mode();
        let merge_base = explicit.map_or(cmp.merge_base, |e| e.merge_base);
        let can_wip = cmp.can_include_wip(&ctx);
        let wip_label = if can_wip && self.dirty > 0 { format!("Include ({} files)", self.dirty) } else { "Include".to_owned() };
        let fetch_note = match &self.fetch {
            FetchState::Running => format!("Fetching {}…", ctx.remote),
            FetchState::Failed(e) => format!("Fetch failed: {e}"),
            FetchState::Idle(Some(t)) => format!("{} fetched {}", ctx.remote, ago(*t)),
            FetchState::Idle(None) => format!("{} never fetched", ctx.remote),
        };
        let base_note = if self.info.as_ref().is_some_and(|i| i.base.is_some()) {
            format!("Base: {} (detected)", subject.base)
        } else {
            format!("Base: {}", subject.base)
        };
        let mode = segments()
            .when(!has_mode, |d| d.opacity(0.4))
            .child(
                segment("mode-mb".into(), "Merge-base a...b", has_mode && merge_base, has_mode)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_merge_base(true, cx))),
            )
            .child(
                segment("mode-direct".into(), "Direct a..b", has_mode && !merge_base, has_mode)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_merge_base(false, cx))),
            );
        let check = div()
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(if cmp.include_wip { c(ACCENT) } else { c(CHECK_BORDER) })
            .when(cmp.include_wip, |d| d.bg(c(ACCENT)).child(Icon::new(IconName::Check).size(px(11.)).text_color(c(ON_ACCENT))));
        let panel = glass::popover(div()
            .id("compare-popover")
            .occlude()
            .absolute()
            .top(px(COMPARE_BAR_H - 2.))
            .left(px(484.))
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
                    .child(div().text_size(tx(14.)).font_weight(FontWeight::SEMIBOLD).child("Compare"))
                    .child(div().flex_1().text_size(tx(12.)).text_color(c(FG_FAINT)).child(format!("{} › {}", self.project, self.branch)))
                    .child(
                        div()
                            .id("compare-close")
                            .size(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .text_color(c(FG_MUTED))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(HOVER_STRONG)))
                            .child(Icon::new(IconName::Close).size(px(14.)))
                            .tip_keys("Close", Some("esc"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_compare(cx))),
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
                                div()
                                    .id("swap-sides")
                                    .h(px(28.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .glass_button()
                                    .text_size(tx(12.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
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
                                    .h(px(26.))
                                    .px(px(4.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(tx(12.5))
                                    .when(!can_wip, |d| d.opacity(0.45))
                                    .when(can_wip, |d| d.cursor_pointer())
                                    .child(check)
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
                    .text_size(tx(12.))
                    .text_color(c(FG_MUTED))
                    .child(div().flex().items_center().gap(px(10.)).child(div().flex_1().child(base_note)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().flex_1().child(fetch_note))
                            .child(small_button("popover-fetch", "Fetch").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fetch(cx)))),
                    ),
            ));
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("compare-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(ca(SCRIM_FAINT))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.toggle_compare(cx))),
            )
            .child(panel)
    }
}

/// "just now", "5 min ago", "2 h ago".
pub fn ago(t: std::time::SystemTime) -> String {
    let s = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    match s {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        86400..172_800 => "1 day ago".to_owned(),
        _ => format!("{} days ago", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ages_read_naturally() {
        let ago = |s: u64| super::ago(std::time::SystemTime::now() - std::time::Duration::from_secs(s));
        assert_eq!([30, 90, 7200, 100_000, 200_000].map(ago), ["just now", "1 min ago", "2 h ago", "1 day ago", "2 days ago"]);
    }
}

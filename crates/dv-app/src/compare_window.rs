//! The compare window (⌘L): what the comparison is made of, and every way to set it.

use crate::compare_bar::preset_key;
use crate::diff_pane::eid;
use crate::glass::{self, Glass};
use crate::ref_picker::PickSide;
use crate::review::{FetchState, Review, app_icon, kbd};
use crate::theme::*;
use crate::ui::{
    ICON, RowExt, SMALL_ICON, TipExt, UNAVAILABLE, arrow, button_if, icon_button, icon_button_if, measured_if, picker_button, segment, segments, segments_width, switch, tag, text_width,
    uncommitted,
};
use dv_core::Target;
use dv_core::compare::{Comparison, Loc, Preset, Side};
use gpui::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};

const WIDTH: f32 = 660.;
const PAD: f32 = 14.;
const GAP: f32 = 10.;
const HEAD_H: f32 = 48.;
const ROW_H: f32 = 44.;
const PRESET_H: f32 = 34.;
/// The column of the presets' names.
const NAME_W: f32 = 104.;
/// How wide the buttons of both refs are.
const REF_W: f32 = 300.;

/// The comparison as the window shows it.
struct Shown {
    base: String,
    target: String,
    /// None for refs picked by hand, which aren't told apart by it.
    base_loc: Option<Loc>,
    target_loc: Option<Loc>,
    has_mode: bool,
    merge_base: bool,
    /// Uncommitted files are part of it, and whether that can be changed.
    wip: bool,
    can_wip: bool,
}

/// What a row of the presets says it compares.
#[derive(Debug, PartialEq)]
pub(crate) enum Compares {
    /// Its base and its target, and what git has between them.
    Range(String, &'static str, String),
    /// No refs, in words.
    Words(String),
}

/// A row of the presets: whether that is what is compared, and whether it can be picked.
#[derive(Debug, PartialEq)]
pub(crate) struct PresetRow {
    pub preset: Preset,
    pub on: bool,
    pub can: bool,
    pub compares: Compares,
}

/// `text` if it has at most so many characters, else with its middle cut out: refs differ at their ends.
fn shortened(text: &str, most: usize) -> String {
    let n = text.chars().count();
    if n <= most {
        return text.to_owned();
    }
    let keep = most.saturating_sub(1);
    let (head, tail) = (keep.div_ceil(2), keep / 2);
    text.chars().take(head).chain(['…']).chain(text.chars().skip(n - tail)).collect()
}

/// `base` and `target` as they fit into so many characters together: the shorter one is whole if it can be.
fn both_shortened(base: &str, target: &str, most: usize) -> (String, String) {
    let (b, t) = (base.chars().count(), target.chars().count());
    let for_base = b.min((most / 2).max(most.saturating_sub(t)));
    (shortened(base, for_base), shortened(target, most - for_base))
}

/// How many characters of a ref are in `w`.
fn chars_in(w: Pixels, window: &Window) -> usize {
    let one = text_width("0", gpui::font(mono_font()), tx(SECONDARY), window);
    (w / one.max(px(1.))) as usize
}

fn preset_icon(p: Preset) -> &'static str {
    match p {
        Preset::Uncommitted => "file-pen",
        Preset::LocalBase => "laptop",
        Preset::RemoteBase => "cloud",
        Preset::Upstream => "cloud-upload",
        Preset::RemotePr => "git-pull-request",
        Preset::Custom => "sliders-horizontal",
    }
}

fn loc_icon(loc: Loc) -> &'static str {
    match loc {
        Loc::Local => "laptop",
        Loc::Remote => "cloud",
    }
}

fn glyph(name: &str) -> Icon {
    app_icon(name).size(px(SMALL_ICON)).flex_none().text_color(c(FG_MUTED))
}

fn line() -> Div {
    div().h(px(1.)).flex_none().bg(ca(HAIRLINE))
}

fn mono(text: String) -> Div {
    div().font_family(mono_font()).text_size(tx(SECONDARY)).whitespace_nowrap().child(text)
}

/// A row of a card: an icon and what it is, for its control to follow.
fn row(icon: &str, label: impl Into<gpui::SharedString>) -> Div {
    div().h(px(ux(ROW_H))).flex().items_center().gap(px(GAP)).child(glyph(icon)).child(div().text_size(tx(TEXT)).whitespace_nowrap().child(label.into()))
}

/// One whose control is at its end.
fn setting(icon: &str, label: &'static str, control: impl IntoElement) -> Div {
    row(icon, label).child(div().flex_1()).child(control)
}

impl Review {
    /// Where the compare window hangs: where its button was as it opened, as what is chosen in the window
    /// moves the button. In a window of another width it is looked for anew.
    fn compare_hangs_at(&self, window: &Window) -> Option<Bounds<Pixels>> {
        let wide = window.viewport_size().width;
        let at = match self.compare_at.get() {
            Some((of, at)) if of == wide => at,
            _ => self.compare_options_at.get()?,
        };
        self.compare_at.set(Some((wide, at)));
        Some(at)
    }

    pub fn render_compare_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.compare_open {
            self.compare_at.set(None);
            self.compare_scroll.set_offset(Default::default());
            return None;
        }
        crate::smooth::apply(&mut self.compare_wheel_input, &self.compare_scroll, window);
        let (shown, at) = (self.shown_comparison()?, self.compare_hangs_at(window)?);
        // It is in the window with a margin around it.
        let most = crate::ui::inside(window).size - gpui::size(px(16.), px(16.));
        let wide = px(ux(WIDTH)).min(most.width);
        let about = format!("{} › {}", self.project, self.branch);
        let head = div()
            .h(px(ux(HEAD_H)))
            .flex_none()
            .pl(px(18.))
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(GAP))
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .child(app_icon("git-compare").size(px(ICON)).flex_none().text_color(c(ICON_ACTIVE)))
            .child(div().flex_none().text_size(tx(TITLE)).font_weight(FontWeight::SEMIBOLD).child("Compare"))
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).child(about))
            .child(
                icon_button("compare-close", Icon::new(IconName::Close))
                    .debug_selector(|| "compare-close".into())
                    .tip_keys("Close", Some("esc"))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_compare(window, cx))),
            );
        // Inside of the window's edges and its room around the cards, and of theirs.
        let inner = wide - px(2. * (1. + PAD + 1.));
        let cards = div()
            .p(px(PAD))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.presets_card(inner, window, cx))
            .child(
                crate::settings::card([
                    self.sides(&shown, inner - px(2. * PAD), window, cx).into_any_element(),
                    setting("git-merge", "Mode", self.modes(&shown, cx)).into_any_element(),
                    setting("file-pen", "Uncommitted files", self.wip_switch(&shown, cx)).into_any_element(),
                ]),
            )
            .child(crate::settings::card([self.remote_row(cx).into_any_element()]));
        let cards = crate::smooth::content(div(), cx.entity_id(), cx, |r| Some(&mut r.compare_wheel_input)).child(cards);
        let cards = div().id("compare-cards").min_h_0().overflow_y_scroll().track_scroll(&self.compare_scroll).child(cards);
        let panel = div()
            .id("compare-window")
            .debug_selector(|| "compare-window".into())
            .occlude()
            .w(wide)
            .max_h(most.height)
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(head)
            .child(div().relative().flex().flex_col().min_h_0().child(cards).child(crate::ui::scrollbar("compare-cards", &self.compare_scroll)));
        let backdrop = crate::ui::backdrop("compare-backdrop", cx.listener(|this, _, window, cx| this.toggle_compare(window, cx)));
        Some(crate::ui::under(at, Anchor::TopRight, backdrop, glass::popover(panel)))
    }

    fn shown_comparison(&self) -> Option<Shown> {
        let ctx = self.subject.as_ref()?.ref_context();
        let can_wip = self.wip().is_some();
        if let Some(e) = &self.explicit {
            let (wip, target) = match &e.target {
                Target::Rev(r) => (false, r.clone()),
                Target::WorkingTree => (true, "working tree".to_owned()),
            };
            return Some(Shown { base: e.base.clone(), target, base_loc: None, target_loc: None, has_mode: true, merge_base: e.merge_base, wip, can_wip });
        }
        let (cmp, sides) = (self.cmp, self.cmp.sides(&ctx));
        let wip = sides.target == Side::WorkingTree;
        // With its uncommitted files the branch keeps its name.
        let (target, target_loc) = if wip && can_wip { (ctx.branch.to_owned(), Some(Loc::Local)) } else { (sides.target.label().to_owned(), sides.target.loc()) };
        Some(Shown {
            base: sides.base.label().to_owned(),
            target,
            base_loc: sides.base.loc(),
            target_loc,
            has_mode: cmp.has_mode(),
            merge_base: cmp.merge_base,
            wip,
            can_wip,
        })
    }

    /// The presets by what they compare of the branch reviewed, and last what was picked by hand.
    pub(crate) fn preset_rows(&self) -> Vec<PresetRow> {
        let (Some(subject), Some(shown)) = (&self.subject, self.shown_comparison()) else { return Vec::new() };
        let (ctx, now) = (subject.ref_context(), self.preset_shown());
        let range = |base: &str, dots, target: &str| Compares::Range(base.to_owned(), dots, target.to_owned());
        let presets = Preset::ALL.into_iter().map(|preset| {
            // With its uncommitted files the branch keeps its name.
            let cmp = if preset == now { Comparison { include_wip: false, ..self.cmp } } else { Comparison::new(preset) };
            let sides = cmp.sides(&ctx);
            let compares = match subject.is_itself(cmp) {
                true => Compares::Words(format!("{} is the base branch", subject.base)),
                false => range(sides.base.label(), cmp.dots(), sides.target.label()),
            };
            PresetRow { preset, on: preset == now, can: subject.offers(preset), compares }
        });
        let on = now == Preset::Custom;
        let compares = match on {
            true => range(&shown.base, if shown.merge_base { "..." } else { ".." }, &shown.target),
            false => Compares::Words("Any base and target".to_owned()),
        };
        presets.chain([PresetRow { preset: Preset::Custom, on, can: true, compares }]).collect()
    }

    fn presets_card(&self, wide: Pixels, window: &Window, cx: &Context<Self>) -> Div {
        const INSET: f32 = 4.;
        // What the icon, the name and the key leave.
        let key = text_width("⌥0", gpui::font(ui_font()), tx(SMALL), window) + px(16.);
        let room = chars_in(wide - px(2. * (INSET + GAP) + SMALL_ICON + ux(NAME_W) + 3. * GAP) - key, window);
        let rows = self.preset_rows().into_iter().map(|PresetRow { preset: p, on, can, compares }| {
            let (says, whole) = match compares {
                Compares::Range(base, dots, target) => {
                    let (b, t) = both_shortened(&base, &target, room.saturating_sub(dots.len()));
                    let (short, whole) = (format!("{b}{dots}{t}"), format!("{base}{dots}{target}"));
                    (mono(short.clone()), (short != whole).then_some(whole))
                }
                Compares::Words(words) => (div().text_size(tx(TEXT)).whitespace_nowrap().child(words), None),
            };
            let (id, key) = (format!("preset-row-{p:?}").to_lowercase(), preset_key(p));
            div()
                .id(eid("preset-row", p as usize))
                .debug_selector(move || id.clone())
                .h(px(ux(PRESET_H)))
                .px(px(GAP))
                .flex()
                .items_center()
                .gap(px(GAP))
                .map(|d| if can { d.list_row(on) } else { d.glass_row(on).opacity(UNAVAILABLE) })
                .child(glyph(preset_icon(p)).text_color(c(if on { ICON_ACTIVE } else { FG_MUTED })))
                .child(div().w(px(ux(NAME_W))).flex_none().text_size(tx(TEXT)).whitespace_nowrap().when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(p.label()))
                .child(says.flex_1().min_w_0().overflow_hidden().text_color(c(FG_RANGE)))
                .when(!key.is_empty(), |d| d.child(kbd(key)))
                .when_some(whole, |d, whole| d.tip(whole))
                .when(can, |d| {
                    d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| match p {
                        // What it is made of is picked, one side after the other.
                        Preset::Custom => this.pick_in_compare(PickSide::Base, window, cx),
                        _ => this.pick_preset(p, cx),
                    }))
                })
        });
        crate::settings::group().p(px(INSET)).gap(px(2.)).children(rows)
    }

    /// Base and target, and what swaps them.
    fn sides(&self, shown: &Shown, wide: Pixels, window: &Window, cx: &Context<Self>) -> Div {
        const SWAP_W: f32 = 28.;
        // The branch found to be the base, on whichever side it is.
        let found = self.info.as_ref().and_then(|i| i.base.as_deref());
        let ctx = self.subject.as_ref().map(|s| s.ref_context()).filter(|ctx| found == Some(ctx.base));
        let detected = |name: &str, loc: Option<Loc>| loc.is_some() && ctx.is_some_and(|ctx| [ctx.base, ctx.remote_base].contains(&name));
        let locs_w = segments_width(["Local", "Remote"], window) + 2. * (SMALL_ICON + LOC_GAP);
        let labels = ["Base", "Target"].map(|t| text_width(t, gpui::font(ui_font()), tx(TEXT), window));
        // As wide as it is meant to be, or as the label and the switch leave.
        let room = wide - px(SWAP_W + 8. + SMALL_ICON + 3. * GAP + locs_w) - labels[0].max(labels[1]);
        let ref_w = px(ux(REF_W)).min(room);
        let side = |icon, label, side: PickSide, name: &str, loc| {
            let tagged = detected(name, loc);
            setting(icon, label, div().flex().items_center().gap(px(GAP)).child(self.ref_button(side, name, loc, tagged, ref_w, window, cx)).child(self.locs(side == PickSide::Base, loc, cx)))
        };
        let can_swap = self.can_swap();
        let swap = icon_button_if("swap-sides", app_icon("arrow-up-down"), can_swap)
            .debug_selector(|| "swap-sides".into())
            .tip("Swap base and target")
            .when(can_swap, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.swap(cx))));
        let both = div()
            .flex_1()
            .min_w_0()
            .child(side("git-commit-horizontal", "Base", PickSide::Base, &shown.base, shown.base_loc))
            .child(line())
            .child(side("git-branch", "Target", PickSide::Target, &shown.target, shown.target_loc));
        div().flex().items_center().gap(px(8.)).child(both).child(swap)
    }

    #[allow(clippy::too_many_arguments)]
    fn ref_button(&self, side: PickSide, name: &str, loc: Option<Loc>, tagged: bool, wide: Pixels, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        const DETECTED: &str = "Detected";
        let id = if side == PickSide::Base { "compare-base" } else { "compare-target" };
        let tag_w = if tagged { text_width(DETECTED, gpui::font(ui_font()), tx(SMALL), window) + px(10. + 7.) } else { px(0.) };
        // Beside the icon, the arrow, the gaps, the room at the ends and the edges.
        let says = shortened(name, chars_in(wide - px(2. * SMALL_ICON + 2. * 7. + 11. + 8. + 2.) - tag_w, window));
        let icon = match loc {
            Some(loc) => loc_icon(loc),
            None => self.ref_icon(name),
        };
        let open = self.ref_picker.as_ref().is_some_and(|p| p.side == side);
        picker_button(id, open)
            .debug_selector(move || id.into())
            // The field is in its place.
            .when(open, |d| d.opacity(0.))
            .w(wide)
            .pl(px(11.))
            .child(app_icon(icon).size(px(SMALL_ICON)).flex_none().text_color(c(FG_MUTED)))
            .child(mono(says.clone()).flex_1().min_w_0().overflow_hidden())
            .when(tagged, |d| d.child(tag(DETECTED, FG_DIM, GLASS_KEY).debug_selector(move || format!("{id}-detected"))))
            .child(arrow())
            .when(says != name && !open, |d| d.tip(name.to_owned()))
            .child(measured_if(open, self.ref_field(side), cx.entity_id()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_in_compare(side, window, cx)))
    }

    /// Of a ref picked by hand: a branch here, one of a remote, or another revision.
    fn ref_icon(&self, name: &str) -> &'static str {
        let Some(info) = &self.info else { return "git-commit-horizontal" };
        if name == "working tree" {
            "file-pen"
        } else if info.branches.iter().any(|b| b.name == name) {
            loc_icon(Loc::Local)
        } else if info.remotes.iter().any(|r| name.strip_prefix(r.as_str()).is_some_and(|rest| rest.starts_with('/'))) {
            loc_icon(Loc::Remote)
        } else {
            "git-commit-horizontal"
        }
    }

    fn locs(&self, base: bool, on: Option<Loc>, cx: &Context<Self>) -> Div {
        segments().flex_none().children([(Loc::Local, "Local"), (Loc::Remote, "Remote")].map(|(loc, label)| {
            let can = self.has_loc(base, loc);
            let id = format!("{}-{}", if base { "base" } else { "target" }, label.to_lowercase());
            segment(eid(if base { "base-at" } else { "target-at" }, loc as usize), app_icon(loc_icon(loc)).size(px(SMALL_ICON)).flex_none(), on == Some(loc), can)
                .debug_selector(move || id.clone())
                .gap(px(LOC_GAP))
                .child(label)
                .when(can, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_loc(base, loc, cx))))
        }))
    }

    fn modes(&self, shown: &Shown, cx: &Context<Self>) -> Div {
        segments().children([("mode-mb", "Merge-base a...b", true), ("mode-direct", "Direct a..b", false)].map(|(id, label, merge_base)| {
            segment(id, label, shown.has_mode && shown.merge_base == merge_base, shown.has_mode)
                .debug_selector(move || id.into())
                .when(shown.has_mode, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_merge_base(merge_base, cx))))
        }))
    }

    /// Whether uncommitted files are compared too, and how many there are.
    fn wip_switch(&self, shown: &Shown, cx: &Context<Self>) -> Div {
        let this = cx.entity();
        let files = (self.dirty > 0 && (shown.can_wip || shown.wip)).then(|| uncommitted(self.dirty).child(if self.dirty == 1 { "file" } else { "files" }));
        let switch = switch("include-wip", shown.wip, shown.can_wip, move |cx: &mut App| this.update(cx, |r, cx| r.toggle_wip(cx)));
        div().flex().items_center().gap(px(12.)).children(files).child(switch.when(!shown.can_wip, |d| d.opacity(UNAVAILABLE)))
    }

    /// The remote: when it was fetched, and to do it now.
    fn remote_row(&self, cx: &Context<Self>) -> Div {
        let can = self.has_remote() == Some(true);
        let (remote, note) = (self.fetch_remote().filter(|_| can), self.fetch_note());
        let failed = matches!(self.fetch, FetchState::Failed(..));
        let note = remote.is_some().then(|| {
            div()
                .id("compare-fetched")
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(tx(SECONDARY))
                .text_color(c(if failed { FG_DEL } else { FG_DIM }))
                .child(note.clone())
                .when(failed, |d| d.tip(note))
        });
        row("cloud", remote.unwrap_or_else(|| "No remote".to_owned()))
            .child(div().flex_1().min_w_0().flex().children(note))
            .child(
                button_if("compare-fetch", can)
                    .debug_selector(|| "compare-fetch".into())
                    .child(app_icon("download").size(px(SMALL_ICON)).flex_none().text_color(c(if can { FG_MUTED } else { FG_DISABLED })))
                    .child("Fetch")
                    .when(can, |d| d.tip_keys("Fetch", Some("⌘R")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fetch(cx)))),
            )
    }
}

/// In the segments of where a ref is, after its icon.
const LOC_GAP: f32 = 6.;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_ref_keeps_both_ends() {
        assert_eq!(shortened("main", 4), "main");
        assert_eq!(shortened("feature/retry-uploads", 11), "featu…loads");
        assert_eq!(shortened("příliš-dlouhá", 6), "pří…há");
    }

    #[test]
    fn of_two_refs_the_shorter_one_stays_whole() {
        let long = "feature/retry-uploads-that-failed";
        assert_eq!(both_shortened("main", long, 24), ("main".to_owned(), shortened(long, 20)));
        assert_eq!(both_shortened(long, "main", 24), (shortened(long, 20), "main".to_owned()));
        assert_eq!(both_shortened(long, long, 24), (shortened(long, 12), shortened(long, 12)));
        assert_eq!(both_shortened("main", "dev", 24), ("main".to_owned(), "dev".to_owned()));
    }
}

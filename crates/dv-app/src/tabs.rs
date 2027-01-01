//! The tabs in the title bar. Where there is room, each is as wide as its names. With less they get
//! narrower, then all but the one shown give up the room of the button that closes them, and then they
//! are folded to circles with two letters. What doesn't fit then scrolls.

use crate::glass::{self, Glass};
use crate::review::Review;
use crate::soft_ends::{FADE, soft_ends};
use crate::theme::*;
use crate::ui::{CONTROL_H, INNER_H, TipExt, icon_button, inner_button, text_width};
use crate::workspace::Workspace;
use gpui::{
    AnyElement, AppContext, AvailableSpace, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};

/// Two rows of text at the largest interface font, and room around them in the title bar.
const TAB_H: f32 = 38.;
/// How wide a tab gets, whatever it says.
const MOST: f32 = 270.;
/// How narrow they get while each has room for its button: `feature/` and the start of what follows.
const LEAST: f32 = 168.;
/// And without that, before they are folded. One with a count at its end has the room for that besides.
const LEAST_NARROW: f32 = 96.;
/// A folded one.
const FOLDED: f32 = TAB_H;

/// Between them, and around them in the strip.
const GAP: f32 = 6.;
const BEFORE: f32 = 8.;
const AFTER: f32 = 2.;
/// In a tab: before its mark, around its names, and after the button at its end or without that.
const START: f32 = 14.;
const INNER_GAP: f32 = 8.;
const END: f32 = 9.;
const BARE_END: f32 = 14.;
/// The button that closes a tab, or the count in its place, and the gap before it.
const BUTTON: f32 = INNER_GAP + INNER_H;

/// The strip the tabs are in.
#[derive(Default)]
pub(crate) struct Strip {
    pub(crate) scroll: ScrollHandle,
    /// The active tab, and how many there were, when the user scrolled them. Until then, and from the
    /// next change on, the active one is kept in view.
    scrolled: Option<(usize, usize)>,
    /// The one the pointer is on, of those with room for their button only then.
    pointed: Option<usize>,
    /// Whether the clicks that follow each other began on a tab, which that shows.
    clicked: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fold {
    /// Each has room for its button.
    None,
    Narrow,
    Folded,
}

/// What a tab says, and how wide it is with all of that and its button.
struct Says {
    project: SharedString,
    name: SharedString,
    /// The name without what is before its last `/`, if it has that.
    short: Option<SharedString>,
    file: Option<String>,
    color: u32,
    /// The width of the names, and of what is around them.
    project_w: f32,
    name_w: f32,
    around: f32,
    /// How many comments have new answers, and how many answers there are.
    waiting: usize,
    answers: usize,
}

impl Says {
    fn full(&self) -> f32 {
        self.name_w.max(self.project_w) + self.around
    }
}

/// How wide the tabs are in `room`, given how wide each is with all it says (`full`), and which have
/// a count at their end.
fn fit(full: &[f32], counted: &[bool], active: usize, room: f32) -> (Fold, Vec<f32>) {
    // The one shown has room between the ends that fade.
    let beside = if full.len() > 1 { 2. * FADE } else { BEFORE + AFTER };
    let own = full[active].min(MOST).min((room - beside).max(LEAST_NARROW));
    let room = room - BEFORE - AFTER - GAP * full.len().saturating_sub(1) as f32;
    let each: Vec<_> = full.iter().map(|&w| (w.min(MOST), LEAST)).collect();
    if let Some(widths) = share(&each, room) {
        return (Fold::None, widths);
    }
    let narrow = |i: usize| {
        let (full, extra) = if counted[i] { (full[i], BUTTON + END - BARE_END) } else { (full[i] - BUTTON - END + BARE_END, 0.) };
        // No wider than they were with it, or they would grow as the window gets narrower.
        (full.min(LEAST), LEAST_NARROW + extra)
    };
    let each: Vec<_> = (0..full.len()).map(|i| if i == active { (own, own) } else { narrow(i) }).collect();
    match share(&each, room) {
        Some(widths) => (Fold::Narrow, widths),
        None => (Fold::Folded, (0..full.len()).map(|i| if i == active { own } else { FOLDED }).collect()),
    }
}

/// `room` shared between tabs, each of which is as wide as it needs and has a least: the widest get
/// narrower first. None if there isn't even the least for all.
fn share(tabs: &[(f32, f32)], room: f32) -> Option<Vec<f32>> {
    let widths = |cap: f32| tabs.iter().map(move |&(needs, least)| needs.min(cap.max(least)));
    let cap = (0..=MOST as usize).rev().map(|cap| cap as f32).find(|&cap| widths(cap).sum::<f32>() <= room)?;
    Some(widths(cap).collect())
}

/// How far a strip is scrolled, `all` of it wide and `room` seen, for the tab from `start` to `end` to be
/// seen beside the ends that fade: as little from `at` as that takes.
fn in_view(at: f32, start: f32, end: f32, room: f32, all: f32) -> f32 {
    at.max(end + FADE - room).min(start - FADE).clamp(0., (all - room).max(0.))
}

/// What a tab calls its repository, which may not be read yet.
pub(crate) fn project(tab: &Review) -> SharedString {
    if tab.project.is_empty() { tab.spec_name().into() } else { tab.project.clone() }
}

/// Two letters for a name: the first ones of its last part's first two words, or of its only one. A
/// `file`'s extension is none of them, as most would have the same.
fn letters(name: &str, file: bool) -> String {
    let last = name.rsplit('/').find(|part| !part.is_empty()).unwrap_or(name);
    let last = last.rsplit_once('.').map(|(stem, _)| stem).filter(|stem| file && !stem.is_empty()).unwrap_or(last);
    let mut words = last.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    match (words.next(), words.next()) {
        (Some(one), Some(two)) => one.chars().take(1).chain(two.chars().take(1)).collect(),
        (Some(one), None) => one.chars().take(2).collect(),
        _ => last.chars().take(2).collect(),
    }
}

impl Workspace {
    /// The tabs, with the button for a new one beside them, in the room that the title bar has left. What
    /// is in it is made once that is known.
    pub(crate) fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ws = cx.entity();
        gpui::canvas(
            move |at, window, cx| {
                let mut tabs = ws.update(cx, |ws, cx| ws.render_tabs(f32::from(at.size.width), window, cx));
                tabs.prepaint_as_root(at.origin, at.size.map(AvailableSpace::Definite), window, cx);
                tabs
            },
            |_, mut tabs, window, cx| tabs.paint(window, cx),
        )
        .flex_1()
        .min_w_0()
        .h_full()
    }

    /// Whether a click goes on from one on a tab, as the second of a double click does, which keeps the
    /// tab. The first shows the tab, which moves the others and the buttons: any can be under the pointer
    /// by then, so each asks this first.
    pub(crate) fn belongs_to_tab(&mut self, ev: &ClickEvent, cx: &mut Context<Self>) -> bool {
        self.strip.clicked &= ev.click_count() > 1;
        if self.strip.clicked && ev.click_count() == 2 {
            self.keep_tab(self.active, cx);
        }
        self.strip.clicked
    }

    fn says(&self, i: usize, window: &Window, cx: &gpui::App) -> Says {
        let tab = &self.tabs[i];
        let r = tab.read(cx);
        let color = match (&r.info, &r.title_repo) {
            (Some(info), _) => self.repos.iter().find(|r| r.is(info)).map_or_else(|| self.repo_color(&info.main_root), |r| r.color),
            (None, Some(repo)) => self.repo_color(repo),
            _ => FG_LINE_NO.get(),
        };
        let project = project(r);
        // One that goes through a list is called that, whichever file it is at.
        let list = r.lists.as_ref().map_or(r, |l| l.read(cx));
        let name: SharedString = match (&r.file, list.scope()) {
            (Some(_), crate::found::Scope::Definitions) => format!("Definitions · {}", list.query).into(),
            (Some(_), crate::found::Scope::References) => format!("References · {}", list.query).into(),
            (Some(f), _) if !f.is_chosen() => f.version.label.clone().into(),
            (Some(f), _) => f.name().to_owned().into(),
            _ => r.branch.clone(),
        };
        let file = r.file.as_ref().map(|f| f.path.clone());
        let short = name.rsplit_once('/').filter(|(_, last)| file.is_none() && !last.is_empty()).map(|(_, last)| last.to_owned().into());
        let font = |weight| gpui::Font { weight, ..gpui::font(ui_font()) };
        let slanted = gpui::Font { style: gpui::FontStyle::Italic, ..font(FontWeight::MEDIUM) };
        // Slanted or not: keeping a tab doesn't move the others.
        let name_w = text_width(name.clone(), font(FontWeight::MEDIUM), tx(TEXT), window).max(text_width(name.clone(), slanted, tx(TEXT), window));
        let mark = if file.is_some() { 14. } else { 8. };
        let (waiting, answers) = if i == self.active { (0, 0) } else { self.waiting_in(tab.entity_id(), r, cx) };
        Says {
            // A pixel more than it takes, as the screen's pixels are rounded to.
            project_w: f32::from(text_width(project.clone(), font(FontWeight::NORMAL), tx(SMALL), window)).ceil() + 1.,
            name_w: f32::from(name_w).ceil() + 1.,
            around: START + mark + INNER_GAP + BUTTON + END + 2.,
            project,
            name,
            short,
            file,
            color,
            waiting,
            answers,
        }
    }

    fn render_tabs(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // The button beside them, and the room around that.
        let room = room - 4. - CONTROL_H - 8.;
        let says: Vec<Says> = (0..self.tabs.len()).map(|i| self.says(i, window, cx)).collect();
        let (full, counted): (Vec<_>, Vec<_>) = says.iter().map(|s| (s.full(), s.waiting > 0)).unzip();
        let (fold, widths) = if says.is_empty() { (Fold::None, Vec::new()) } else { fit(&full, &counted, self.active, room) };
        if fold != Fold::Narrow {
            self.strip.pointed = None;
        }
        let all = BEFORE + widths.iter().map(|w| w + GAP).sum::<f32>() - if widths.is_empty() { 0. } else { GAP } + AFTER;
        // Whatever changes around it: the window, or what else the title bar shows.
        if self.strip.scrolled != Some((self.active, self.tabs.len())) {
            self.strip.scrolled = None;
            let start = BEFORE + widths.iter().take(self.active).map(|w| w + GAP).sum::<f32>();
            let own = widths.get(self.active).copied().unwrap_or_default();
            let at = in_view(-f32::from(self.strip.scroll.offset().x), start, start + own, room, all);
            self.strip.scroll.set_offset(point(px(-at), px(0.)));
        }
        let tabs: Vec<AnyElement> = says.into_iter().zip(widths).enumerate().map(|(i, (says, w))| self.render_tab(i, says, w, fold, cx)).collect();
        div()
            .size_full()
            .flex()
            .items_center()
            .child(glass::strip_shadows(&self.strip.scroll, self.tabs.len()))
            .child(soft_ends(
                &self.strip.scroll,
                true,
                div()
                    .id("tabs")
                    .debug_selector(|| "tabs".into())
                    .h_full()
                    .flex_none()
                    .w(px(all.min(room)))
                    .flex()
                    .items_center()
                    .gap(px(GAP))
                    .pl(px(BEFORE))
                    .pr(px(AFTER))
                    .overflow_x_scroll()
                    .track_scroll(&self.strip.scroll)
                    .on_scroll(cx.listener(|this, _, _, _| {
                        if this.strip.scroll.max_offset().x > px(0.) {
                            this.strip.scrolled = Some((this.active, this.tabs.len()));
                        }
                    }))
                    .children(tabs),
            ))
            // Beside them, so it stays when they don't all fit.
            .child(glass::capsule(
                icon_button("new-tab", Icon::new(IconName::Plus))
                    .tip_keys("New tab", Some("⌘T"))
                    .debug_selector(|| "new-tab".into())
                    .flex_none()
                    .ml(px(4.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                        if !this.belongs_to_tab(ev, cx) {
                            this.open_switcher(true, window, cx);
                        }
                    })),
            ))
            .into_any_element()
    }

    fn render_tab(&self, i: usize, says: Says, w: f32, fold: Fold, cx: &mut Context<Self>) -> AnyElement {
        // On Solstice the dark plum sky and the inactive tabs are almost the same colour.
        let solstice = cx.try_global::<crate::persist::Settings>().is_some_and(|s| {
            matches!(s.background(is_light()), crate::backdrop::Background::Pattern(crate::patterns::Pattern::Solstice))
        });
        let tab = &self.tabs[i];
        let temporary = tab.read(cx).temporary;
        let on = i == self.active;
        let folded = fold == Fold::Folded && !on;
        let just_kept = self.kept == Some(tab.entity_id());
        let group: SharedString = format!("tab-{i}").into();
        let Says { project, name, short, file, color, project_w, name_w, around, waiting, answers } = says;
        let dragged = DraggedTab { ix: i, color, file: file.clone(), project: project.clone(), name: name.clone(), temporary };
        // With the pointer on it, a narrow one gets its button; what it says is only cut shorter then.
        let bare = fold == Fold::Narrow && !on && waiting == 0;
        let (button, bare_now) = (!bare || self.strip.pointed == Some(i), bare && self.strip.pointed != Some(i));
        let text_room = w - around + if bare { BUTTON + END - BARE_END } else { 0. };
        let shown = short.filter(|_| name_w > text_room).unwrap_or_else(|| name.clone());
        let cut = folded || shown != name || name_w.max(project_w) > text_room;
        let tip = [
            cut.then(|| format!("{project} · {name}")),
            (waiting > 0).then(|| crate::unseen::says_new(answers)),
            temporary.then(|| "Double-click to keep".to_owned()),
        ];
        let tip = tip.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let count = (waiting > 0).then(|| crate::ui::count_box(format!("tab-answers-{i}"), false, if waiting < 100 { waiting.to_string() } else { "99+".to_owned() }, true, 1));
        glass::tab(div()
            .id(crate::diff_pane::eid("tab", i))
            .debug_selector(move || format!("tab-{i}"))
            .group(group.clone())
            .flex()
            .flex_none()
            .items_center()
            .h(px(TAB_H))
            .w(px(w))
            .glass_tab(on)
            .when(solstice && !on, |d| d.bg(ca(TAB_WASH)).border_color(ca(GLASS_EDGE)))
            .when(temporary, |d| d.border_dashed().border_color(ca(TEMPORARY_EDGE)))
            .when(!tip.is_empty(), |d| d.tip(tip))
            .relative()
            .cursor_pointer()
            .when(!on, |d| d.hover(move |s| {
                let s = crate::ui::pointed(s);
                if temporary { s.border_color(ca(TEMPORARY_EDGE_HOVER)) } else { s }
            }))
            .when(just_kept && !cx.reduce_motion(), |d| d.child(kept_ring()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_tab(i, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if !this.belongs_to_tab(ev, cx) {
                    this.strip.clicked = true;
                    this.activate(i, window, cx);
                }
            }))
            .when(bare, |d| d.on_hover(cx.listener(move |this, &over: &bool, _, cx| {
                if over || this.strip.pointed == Some(i) {
                    this.strip.pointed = over.then_some(i);
                    cx.notify();
                }
            })))
            .on_drag(dragged, |t: &DraggedTab, _, _, cx| cx.new(|_| t.clone()))
            .drag_over::<DraggedTab>(|s, _, _, _| s.border_color(c(ACCENT)))
            .on_drop(cx.listener(move |this, t: &DraggedTab, _, cx| this.move_tab(t.ix, i, cx)))
            .map(|d| {
                if folded {
                    let count = count.map(|count| div().absolute().top(px(-4.)).right(px(-5.)).child(count.bg(c(ACCENT)).text_color(c(ON_ACCENT))));
                    return d.justify_center().child(folded_label(letters(&name, file.is_some()), color, temporary)).children(count);
                }
                let repo_text = if on { TAB_REPO_ON } else { FG_MUTED };
                d.gap(px(INNER_GAP)).pl(px(START)).pr(px(if bare_now { BARE_END } else { END })).overflow_hidden()
                    .children(tab_label(file.as_deref(), color, project, shown, on, temporary, repo_text))
                    // Visible on the active or hovered tab; else the count of its new answers is in its place.
                    .when(button, |d| d.child(div().relative().flex_none().children(count.map(|count| {
                        div().absolute().inset_0().flex().items_center().justify_center().group_hover(group.clone(), |s| s.invisible()).child(count)
                    })).child(
                        inner_button(crate::diff_pane::eid("tab-close", i), Icon::new(IconName::Close))
                            .debug_selector(move || format!("tab-close-{i}"))
                            .text_color(if on || bare { c(FG_MUTED) } else { ca(CLEAR) })
                            .group_hover(group, |s| s.text_color(c(FG_MUTED)))
                            .tip_keys("Close tab", Some("⌘W"))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                if !this.belongs_to_tab(ev, cx) {
                                    this.close_tab(i, window, cx);
                                }
                            })),
                    )))
            })).into_any_element()
    }
}

/// What a folded tab says: two letters of its name, over the repository's colour.
fn folded_label(letters: String, color: u32, temporary: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .child(
            div()
                .debug_selector(|| "tab-letters".into())
                .text_size(tx(SECONDARY))
                .line_height(tx(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .when(temporary, |d| d.italic())
                .text_color(c(if temporary { FG_MUTED } else { FG }))
                .child(letters),
        )
        .child(div().w(px(12.)).h(px(3.)).rounded_full().bg(c(repo_display(color))))
}

/// How long the ring around a tab just kept takes to fade.
pub const KEPT_RING: std::time::Duration = std::time::Duration::from_millis(700);

/// Around a tab that was just kept, for a moment.
fn kept_ring() -> impl IntoElement {
    let fade = gpui::Animation::new(KEPT_RING).with_easing(gpui::ease_in_out);
    gpui::AnimationExt::with_animation(div().debug_selector(|| "kept-ring".into()).absolute().inset_0().rounded_control().border_2().border_color(c(ACCENT)), "kept", fade, |d, t| d.opacity(1. - t))
}

/// What a tab says: the branch (or the file), and over it the repository, small. Beside them
/// the repository's colour, or the file's kind. A temporary one is slanted.
fn tab_label(file: Option<&str>, color: u32, project: SharedString, name: SharedString, on: bool, temporary: bool, repo_text: Tone) -> [AnyElement; 2] {
    let row = |text: SharedString| div().whitespace_nowrap().overflow_hidden().text_ellipsis().child(text);
    [
        match file {
            Some(path) => crate::file_tab::tab_glyph(path),
            None => crate::ui::repo_dot(color).into_any_element(),
        },
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(row(project).debug_selector(|| "tab-project".into()).text_size(tx(SMALL)).line_height(tx(12.)).text_color(c(repo_text)))
            .child(
                row(name)
                    .debug_selector(|| "tab-name".into())
                    .text_size(tx(TEXT))
                    .line_height(tx(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(temporary, |d| d.italic())
                    .text_color(c(match (on, temporary) {
                        (true, _) => FG_ON,
                        (_, true) => FG_MUTED,
                        _ => FG,
                    })),
            )
            .into_any_element(),
    ]
}

/// A tab being dragged to another place in the title bar (also what the drag shows).
#[derive(Clone)]
pub struct DraggedTab {
    ix: usize,
    color: u32,
    /// A file's path: its name is shown with its kind.
    file: Option<String>,
    project: SharedString,
    name: SharedString,
    temporary: bool,
}

impl Render for DraggedTab {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        glass::bar(div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(TAB_H))
            .max_w(px(MOST))
            .px(px(14.))
            .opacity(0.9)
            .font_family(ui_font())
            .children(tab_label(self.file.as_deref(), self.color, self.project.clone(), self.name.clone(), true, self.temporary, FG_MUTED)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_get_narrower_and_then_fold() {
        let fits = |full: &[f32], counted: &[bool], active, room: f32| fit(full, counted, active, room + BEFORE + AFTER + GAP * (full.len() - 1) as f32);
        let none = [false; 3];
        // As wide as they need, but none wider than most.
        assert_eq!(fits(&[120., 200., 400.], &none, 0, 900.), (Fold::None, vec![120., 200., 270.]));
        // The widest give way first, down to the least that has room for a button.
        assert_eq!(fits(&[120., 200., 400.], &none, 0, 520.), (Fold::None, vec![120., 200., 200.]));
        assert_eq!(fits(&[120., 200., 400.], &none, 0, 456.), (Fold::None, vec![120., 168., 168.]));
        // Then the one shown keeps its name, and the others the room without a button.
        assert_eq!(fits(&[120., 200., 400.], &none, 1, 455.), (Fold::Narrow, vec![95., 200., 160.]));
        assert_eq!(fits(&[230., 200., 400.], &[true, false, false], 1, 200. + 121. + 96.), (Fold::Narrow, vec![121., 200., 96.]));
        assert_eq!(fits(&[230., 200., 400.], &[true, false, false], 1, 200. + 121. + 95.), (Fold::Folded, vec![38., 200., 38.]));
        // With less room none gets wider.
        let each = [230., 200., 400., 320., 180.];
        let widths: Vec<_> = (100..1400).rev().map(|room| fit(&each, &[false, true, false, false, false], 1, room as f32).1).collect();
        for two in widths.windows(2) {
            assert!((0..5).filter(|&i| i != 1).all(|i| two[1][i] <= two[0][i]), "{two:?}");
        }
        // The one shown fits beside the ends that fade, and one that is alone in all the room.
        assert_eq!(fit(&[230., 400.], &[false; 2], 1, 300.), (Fold::Folded, vec![38., 300. - 2. * FADE]));
        assert_eq!(fit(&[400.], &[false], 0, 150.), (Fold::Narrow, vec![140.]));
    }

    #[test]
    fn the_tab_shown_is_beside_the_ends_that_fade() {
        // All fits.
        assert_eq!(in_view(50., 8., 100., 300., 200.), 0.);
        // It is seen: nothing moves.
        assert_eq!(in_view(100., 200., 300., 300., 900.), 100.);
        // Off at the right, and at the left.
        assert_eq!(in_view(0., 400., 500., 300., 900.), 500. + FADE - 300.);
        assert_eq!(in_view(400., 200., 300., 300., 900.), 200. - FADE);
        // The first and the last have nothing beside them that would fade.
        assert_eq!(in_view(400., 8., 100., 300., 900.), 0.);
        assert_eq!(in_view(0., 800., 898., 300., 900.), 600.);
        // Wider than there is room: from its start.
        assert_eq!(in_view(0., 400., 690., 300., 900.), 400. - FADE);
    }

    #[test]
    fn letters_of_names() {
        let names = ["feature/retry-sensors", "main", "release/1.5", "a", "feature/", "fix/JIRA-12-crash", "šírka/čas_dňa", "-", ""];
        assert_eq!(names.map(|n| letters(n, false)), ["rs", "ma", "15", "a", "fe", "J1", "čd", "-", ""]);
        let files = ["sensors.ts", "station.ts", "file_mark.rs", ".gitignore", "Makefile", "a.test.ts", "References · read"];
        assert_eq!(files.map(|n| letters(n, true)), ["se", "st", "fm", "gi", "Ma", "at", "Rr"]);
    }
}

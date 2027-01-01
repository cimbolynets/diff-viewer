//! What a window without tabs shows: the branches that were reviewed last, each growing out of one trunk
//! in the colour of its repository; before there are any, how to get to the first one.

use crate::glass::{self, Glass};
use crate::persist::Recent;
use crate::review::kbd;
use crate::theme::*;
use crate::ui::{TipExt, button, main_button};
use crate::workspace::Workspace;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, PathBuilder, Pixels, Point, Styled, StyledImage,
    StatefulInteractiveElement, Window, canvas, div, fill, img, linear_color_stop, linear_gradient, point, px, size,
};
use gpui_component::{Icon, IconName};

/// A review of a branch: its colours are in it by their names.
pub(crate) const PICTURE: &str = include_str!("../assets/changes.svg");
const PICTURE_W: f32 = 520.;
const PICTURE_H: f32 = 316.;

/// No more branches than these, however high the window is.
const MOST: usize = 6;
/// From the middle of a branch to that of the next one, and how high it is.
const STEP: f32 = 78.;
const HIGH: f32 = 52.;
/// How wide a branch is at least, and at most.
const NARROW: f32 = 230.;
const WIDE: f32 = 400.;
/// From the trunk to the end of a line, where there is room, and at least.
const LINE_W: f32 = 300.;
const SHORT_LINE_W: f32 = 90.;
/// From the end of a line to its branch.
const TO_BRANCH: f32 = 26.;
/// What is around the branches: the actions under them, and the space over and under it all.
const AROUND: f32 = 130.;

/// The latest of what was reviewed on each branch.
fn latest(recents: &[Recent], most: usize) -> Vec<&Recent> {
    let mut out: Vec<&Recent> = Vec::new();
    for r in recents {
        if out.len() < most && !out.iter().any(|o| (&o.repo, &o.label) == (&r.repo, &r.label)) {
            out.push(r);
        }
    }
    out
}

/// Paints the lines from the trunk, at the middle of the left edge of `at`, to each branch, at the right
/// one: `step` from one to the next, the first half of one from the top.
fn paint_lines(at: Bounds<Pixels>, step: f32, colors: &[u32], window: &mut Window) {
    let (w, middle) = (at.size.width, at.center().y);
    for (i, &color) in colors.iter().enumerate() {
        let y = at.top() + px(step * (i as f32 + 0.5));
        let along = |x: f32, y: Pixels| point(at.left() + w * x, y);
        let (from, to) = (along(0., middle), along(0.87, y));
        let (a, b) = (along(0.5, middle), along(0.37, y));
        // It comes out of nothing, and its light is around it.
        for (width, light) in [(9., if is_light() { 0.13 } else { 0.18 }), (2.6, 1.)] {
            let mut line = PathBuilder::stroke(px(width));
            line.move_to(from);
            line.cubic_bezier_to(to, a, b);
            line.line_to(along(1., y));
            if let Ok(line) = line.build() {
                let shade = |light: f32| gpui::rgb(color).alpha(light);
                window.paint_path(line, linear_gradient(90., linear_color_stop(shade(0.), 0.), linear_color_stop(shade(light), 0.5)));
            }
        }
        let dot = |at: Point<Pixels>, r: f32, light: f32| fill(Bounds::centered_at(at, size(px(2. * r), px(2. * r))), gpui::rgb(color).alpha(light)).corner_radii(px(r));
        // Its commits, not in line with those of the others.
        for t in [0.62, 0.8].map(|t| t + 0.03 * (i % 3) as f32) {
            let u = 1. - t;
            let on = |p: fn(&Point<Pixels>) -> Pixels| p(&from) * (u * u * u) + p(&a) * (3. * u * u * t) + p(&b) * (3. * u * t * t) + p(&to) * (t * t * t);
            window.paint_quad(dot(point(on(|p| p.x), on(|p| p.y)), 4., 1.));
        }
        window.paint_quad(dot(along(1., y), 12., 0.22));
        window.paint_quad(dot(along(1., y), 6.5, 1.));
    }
}

impl Workspace {
    pub(crate) fn render_start(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let room = crate::ui::inside(window).size;
        let panels = crate::ui::panels(cx);
        let w = f32::from(room.width) - if panels.sidebar_open { panels.sidebar_w } else { 0. };
        let h = f32::from(room.height) - TITLE_BAR_H - AROUND;
        let whole = div().flex_1().min_w_0().overflow_hidden().flex().flex_col().items_center().justify_center().text_size(tx(TEXT)).text_color(c(FG_MUTED));
        let all = latest(&self.recents, ((h / ux(STEP)) as usize).clamp(1, MOST));
        if self.repos.is_empty() || all.is_empty() {
            let says = if self.repos.is_empty() { "Add a repository" } else { "Open a branch" };
            return whole
                // Seen as the middle, with the words under the picture.
                .pb(px(40.))
                .child(img(crate::no_file::filled_in(PICTURE)).w(px(PICTURE_W)).max_w_full().h(px(PICTURE_H)).min_h_0().flex_shrink(1.).object_fit(ObjectFit::Contain))
                .child(div().flex_none().mt(px(6.)).mb(px(14.)).text_size(tx(HEADLINE)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child(says))
                .child(self.ways_to_start(cx))
                .into_any_element();
        }
        // Narrow, the lines are shorter first, and then the branches.
        let branch_w = ux(WIDE).min(w - SHORT_LINE_W - TO_BRANCH - 40.).max(120.);
        let line_w = (w - branch_w - TO_BRANCH - 40.).clamp(SHORT_LINE_W, LINE_W);
        let step = ux(STEP);
        let colors: Vec<u32> = all.iter().map(|r| repo_display(self.repo_color(&r.repo)) & 0xffffff).collect();
        let high = step * all.len() as f32;
        let branches: Vec<_> = all.iter().enumerate().map(|(i, r)| self.render_branch(i, r, branch_w, cx)).collect();
        whole
            .pb(px(20.))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(TO_BRANCH))
                    .child(div().flex_none().w(px(line_w)).h(px(high)).child(canvas(|_, _, _| (), move |at, _, window, _| paint_lines(at, step, &colors, window)).size_full()))
                    .child(div().flex_none().flex().flex_col().children(branches)),
            )
            .child(div().flex_none().mt(px(26.)).child(self.ways_to_start(cx)))
            .into_any_element()
    }

    /// One that was reviewed: its repository over it, and how long ago. A click opens it as it was
    /// compared.
    fn render_branch(&self, ix: usize, recent: &Recent, w: f32, cx: &mut Context<Self>) -> Div {
        let (repo, branch) = recent.named();
        let (repo, branch) = (repo.to_owned(), branch.to_owned());
        let spec = self.spec_of(recent);
        let cut = |d: Div| d.min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap();
        let el = button(("start-branch", ix))
            .on_clear(false)
            .debug_selector(move || format!("start-branch-{ix}"))
            .h(px(ux(HIGH)))
            .min_w(px(ux(NARROW).min(w)))
            .max_w(px(w))
            .px(px(22.))
            .gap(px(24.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(cut(div()).text_size(tx(SMALL)).text_color(c(FG_MUTED)).child(repo))
                    .child(cut(div()).text_size(tx(TITLE)).text_color(c(FG)).child(branch)),
            )
            .child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).child(dv_core::when::short(recent.at as i64)))
            .tip(crate::switcher::compared(recent))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(spec.clone(), None, false, true, window, cx)));
        div().h(px(ux(STEP))).flex().items_center().child(glass::capsule(el))
    }

    /// To a branch that isn't there, or to a repository.
    fn ways_to_start(&self, cx: &mut Context<Self>) -> Div {
        let add = cx.listener(|this, _: &ClickEvent, window, cx| this.prompt_add_repo(window, cx));
        let ways = div().flex_none().flex().flex_wrap().justify_center().gap(px(10.));
        if self.repos.is_empty() {
            return ways.child(main_button("start-add", "Add repository…", true).debug_selector(|| "start-add".into()).on_click(add));
        }
        let open = button("start-open").on_clear(false).debug_selector(|| "start-open".into()).child(kbd("⌘K")).child("Open branch");
        let open = open.on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_switcher(false, window, cx)));
        let add = button("start-add").on_clear(false).debug_selector(|| "start-add".into()).child(Icon::new(IconName::Plus).size(px(14.))).child("Add repository…").on_click(add);
        ways.child(glass::capsule(open)).child(glass::capsule(add))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::compare::Preset;

    #[test]
    fn a_branch_is_there_once_as_it_was_reviewed_last() {
        let one = |repo: &str, branch: &str, preset, at| Recent {
            repo: repo.into(),
            path: repo.into(),
            branch: None,
            label: format!("{repo} › {branch}"),
            preset,
            comparison: None,
            explicit: None,
            at,
        };
        let recents = [one("a", "x", Preset::Uncommitted, 4), one("a", "x", Preset::LocalBase, 3), one("b", "x", Preset::LocalBase, 2), one("a", "y", Preset::LocalBase, 1)];
        let at = |most| latest(&recents, most).iter().map(|r| r.at).collect::<Vec<_>>();
        assert_eq!((at(6), at(2)), (vec![4, 2, 1], vec![4, 2]));
        assert_eq!(recents[2].named(), ("b", "x"));
    }
}

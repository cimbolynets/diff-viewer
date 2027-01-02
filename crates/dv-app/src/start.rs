//! What a window without tabs shows: the branches that were reviewed last, growing out of their
//! repositories in the colour of each; before there are any, how to get to the first one.

use crate::glass::{self, Glass};
use crate::persist::Recent;
use crate::review::kbd;
use crate::theme::*;
use crate::ui::{SMALL_ICON, TipExt, button, main_button};
use crate::workspace::Workspace;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, PathBuilder, Pixels, Point, Styled, StyledImage,
    StatefulInteractiveElement, Window, canvas, div, fill, img, point, px, size,
};
use gpui_component::{Icon, IconName};

/// A review of a branch: its colours are in it by their names.
pub(crate) const PICTURE: &str = include_str!("../assets/changes.svg");
const PICTURE_W: f32 = 520.;
const PICTURE_H: f32 = 316.;

/// No more branches than these, however high the window is.
const MOST: usize = 6;
/// From the middle of a branch to that of the next one, and how high it is.
const STEP: f32 = 48.;
const HIGH: f32 = 40.;
/// The same of a repository's name, over its branches.
const NAME_STEP: f32 = 36.;
const NAME_HIGH: f32 = 28.;
/// Between two repositories.
const APART: f32 = 18.;
/// How wide the branches are at least, and at most: all as wide as the longest name needs.
const NARROW: f32 = 300.;
const WIDE: f32 = 600.;
/// The text in them, from their ends.
const INSET: f32 = 20.;
/// The lines to the left of the branches, and how far from them they end.
const LINES_W: f32 = 64.;
const TO_BRANCH: f32 = 18.;
/// How round a line turns to its branch.
const TURN: f32 = 18.;
/// From the lines to the edge of the window.
const EDGE: f32 = 16.;
/// What is around the branches: the actions under them, and the space over and under it all.
const AROUND: f32 = 130.;

/// The latest of what was reviewed on each branch, by repository, the one reviewed last first: as many
/// of them as fit into `room`.
fn latest(recents: &[Recent], room: f32) -> Vec<Vec<&Recent>> {
    let mut out: Vec<Vec<&Recent>> = Vec::new();
    let mut high = -ux(APART);
    for r in recents {
        let n = out.iter().map(Vec::len).sum::<usize>();
        let own = out.iter().position(|of| of[0].repo == r.repo);
        if own.is_some_and(|i| out[i].iter().any(|o| o.label == r.label)) {
            continue;
        }
        high += ux(STEP) + if own.is_none() { ux(NAME_STEP) + ux(APART) } else { 0. };
        if n == MOST || n > 0 && high > room {
            break;
        }
        match own {
            Some(i) => out[i].push(r),
            None => out.push(vec![r]),
        }
    }
    out
}

/// Paints a repository, at the top left of `at`, and the line from it to each of its `n` branches, which
/// end at the right edge.
fn paint_lines(at: Bounds<Pixels>, n: usize, color: u32, window: &mut Window) {
    let (x, top, turn) = (at.left() + px(14.), at.top() + px(ux(NAME_STEP) / 2.), px(TURN));
    let y = |i: usize| at.top() + px(ux(NAME_STEP) + ux(STEP) * (i as f32 + 0.5));
    let shade = |light: f32| gpui::rgb(color).alpha(light);
    // Their light is around them.
    for (width, light) in [(8., if is_light() { 0.13 } else { 0.18 }), (2.4, 1.)] {
        let mut lines = PathBuilder::stroke(px(width));
        for i in 0..n {
            lines.move_to(point(x, if i == 0 { top } else { y(i - 1) - turn }));
            lines.line_to(point(x, y(i) - turn));
            lines.cubic_bezier_to(point(x + turn, y(i)), point(x, y(i) - turn * 0.35), point(x + turn * 0.35, y(i)));
            lines.line_to(point(at.right(), y(i)));
        }
        if let Ok(lines) = lines.build() {
            window.paint_path(lines, shade(light));
        }
    }
    let mut dot = |at: Point<Pixels>, r: f32| {
        for (r, light) in [(r + 5., 0.22), (r, 1.)] {
            window.paint_quad(fill(Bounds::centered_at(at, size(px(2. * r), px(2. * r))), shade(light)).corner_radii(px(r)));
        }
    };
    dot(point(x, top), 7.5);
    (0..n).for_each(|i| dot(point(at.right(), y(i)), 5.5));
}

/// A line of text, cut where there is no room for it.
fn cut(text: &str) -> Div {
    div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c(FG)).child(text.to_owned())
}

impl Workspace {
    pub(crate) fn render_start(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let room = crate::ui::inside(window).size;
        let panels = crate::ui::panels(cx);
        let w = f32::from(room.width) - if panels.sidebar_open { panels.sidebar_w } else { 0. };
        let h = f32::from(room.height) - TITLE_BAR_H - AROUND;
        let whole = div().flex_1().min_w_0().overflow_hidden().flex().flex_col().items_center().justify_center().text_size(tx(TEXT)).text_color(c(FG_MUTED));
        let all = latest(&self.recents, h);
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
        // The branches are in the middle, so there is as much room on their right as the lines take.
        let wide = ux(WIDE).min(w - 2. * (LINES_W + TO_BRANCH + EDGE)).max(120.);
        let mut first = 0;
        let repos: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(i, of)| {
                first += of.len();
                self.render_repo(i, of, first - of.len(), cx)
            })
            .collect();
        whole
            .pb(px(20.))
            .child(div().flex_none().min_w(px(ux(NARROW).min(wide))).max_w(px(wide)).flex().flex_col().gap(px(ux(APART))).children(repos))
            .child(div().flex_none().mt(px(26.)).child(self.ways_to_start(cx)))
            .into_any_element()
    }

    /// A repository's name over its branches, the lines to their left. `first` is the number of the first
    /// branch among all.
    fn render_repo(&self, ix: usize, branches: &[&Recent], first: usize, cx: &mut Context<Self>) -> Div {
        let color = repo_display(self.repo_color(&branches[0].repo)) & 0xffffff;
        let n = branches.len();
        let lines = canvas(|_, _, _| (), move |at, _, window, _| paint_lines(at, n, color, window)).size_full();
        let name = div().debug_selector(move || format!("start-repo-{ix}")).h(px(ux(NAME_HIGH))).px(px(INSET)).border_1().border_color(ca(CLEAR)).flex().items_center();
        let name = name.child(cut(branches[0].named().0).text_size(tx(TEXT)).font_weight(FontWeight::SEMIBOLD));
        div()
            .relative()
            .flex()
            .flex_col()
            .child(div().absolute().left(px(-LINES_W - TO_BRANCH)).top_0().bottom_0().w(px(LINES_W)).child(lines))
            .child(div().h(px(ux(NAME_STEP))).flex().items_center().child(glass::capsule(name)))
            .children(branches.iter().enumerate().map(|(i, r)| self.render_branch(first + i, r, cx)))
    }

    /// One that was reviewed, and how long ago. A click opens it as it was compared.
    fn render_branch(&self, ix: usize, recent: &Recent, cx: &mut Context<Self>) -> Div {
        let spec = self.spec_of(recent);
        let el = button(("start-branch", ix))
            .on_clear(false)
            .debug_selector(move || format!("start-branch-{ix}"))
            .h(px(ux(HIGH)))
            .w_full()
            .px(px(INSET))
            .gap(px(36.))
            .child(div().flex_1().min_w_0().flex().child(cut(recent.named().1).text_size(tx(TITLE))))
            .child(div().flex_none().text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).child(dv_core::when::short(recent.at as i64)))
            .tip(crate::switcher::compared(recent))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(spec.clone(), None, false, true, window, cx)));
        div().h(px(ux(STEP))).flex().flex_col().justify_center().child(glass::capsule(el))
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
        let add = button("start-add").on_clear(false).debug_selector(|| "start-add".into()).child(Icon::new(IconName::Plus).size(px(SMALL_ICON))).child("Add repository…").on_click(add);
        ways.child(glass::capsule(open)).child(glass::capsule(add))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv_core::compare::Preset;

    fn one(repo: &str, branch: &str, preset: Preset, at: u64) -> Recent {
        let label = format!("{repo} › {branch}");
        Recent { repo: repo.into(), path: repo.into(), branch: None, label, preset, comparison: None, explicit: None, at }
    }

    fn at(recents: &[Recent], room: f32) -> Vec<Vec<u64>> {
        latest(recents, room).iter().map(|of| of.iter().map(|r| r.at).collect()).collect()
    }

    #[test]
    fn a_branch_is_there_once_as_it_was_reviewed_last() {
        let recents = [one("a", "x", Preset::Uncommitted, 4), one("a", "x", Preset::LocalBase, 3), one("b", "x", Preset::LocalBase, 2), one("a", "y", Preset::LocalBase, 1)];
        assert_eq!(at(&recents, 800.), [vec![4, 1], vec![2]]);
        assert_eq!(recents[2].named(), ("b", "x"));
    }

    #[test]
    fn the_latest_branches_are_shown_while_there_is_room() {
        let recents = ["a", "b", "a", "a", "a", "a", "a", "a"].iter().enumerate().map(|(i, repo)| one(repo, &i.to_string(), Preset::LocalBase, 9 - i as u64)).collect::<Vec<_>>();
        let (repo, branch, apart) = (ux(NAME_STEP) + ux(STEP), ux(STEP), ux(APART));
        assert_eq!(at(&recents, 0.), [[9]], "one is always there");
        assert_eq!(at(&recents, 2. * repo + apart - 1.), [[9]], "no older one instead of one without room");
        assert_eq!(at(&recents, 2. * repo + apart), [[9], [8]]);
        assert_eq!(at(&recents, 2. * repo + apart + branch), [vec![9, 7], vec![8]]);
        assert_eq!(at(&recents, 4000.), [vec![9, 7, 6, 5, 4], vec![8]]);
    }
}

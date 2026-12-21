//! Which revision a file's tab shows, the steps to those beside it, and the pop-up to choose another:
//! the ends of the comparison and its commits, newest first, or whatever is typed.

use crate::actions::*;
use crate::commits_view::short;
use crate::file_tab::{FileRef, Version};
use crate::glass;
use crate::popup;
use crate::ref_picker::{disk_icon, ref_arg, ref_icon};
use crate::review::{Review, ReviewEvent, app_icon};
use crate::revisions::{Kind, Placed, Timeline};
use crate::smooth::Smooth;
use crate::theme::*;
use crate::ui::{TipExt, button, heading, icon_button_if, measured};
use crate::vlist::Layout;
use dv_core::repo::{self, RefEntry};
use gpui::{
    Anchor, AnyElement, AppContext, ClickEvent, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, anchored, div, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::rc::Rc;

const WIDTH: f32 = 520.;
const VISIBLE_ROWS: usize = 12;
/// Of the chip, where it isn't as wide as the panel.
const CHIP_W: f32 = 340.;
/// Letters of a hash from which on it is looked for, as git takes it.
const LEAST_HASH: usize = 4;

/// A row of the pop-up.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// Of the revisions, by index.
    Listed(usize),
    Ref(usize),
    /// What is typed, tried as a revision.
    Rev(String),
}

/// What there is for `query`: the revisions with every word of it in their subject or name, or with
/// the start of their hash; the branches and tags of such a name; and itself as a revision, unless
/// it names one of those.
fn items(line: Option<&Timeline>, refs: &[RefEntry], query: &str) -> Vec<Item> {
    let query = query.trim();
    let lower = query.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let hit = |name: &str, sha: &str| {
        let name = name.to_lowercase();
        words.iter().all(|w| name.contains(w) || w.len() >= LEAST_HASH && sha.starts_with(w))
    };
    let says = |line: &Timeline, i: usize| match line.commit(i) {
        Some(c) => hit(&c.subject, &c.sha),
        None => hit(&format!("{} {}", end_name(line.order[i]).unwrap_or_default(), line.version(i).label), ""),
    };
    // Newest first, as in Commits.
    let mut out: Vec<Item> = line.into_iter().flat_map(|l| (0..l.order.len()).rev().filter(move |&i| says(l, i))).map(Item::Listed).collect();
    if words.is_empty() {
        return out;
    }
    let is_end = |r: &RefEntry| line.is_some_and(|l| l.is_end(&r.name, &r.commit));
    out.extend(refs.iter().enumerate().filter(|(_, r)| hit(&r.name, "") && !is_end(r)).map(|(i, _)| Item::Ref(i)));
    let named = refs.iter().any(|r| r.name == query)
        || query.len() >= LEAST_HASH && line.is_some_and(|l| (0..l.order.len()).any(|i| l.commit(i).is_some_and(|c| c.sha.starts_with(&lower))));
    if words.len() == 1 && !named {
        out.push(Item::Rev(query.to_owned()));
    }
    out
}

/// What an end of a comparison is.
fn end_name(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Base => Some("Base"),
        Kind::Target => Some("Target"),
        _ => None,
    }
}

pub struct RevisionPicker {
    pub input: Entity<InputState>,
    refs: Vec<RefEntry>,
    /// What the rows are of.
    line: Option<Rc<Timeline>>,
    items: Vec<Item>,
    selected: usize,
    pub scroll: ScrollHandle,
    pub wheel_input: Smooth,
    error: Option<SharedString>,
    /// Edits and confirmations so far: an answer is for the one it was asked at.
    edits: u64,
    _sub: Subscription,
}

impl RevisionPicker {
    fn layout(&self) -> Layout {
        Layout::new(std::iter::repeat_n(ux(popup::ROW_H), self.items.len()))
    }

    /// Selects row `at`, in the middle of the view if it is out of it.
    fn select(&mut self, at: usize) {
        self.selected = at.min(self.items.len().saturating_sub(1));
        let (row, layout) = (ux(popup::ROW_H), self.layout());
        let height = match f32::from(self.scroll.bounds().size.height) {
            0. => row * VISIBLE_ROWS as f32,
            h => h,
        };
        let (top, y) = (layout.top(self.selected.min(self.items.len())), f32::from(-self.scroll.offset().y));
        if top < y || top + row > y + height {
            self.scroll.set_offset(point(px(0.), px(-(top - (height - row) / 2.).clamp(0., (layout.total() - height).max(0.)))));
        }
    }
}

impl Review {
    /// ⌘L, or a click: opens the pop-up, or closes it.
    pub fn toggle_revisions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.revision_picker.is_some() {
            return self.close_revisions(window, cx);
        }
        self.close_overlays(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Commit, branch or tag"));
        let _sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                if let Some(p) = this.revision_picker.as_mut() {
                    p.edits += 1;
                }
                this.list_revisions(cx);
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let picker = RevisionPicker { input, refs: Vec::new(), line: None, items: Vec::new(), selected: 0, scroll: ScrollHandle::new(), wheel_input: Default::default(), error: None, edits: 0, _sub };
        self.revision_picker = Some(picker);
        self.list_revisions(cx);
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let refs = cx.background_executor().spawn(async move { repo::list_refs(&repo) }).await;
            this.update(cx, |this, cx| {
                let Some(p) = this.revision_picker.as_mut() else { return };
                p.refs = refs.unwrap_or_default();
                // The one picked out meanwhile stays: they come after it.
                let at = p.selected;
                this.list_revisions(cx);
                if let Some(p) = this.revision_picker.as_mut().filter(|p| at < p.items.len()) {
                    p.selected = at;
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn close_revisions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.revision_picker.take().is_some() {
            window.focus(&self.diff_focus, cx);
            cx.notify();
        }
    }

    /// Lists what there is for the text typed; without any, the revision shown is selected.
    fn list_revisions(&mut self, cx: &mut Context<Self>) {
        let placed = self.placed(cx);
        let Some(p) = self.revision_picker.as_mut() else { return };
        let query = p.input.read(cx).value().to_string();
        p.line = placed.as_ref().map(|p| p.line.clone());
        p.items = items(p.line.as_deref(), &p.refs, &query);
        p.error = None;
        let shown = placed.and_then(|p| p.on()).filter(|_| query.trim().is_empty());
        let at = {
            let row = |i: usize| p.items.iter().position(|it| *it == Item::Listed(i)).unwrap_or(0);
            match shown {
                Some(i) => row(i),
                None if query.trim().is_empty() => row(p.line.as_ref().map_or(0, |l| l.end())),
                None => 0,
            }
        };
        p.select(at);
        cx.notify();
    }

    /// Before the pop-up is drawn: the commits may have been read since, or others are there now.
    pub fn update_revisions(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.revision_picker else { return };
        let line = self.placed(cx).map(|p| p.line.clone());
        if p.line.as_ref().map(Rc::as_ptr) != line.as_ref().map(Rc::as_ptr) {
            self.list_revisions(cx);
        }
    }

    fn move_revision(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(p) = self.revision_picker.as_mut().filter(|p| !p.items.is_empty()) else { return };
        p.selected = (p.selected as isize + delta).rem_euclid(p.items.len() as isize) as usize;
        popup::reveal(&p.scroll, &p.layout(), p.selected, p.selected);
        cx.notify();
    }

    fn confirm_revision(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.revision_picker else { return };
        let Some(file) = self.file.clone() else { return };
        match p.items.get(ix.unwrap_or(p.selected)).cloned() {
            Some(Item::Listed(i)) => {
                let Some(placed) = self.placed(cx) else { return };
                self.pick_revision(placed.file(i), window, cx);
            }
            Some(Item::Ref(i)) => {
                let name = ref_arg(&p.refs, i);
                let version = Version::of(name.clone(), &name, false);
                self.pick_revision(FileRef { version, ..file }, window, cx);
            }
            Some(Item::Rev(rev)) => {
                let Some(p) = self.revision_picker.as_mut() else { return };
                p.edits += 1;
                let (repo, input, typed, edits) = (self.repo.clone(), p.input.clone(), rev.clone(), p.edits);
                cx.spawn_in(window, async move |this, cx| {
                    let found = cx.background_executor().spawn(async move { repo::resolve(&repo, &typed) }).await;
                    crate::pause("revision").await;
                    this.update_in(cx, |this, window, cx| match found {
                        // Closed meanwhile, opened for something else, typed on or confirmed again.
                        _ if this.revision_picker.as_ref().is_none_or(|p| p.input != input || p.edits != edits) => {}
                        Ok(Some(sha)) => {
                            // A hash is that of the whole commit.
                            let rev = if sha.starts_with(&rev.to_lowercase()) { sha } else { rev };
                            let version = Version::of(rev.clone(), &rev, false);
                            this.pick_revision(FileRef { version, ..file }, window, cx)
                        }
                        _ => {
                            if let Some(p) = this.revision_picker.as_mut() {
                                p.error = Some(format!("No commit named {rev}").into());
                            }
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            None => {}
        }
    }

    fn pick_revision(&mut self, file: FileRef, window: &mut Window, cx: &mut Context<Self>) {
        self.close_revisions(window, cx);
        if self.file.as_ref() != Some(&file) {
            cx.emit(ReviewEvent::Revision(file));
        }
    }

    /// ⌥↓ and ⌥↑: the version of the file before or after (`forward`) the one shown.
    pub fn step_revision(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(placed) = self.placed(cx) else { return };
        if let Some(i) = placed.steps[usize::from(forward)] {
            self.turn_to(placed.file(i), cx);
            if self.revision_picker.is_some() {
                self.list_revisions(cx);
            }
        }
    }

    // ---- drawing ------------------------------------------------------------------------

    /// What the revision shown is called: an end of the comparison, or a commit and its subject.
    fn revision_said(&self, file: &FileRef, placed: Option<&Placed>, cx: &Context<Self>) -> (Option<&'static str>, SharedString, Option<SharedString>) {
        let label = &file.version.label;
        let Some(placed) = placed else {
            let end = self.revisions.as_ref().and_then(|r| r.list.read(cx).end_of(&file.version));
            return (end.and_then(end_name), label.clone().into(), None);
        };
        let Some(i) = placed.on() else { return (None, label.clone().into(), None) };
        match placed.line.commit(i) {
            Some(c) => {
                let by_hash = file.version.rev.as_ref().is_some_and(|r| *r == c.sha || r.ends_with('^'));
                let name = if by_hash { short(&c.sha) } else { label };
                (None, name.to_owned().into(), Some(c.subject.clone().into()))
            }
            None => (end_name(placed.line.order[i]), placed.line.version(i).label.into(), None),
        }
    }

    /// The chip with the revision shown, and the steps to those beside it: in the head of the side
    /// panel (`in_panel`), or in that of the file's card.
    pub fn render_revision(&self, file: &FileRef, in_panel: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(r) = &self.revisions {
            r.list.update(cx, |r, cx| r.want(cx));
        }
        let placed = self.placed(cx);
        let (end, name, subject) = self.revision_said(file, placed.as_deref(), cx);
        let open = self.revision_picker.is_some();
        let says = |d: gpui::Div| d.min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SECONDARY));
        let chip = button("revision")
            .debug_selector(|| "revision".into())
            .relative()
            .min_w_0()
            .gap(px(7.))
            .pl(px(10.))
            .pr(px(8.))
            .when(in_panel, |d| d.flex_1())
            .when(!in_panel, |d| d.max_w(px(ux(CHIP_W))))
            .when(open, |d| d.bg(ca(GLASS_BUTTON_HOVER)).border_color(ca(HOVER_EDGE)))
            .children(end.map(heading))
            .child(says(div()).font_family(MONO_FONT).map(|d| if subject.is_some() { d.flex_none() } else { d.when(in_panel, |d| d.flex_1()) }).child(name))
            .children(subject.map(|s| says(div()).flex_1().text_color(c(FG_MUTED)).child(s)))
            .child(Icon::new(IconName::ChevronDown).size(px(12.)).flex_none().text_color(c(FG_MUTED)))
            .child(measured(&self.revision_chip, cx.entity_id()))
            .when(!open, |d| d.tip_keys("Revision", Some("⌘L")))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_revisions(window, cx)));
        let steps = placed.as_ref().map_or([None, None], |p| p.steps);
        let of_file = file.is_chosen();
        let step = |forward: bool, id: &'static str, icon: IconName, keys: &'static str, tip: &'static str| {
            let there = steps[usize::from(forward)].is_some();
            icon_button_if(id, Icon::new(icon), there)
                .debug_selector(move || id.into())
                .tip_keys(tip, Some(keys))
                .when(there, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.step_revision(forward, cx))))
        };
        // Up to the newer, as listed.
        let newer = step(true, "revision-newer", IconName::ChevronUp, "⌥↑", if of_file { "Newer version" } else { "Newer commit" });
        let older = step(false, "revision-older", IconName::ChevronDown, "⌥↓", if of_file { "Older version" } else { "Older commit" });
        [chip, newer, older].map(IntoElement::into_any_element).into()
    }

    /// The pop-up, under the chip.
    pub fn render_revisions(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (p, chip) = (self.revision_picker.as_ref()?, self.revision_chip.get()?);
        let placed = self.placed(cx);
        let shown = placed.as_ref().and_then(|p| p.on());
        let failed = self.revisions.as_ref().and_then(|r| r.list.read(cx).failed.clone());
        let status: Option<(SharedString, bool)> = match &p.error {
            Some(e) => Some((e.clone(), true)),
            None if !p.items.is_empty() => None,
            None if p.line.is_some() => Some(("No revision matches".into(), false)),
            None => Some(failed.map_or_else(|| ("Reading commits…".into(), false), |e| (e, true))),
        };
        let changed = |i: usize| placed.as_ref().and_then(|p| p.trail.as_ref()).is_some_and(|t| t.changed[i]);
        let of_file = self.file.as_ref().is_some_and(|f| f.is_chosen());
        let name = |text: String| div().flex_1().min_w_0().overflow_hidden().text_ellipsis().font_family(MONO_FONT).text_size(tx(SECONDARY)).child(text);
        let age = |time: i64| div().min_w(px(ux(30.))).flex_none().flex().justify_end().child(popup::aside(dv_core::when::short(time)));
        let row = |ix: usize, cx: &mut Context<Self>| {
            let el = popup::row(crate::diff_pane::eid("revision-item", ix), ix == p.selected).debug_selector(move || format!("revision-{ix}"));
            let el = match (&p.items[ix], &p.line) {
                (Item::Listed(i), Some(line)) => match line.commit(*i) {
                        Some(commit) => el
                            .child(popup::mark().items_center().map(|d| if of_file { d.child(dot(changed(*i))) } else { d.child(commit_icon()) }))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(commit.subject.clone()))
                            .when(shown == Some(*i), |d| d.child(popup::aside("current")))
                            .child(div().flex_none().font_family(MONO_FONT).text_size(tx(SMALL)).text_color(c(FG_DIM)).child(short(&commit.sha).to_owned()))
                            .child(age(commit.time)),
                        None => el
                            .child(popup::mark().child(end_icon(&line.version(*i), &p.refs)))
                            .child(name(line.version(*i).label))
                            .when(shown == Some(*i), |d| d.child(popup::aside("current")))
                            .children(end_name(line.order[*i]).map(popup::aside)),
                },
                (Item::Ref(i), _) => {
                    let r = &p.refs[*i];
                    el.child(popup::mark().child(ref_icon(r.kind))).child(name(ref_arg(&p.refs, *i))).child(age(r.time))
                }
                (Item::Rev(rev), _) => el.child(popup::mark()).child(name(format!("Use {rev}"))),
                (Item::Listed(_), None) => el,
            };
            el.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.confirm_revision(Some(ix), window, cx))).into_any_element()
        };
        let layout = p.layout();
        // What the window has room for, under the chip.
        let room = f32::from(window.viewport_size().height - chip.bottom()) - ux(42. + 34.) - 12. - 4. - STATUS_BAR_H;
        let most = ((room / ux(popup::ROW_H)) as usize).clamp(3, VISIBLE_ROWS);
        let height = ux(popup::ROW_H) * p.items.len().min(most) as f32;
        let rows = (!p.items.is_empty())
            .then(|| popup::rows("revision-list", (&layout, height), &p.scroll, |r: &mut Self| r.revision_picker.as_mut().map(|p| &mut p.wheel_input), cx, row));
        let foot = popup::foot(&[("⌥↑ ⌥↓", "Step")])
            .when(of_file, |d| d.child(div().flex_1()).child(div().flex().items_center().gap(px(6.)).child(dot(true)).child("Changed this file")));
        let width = ux(WIDTH).min(f32::from(window.viewport_size().width) - 16.);
        let menu = glass::popover(
            popup::frame("revisions", width)
                .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_revision(-1, cx)))
                .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_revision(1, cx)))
                .on_action(cx.listener(|this, _: &PaletteConfirm, window, cx| this.confirm_revision(None, window, cx)))
                .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_revisions(window, cx)))
                .child(popup::search(&p.input, false, None))
                .children(status.map(|(s, wrong)| popup::note(s).when(wrong, |d| d.text_color(c(FG_DEL)))))
                .children(rows)
                .child(foot),
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("revisions-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_revisions(window, cx))),
                )
                .child(anchored().anchor(Anchor::TopLeft).position(chip.bottom_left() + point(px(0.), px(4.))).snap_to_window_with_margin(px(8.)).child(menu))
                .into_any_element(),
        )
    }
}

/// Of a commit that changed the file, or of one that didn't.
fn dot(changed: bool) -> gpui::Div {
    div().size(px(8.)).flex_none().rounded_full().map(|d| if changed { d.bg(c(ICON_ACTIVE)) } else { d.border_1().border_color(c(FG_DIM)) })
}

fn commit_icon() -> Icon {
    app_icon("git-commit-horizontal").size(px(14.)).flex_none().text_color(c(FG_DIM))
}

/// Of an end of the comparison, which may be a branch, a tag or a commit.
fn end_icon(version: &Version, refs: &[RefEntry]) -> Icon {
    match &version.rev {
        None => disk_icon(),
        Some(_) => refs.iter().find(|r| r.name == version.label).map_or_else(commit_icon, |r| ref_icon(r.kind)),
    }
}

#[cfg(test)]
impl Review {
    /// The rows of the pop-up, the selected one after `>`: `●` before a commit that changed the file.
    pub fn listed_revisions(&self, cx: &gpui::App) -> Vec<String> {
        let (Some(p), placed) = (&self.revision_picker, self.placed(cx)) else { return Vec::new() };
        let says = |item: &Item| match (item, &p.line) {
            (Item::Listed(i), Some(line)) => match line.commit(*i) {
                Some(c) if placed.as_ref().and_then(|p| p.trail.as_ref()).is_some_and(|t| t.changed[*i]) => format!("● {}", c.subject),
                Some(c) => c.subject.clone(),
                None => [end_name(line.order[*i]).unwrap_or_default(), &line.version(*i).label].join(" ").trim().to_owned(),
            },
            (Item::Ref(i), _) => ref_arg(&p.refs, *i),
            (Item::Rev(rev), _) => format!("Use {rev}"),
            _ => String::new(),
        };
        p.items.iter().enumerate().map(|(i, item)| if i == p.selected { format!("> {}", says(item)) } else { says(item) }).collect()
    }

    /// What the chip says.
    pub fn revision_chip_says(&self, cx: &mut Context<Self>) -> String {
        let file = self.file.clone().unwrap();
        let placed = self.placed(cx);
        let (end, name, subject) = self.revision_said(&file, placed.as_deref(), cx);
        [end.map(str::to_owned), Some(name.to_string()), subject.map(|s| s.to_string())].into_iter().flatten().collect::<Vec<_>>().join(" ")
    }
}

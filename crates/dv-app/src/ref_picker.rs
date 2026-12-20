//! Picking the base or the target from the repository's branches and tags, or any revision
//! typed in. A picked ref makes the comparison Custom (explicit refs).

use crate::actions::*;
use crate::review::{Review, ReviewEvent, app_icon};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::repo::{self, RefEntry, RefKind};
use dv_core::{DiffSpec, Target};
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, point, prelude::FluentBuilder,
    px,
};
use gpui_component::input::{Input, InputEvent, InputState};

/// Which side of the comparison is being picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickSide {
    Base,
    Target,
}

/// A row of the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    WorkingTree,
    Ref(usize),
    /// The query itself, tried as a revision (a sha, `HEAD~3`…).
    Rev(String),
}

/// What the picker lists for `query`: the refs whose name contains every word of it
/// (ignoring case), newest first; the working tree first when picking a target; and the
/// query as a revision to try when it names no ref exactly.
/// How to name `refs[i]` to git: its short name, or its full one when another ref has the
/// same short name (git would pick by its own precedence, tags before branches).
pub fn ref_arg(refs: &[RefEntry], i: usize) -> String {
    let r = &refs[i];
    if refs.iter().filter(|o| o.name == r.name).count() < 2 {
        return r.name.clone();
    }
    let prefix = match r.kind {
        RefKind::Local => "refs/heads/",
        RefKind::Remote => "refs/remotes/",
        RefKind::Tag => "refs/tags/",
    };
    format!("{prefix}{}", r.name)
}

pub fn items(refs: &[RefEntry], query: &str, target: bool) -> Vec<Item> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let hit = |s: &str| {
        let s = s.to_lowercase();
        words.iter().all(|w| s.contains(w))
    };
    let mut out = Vec::new();
    if target && hit("working tree") {
        out.push(Item::WorkingTree);
    }
    out.extend(refs.iter().enumerate().filter(|(_, r)| hit(&r.name)).map(|(i, _)| Item::Ref(i)));
    let exact = refs.iter().any(|r| r.name == query.trim());
    if !q.is_empty() && !exact && !query.trim().contains(char::is_whitespace) {
        out.push(Item::Rev(query.trim().to_owned()));
    }
    out
}

const ROW_H: f32 = 30.;
const VISIBLE_ROWS: usize = 10;

pub struct RefPicker {
    pub side: PickSide,
    /// Whether the working tree is one of the targets: the branch's own, if it is checked out.
    on_disk: bool,
    pub input: Entity<InputState>,
    /// `None` while the refs are read.
    pub refs: Option<Vec<RefEntry>>,
    pub items: Vec<Item>,
    pub selected: usize,
    pub scroll: ScrollHandle,
    pub wheel_input: crate::smooth::Smooth,
    pub error: Option<String>,
    _sub: Subscription,
}

impl Review {
    pub fn open_ref_picker(&mut self, side: PickSide, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_open = false;
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Branch, tag or commit"));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let q = input.read(cx).value().to_string();
                if let Some(p) = this.ref_picker.as_mut() {
                    p.refilter(&q);
                    p.error = None;
                }
                cx.notify();
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.ref_picker = Some(RefPicker {
            side,
            on_disk: self.subject.as_ref().is_some_and(|s| s.checked_out),
            input,
            refs: None,
            items: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            wheel_input: Default::default(),
            error: None,
            _sub: sub,
        });
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let refs = cx.background_executor().spawn(async move { repo::list_refs(&repo) }).await;
            this.update(cx, |this, cx| {
                let Some(p) = this.ref_picker.as_mut() else { return };
                match refs {
                    Ok(r) => p.refs = Some(r),
                    Err(e) => {
                        p.refs = Some(Vec::new());
                        p.error = Some(e.to_string());
                    }
                }
                let q = p.input.read(cx).value().to_string();
                p.refilter(&q);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Types `text` into the open picker (development scripts).
    #[cfg(feature = "dev-tools")]
    pub fn set_picker_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.ref_picker.as_mut() else { return };
        p.input.update(cx, |s, cx| s.set_value(text, window, cx));
        p.refilter(text);
        cx.notify();
    }

    /// A chip's click: opens its side's picker, or closes it when it is the one open.
    pub fn toggle_ref_picker(&mut self, side: PickSide, window: &mut Window, cx: &mut Context<Self>) {
        if self.ref_picker.as_ref().is_some_and(|p| p.side == side) {
            self.close_ref_picker(window, cx);
        } else {
            self.open_ref_picker(side, window, cx);
        }
    }

    pub fn close_ref_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ref_picker.take().is_some() {
            window.focus(&self.diff_focus, cx);
            cx.notify();
        }
    }

    fn move_picker(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(p) = self.ref_picker.as_mut() else { return };
        let n = p.items.len();
        if n == 0 {
            return;
        }
        p.selected = (p.selected as isize + delta).rem_euclid(n as isize) as usize;
        // Keep it in view.
        let top = p.selected as f32 * ux(ROW_H);
        let y = f32::from(-p.scroll.offset().y);
        let h = f32::from(p.scroll.bounds().size.height).max(ux(ROW_H));
        if top < y {
            p.scroll.set_offset(point(px(0.), px(-top)));
        } else if top + ux(ROW_H) > y + h {
            p.scroll.set_offset(point(px(0.), px(-(top + ux(ROW_H) - h))));
        }
        cx.notify();
    }

    pub(crate) fn confirm_picker(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.ref_picker.as_ref() else { return };
        let Some(item) = p.items.get(ix.unwrap_or(p.selected)).cloned() else { return };
        let side = p.side;
        match item {
            Item::WorkingTree => self.pick_side(side, None, window, cx),
            Item::Ref(i) => {
                let name = p.refs.as_ref().map(|r| ref_arg(r, i)).unwrap_or_default();
                self.pick_side(side, Some(name), window, cx);
            }
            Item::Rev(rev) => {
                // Only a revision git knows: check before loading anything.
                let (repo, input) = (self.repo.clone(), p.input.clone());
                cx.spawn_in(window, async move |this, cx| {
                    let check = rev.clone();
                    let found = cx.background_executor().spawn(async move { repo::resolve(&repo, &check) }).await;
                    crate::pause("revision").await;
                    this.update_in(cx, |this, window, cx| match found {
                        // Closed meanwhile, or opened for something else.
                        _ if this.ref_picker.as_ref().is_none_or(|p| p.input != input) => {}
                        Ok(Some(_)) => this.pick_side(side, Some(rev), window, cx),
                        _ => {
                            if let Some(p) = this.ref_picker.as_mut() {
                                p.error = Some(format!("No commit named {rev}"));
                            }
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    /// Compares against `rev` on `side` (the working tree when `None`), keeping the other
    /// side and the mode.
    fn pick_side(&mut self, side: PickSide, rev: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // A branch there is nothing to compare with yet: against itself, until a base is picked.
        let itself = || self.subject.as_ref().map(|s| DiffSpec::merge_base(&s.revs.branch, &s.revs.branch));
        let Some(cur) = self.spec().or_else(itself) else { return };
        let spec = match (side, rev) {
            (PickSide::Base, Some(r)) => DiffSpec { base: r, ..cur },
            (PickSide::Base, None) => return,
            (PickSide::Target, r) => DiffSpec { target: r.map_or(Target::WorkingTree, Target::Rev), ..cur },
        };
        self.close_ref_picker(window, cx);
        self.set_explicit(spec, cx);
    }

    /// Compares exactly `spec` (the Custom state).
    pub fn set_explicit(&mut self, spec: DiffSpec, cx: &mut Context<Self>) {
        if self.explicit.as_ref() != Some(&spec) {
            self.explicit = Some(spec);
            self.reload(cx);
            cx.emit(ReviewEvent::ComparisonChanged);
        }
        cx.notify();
    }

    /// The picker, to be placed under the chip of its side.
    pub fn render_ref_picker(&self, side: PickSide, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.ref_picker.as_ref().filter(|p| p.side == side)?;
        let row_h = ux(ROW_H);
        let layout = Layout::new(std::iter::repeat_n(row_h, p.items.len()));
        let list_h = (p.items.len().clamp(1, VISIBLE_ROWS) as f32) * row_h;
        let y = crate::vlist::scroll_top(f32::from(p.scroll.offset().y), layout.total(), list_h);
        let refs = p.refs.as_deref().unwrap_or_default();
        let rows: Vec<AnyElement> = layout
            .visible(y, list_h, 4)
            .map(|ix| {
                let (icon, label, note): (&str, String, String) = match &p.items[ix] {
                    Item::WorkingTree => ("file-diff", "Working tree".into(), "uncommitted".into()),
                    Item::Ref(i) => {
                        let r = &refs[*i];
                        let icon = match r.kind {
                            RefKind::Local => "git-branch",
                            RefKind::Remote => "cloud",
                            RefKind::Tag => "tag",
                        };
                        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(r.time.max(0) as u64);
                        (icon, r.name.clone(), crate::compare_bar::ago(t))
                    }
                    Item::Rev(rev) => ("git-commit-horizontal", format!("Use {rev}"), "revision".into()),
                };
                let on = ix == p.selected;
                div()
                    .id(crate::diff_pane::eid("ref-item", ix))
                    .absolute()
                    .top(px(layout.top(ix)))
                    .left_0()
                    .right_0()
                    .h(px(row_h))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(10.))
                    .glass_row(on)
                    .when(!on, |d| d.hover(|s| s.bg(ca(HOVER_SOFT))))
                    .cursor_pointer()
                    .child(app_icon(icon).size(px(14.)).text_color(c(FG_DIM)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .font_family(MONO_FONT)
                            .text_size(tx(12.))
                            .text_color(c(FG))
                            .child(label),
                    )
                    .child(div().flex_none().text_size(tx(11.)).text_color(c(FG_DIM)).child(note))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.confirm_picker(Some(ix), window, cx)))
                    .into_any_element()
            })
            .collect();
        let status: Option<SharedString> = if let Some(e) = &p.error {
            Some(e.clone().into())
        } else if p.refs.is_none() {
            Some("Reading refs…".into())
        } else if p.items.is_empty() {
            Some("No ref matches".into())
        } else {
            None
        };
        Some(
            glass::popover(div()
                .id("ref-picker")
                .occlude()
                .absolute()
                .top(px(36.))
                .left_0()
                .w(px(ux(400.)))
                .flex()
                .flex_col()
                .overflow_hidden()
                .key_context(PALETTE)
                .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_picker(-1, cx)))
                .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_picker(1, cx)))
                .on_action(cx.listener(|this, _: &PaletteConfirm, window, cx| this.confirm_picker(None, window, cx)))
                .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_ref_picker(window, cx)))
                .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_ref_picker(window, cx)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .h(px(ux(38.)))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .border_b_1()
                        .border_color(ca(HAIRLINE))
                        .child(
                            div()
                                .flex_none()
                                .text_size(tx(10.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(c(FG_DIM))
                                .child(if side == PickSide::Base { "BASE" } else { "TARGET" }),
                        )
                        .child(div().flex_1().child(Input::new(&p.input).appearance(false).text_size(tx(12.5)))),
                )
                .when_some(status, |d, s| {
                    d.child(
                        div()
                            .px(px(12.))
                            .py(px(8.))
                            .text_size(tx(12.))
                            .text_color(c(if p.error.is_some() { FG_DEL } else { FG_FAINT }))
                            .child(s),
                    )
                })
                .when(!p.items.is_empty(), |d| {
                    d.child(
                        div()
                            .relative()
                            .h(px(list_h + 8.))
                            .child(
                                div()
                                    .id("ref-list")
                                    .size_full()
                                    .p(px(4.))
                                    .overflow_y_scroll()
                                    .track_scroll(&p.scroll)
                                    .child(
                                        crate::smooth::content(div(), cx, |r| r.ref_picker.as_mut().map(|p| &mut p.wheel_input))
                                            .relative()
                                            .w_full()
                                            .h(px(layout.total()))
                                            .children(rows),
                                    ),
                            )
                            .child(crate::ui::scrollbar("ref-scrollbar", &p.scroll)),
                    )
                })).into_any_element(),
        )
    }
}

impl RefPicker {
    fn refilter(&mut self, query: &str) {
        let refs = self.refs.as_deref().unwrap_or_default();
        self.items = items(refs, query, self.side == PickSide::Target && self.on_disk);
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(name: &str, kind: RefKind) -> RefEntry {
        RefEntry { name: name.into(), kind, time: 0 }
    }

    #[test]
    fn a_name_two_refs_share_is_spelled_out() {
        let refs = [
            r("release", RefKind::Local),
            r("release", RefKind::Tag),
            r("main", RefKind::Local),
            r("origin/main", RefKind::Remote),
            r("origin/main", RefKind::Local),
        ];
        assert_eq!(ref_arg(&refs, 0), "refs/heads/release");
        assert_eq!(ref_arg(&refs, 1), "refs/tags/release");
        assert_eq!(ref_arg(&refs, 2), "main");
        assert_eq!(ref_arg(&refs, 3), "refs/remotes/origin/main");
        assert_eq!(ref_arg(&refs, 4), "refs/heads/origin/main");
    }

    #[test]
    fn filtering_matches_every_word_and_offers_the_query_as_a_revision() {
        let refs = [r("feature/login", RefKind::Local), r("origin/feature/login", RefKind::Remote), r("main", RefKind::Local), r("v1.0.0", RefKind::Tag)];
        assert_eq!(items(&refs, "", false), vec![Item::Ref(0), Item::Ref(1), Item::Ref(2), Item::Ref(3)]);
        assert_eq!(items(&refs, "", true)[0], Item::WorkingTree, "targets can be the working tree");
        assert_eq!(items(&refs, "LOGIN", false), vec![Item::Ref(0), Item::Ref(1), Item::Rev("LOGIN".into())]);
        assert_eq!(items(&refs, "origin login", false), vec![Item::Ref(1)], "every word; spaces make no revision");
        assert_eq!(items(&refs, "main", false), vec![Item::Ref(2)], "an exact name needs no revision row");
        assert_eq!(items(&refs, "a1b2c3d", false), vec![Item::Rev("a1b2c3d".into())]);
        assert_eq!(items(&refs, "work", true), vec![Item::WorkingTree, Item::Rev("work".into())]);
    }
}

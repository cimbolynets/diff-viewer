//! Picking the base or the target from the repository's branches and tags, or any revision
//! typed in. A picked ref makes the comparison Custom (explicit refs).

use crate::actions::*;
use crate::review::{Review, ReviewEvent, app_icon};
use crate::glass;
use crate::popup;
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::repo::{self, RefEntry, RefKind};
use dv_core::{DiffSpec, Target};
use gpui::{
    Anchor, AnyElement, AppContext, ClickEvent, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, point, prelude::FluentBuilder,
    px,
};
use gpui_component::input::{InputEvent, InputState};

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

/// Of a branch or a tag.
pub fn ref_icon(kind: RefKind) -> gpui_component::Icon {
    let name = if kind == RefKind::Tag { "tag" } else { "git-branch" };
    app_icon(name).size(px(14.)).flex_none().text_color(c(BRANCH_ICON))
}

/// Of the files on disk.
pub fn disk_icon() -> gpui_component::Icon {
    app_icon("folder-git-2").size(px(14.)).flex_none().text_color(c(WORKTREE_ICON))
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
    /// Edits and confirmations so far: an answer is for the one it was asked at.
    edits: u64,
    /// The one whose answer is still to come.
    asked: Option<u64>,
    _sub: Subscription,
}

impl Review {
    pub fn open_ref_picker(&mut self, side: PickSide, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(cx);
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if side == PickSide::Base { "Base: branch, tag or commit" } else { "Target: branch, tag or commit" })
        });
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let q = input.read(cx).value().to_string();
                if let Some(p) = this.ref_picker.as_mut() {
                    p.refilter(&q);
                    p.error = None;
                    p.edits += 1;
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
            edits: 0,
            asked: None,
            _sub: sub,
        });
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let refs = cx.background_executor().spawn(async move { repo::list_refs(&repo) }).await;
            crate::pause("refs").await;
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
        p.edits += 1;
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
        popup::reveal(&p.scroll, &p.layout(), p.selected, p.selected);
        cx.notify();
    }

    pub(crate) fn confirm_picker(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.ref_picker.as_ref() else { return };
        let Some(item) = p.items.get(ix.unwrap_or(p.selected)).cloned() else { return };
        let side = p.side;
        match item {
            Item::WorkingTree => {
                // Checked out elsewhere since it was offered.
                self.follow_checkout(cx);
                if self.ref_picker.as_ref().is_some_and(|p| p.on_disk) {
                    self.pick_side(side, None, window, cx);
                }
            }
            Item::Ref(i) => {
                let name = p.refs.as_ref().map(|r| ref_arg(r, i)).unwrap_or_default();
                self.pick_side(side, Some(name), window, cx);
            }
            Item::Rev(rev) => {
                // Only a revision git knows: check before loading anything.
                let Some(p) = self.ref_picker.as_mut() else { return };
                p.edits += 1;
                p.asked = Some(p.edits);
                let (repo, input, edits) = (self.repo.clone(), p.input.clone(), p.edits);
                cx.spawn_in(window, async move |this, cx| {
                    let check = rev.clone();
                    let found = cx.background_executor().spawn(async move { repo::resolve(&repo, &check) }).await;
                    crate::pause("revision").await;
                    this.update_in(cx, |this, window, cx| match found {
                        // Closed meanwhile, opened for something else, typed on or confirmed again.
                        _ if this.ref_picker.as_ref().is_none_or(|p| p.input != input || p.edits != edits) => {}
                        Ok(Some(_)) => this.pick_side(side, Some(rev), window, cx),
                        _ => {
                            if let Some(p) = this.ref_picker.as_mut() {
                                p.asked = None;
                                p.error = Some(format!("No commit named {rev}"));
                            }
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
                cx.notify();
            }
        }
    }

    /// The working tree is on offer while the branch is checked out, as it is now.
    pub(crate) fn follow_checkout(&mut self, cx: &mut Context<Self>) {
        let on_disk = self.subject.as_ref().is_some_and(|s| s.checked_out);
        let Some(p) = self.ref_picker.as_mut().filter(|p| p.on_disk != on_disk) else { return };
        p.on_disk = on_disk;
        let query = p.input.read(cx).value().trim().to_owned();
        p.refilter(&query);
        cx.notify();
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

    /// Compares exactly `spec` (the Custom state), as picked: what was asked for before goes, as
    /// with [`Review::set_comparison`].
    pub fn set_explicit(&mut self, spec: DiffSpec, cx: &mut Context<Self>) {
        (self.pending_target, self.pending_default, self.initial) = (None, false, None);
        self.give_up_look();
        if self.explicit.as_ref() != Some(&spec) {
            self.explicit = Some(spec);
            self.reload(cx);
            cx.emit(ReviewEvent::ComparisonChanged);
        }
        cx.notify();
    }

    /// Compares `spec`, whole, on the way from what is compared now: with the same branch's comments,
    /// though its refs don't say whose they are.
    pub(crate) fn compare_from_here(&mut self, spec: DiffSpec, cx: &mut Context<Self>) {
        if let Some(branch) = self.branch_compared() {
            self.keep_comments_of(&spec, branch);
        }
        self.set_explicit(spec, cx);
        self.select(crate::commits_view::Selection::All, cx);
    }

    /// Where the button that picks `side` was drawn last.
    pub(crate) fn ref_chip(&self, side: PickSide) -> &crate::ui::Bounds {
        &self.ref_chips[side as usize]
    }

    /// The picker, under its side's button.
    pub fn render_ref_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.ref_picker.as_ref()?;
        let at = self.ref_chip(p.side).get()?;
        let status: Option<SharedString> = if let Some(e) = &p.error {
            Some(e.clone().into())
        } else if p.refs.is_none() {
            None
        } else if p.items.is_empty() {
            Some("No ref matches".into())
        } else {
            None
        };
        let refs = p.refs.as_deref().unwrap_or_default();
        let row = |ix: usize, cx: &mut Context<Self>| {
            let (label, icon, time) = match &p.items[ix] {
                Item::WorkingTree => ("Working tree".to_owned(), Some(disk_icon()), None),
                Item::Ref(i) => (ref_arg(refs, *i), Some(ref_icon(refs[*i].kind)), Some(dv_core::when::short(refs[*i].time))),
                Item::Rev(rev) => (format!("Use {rev}"), None, None),
            };
            popup::row(crate::diff_pane::eid("ref-item", ix), ix == p.selected)
                .child(popup::mark().children(icon))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().font_family(mono_font()).text_size(tx(SECONDARY)).child(label))
                .children(time.map(popup::aside))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.confirm_picker(Some(ix), window, cx)))
                .into_any_element()
        };
        let layout = p.layout();
        let height = ux(popup::ROW_H) * p.items.len().min(VISIBLE_ROWS) as f32;
        let rows = (!p.items.is_empty())
            .then(|| popup::rows("ref-list", (&layout, height), &p.scroll, |r: &mut Self| r.ref_picker.as_mut().map(|p| &mut p.wheel_input), cx, row));
        let picker =
            glass::popover(popup::frame("ref-picker", ux(400.))
                .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_picker(-1, cx)))
                .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_picker(1, cx)))
                .on_action(cx.listener(|this, _: &PaletteConfirm, window, cx| this.confirm_picker(None, window, cx)))
                .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_ref_picker(window, cx)))
                .child(popup::search(&p.input, false, (p.asked == Some(p.edits)).then(|| popup::busy("revision-asked", "Looking up…"))))
                .when(p.refs.is_none() && p.error.is_none(), |d| d.child(popup::busy_note("refs-loading", "Loading refs…")))
                .when_some(status, |d, s| d.child(popup::note(s).when(p.error.is_some(), |d| d.text_color(c(FG_DEL)))))
                .children(rows));
        let side = p.side;
        let backdrop = crate::ui::backdrop("ref-picker-backdrop", cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
            // On the other side's button: on to that one.
            let other = if side == PickSide::Base { PickSide::Target } else { PickSide::Base };
            match this.ref_chip(other).get().is_some_and(|b| b.contains(&ev.position)) {
                true => {
                    this.open_ref_picker(other, window, cx);
                    // Its field keeps the keys.
                    window.prevent_default();
                }
                false => this.close_ref_picker(window, cx),
            }
        }));
        Some(crate::ui::under(at, Anchor::TopLeft, backdrop, picker))
    }
}

impl RefPicker {
    fn layout(&self) -> Layout {
        Layout::new(std::iter::repeat_n(ux(popup::ROW_H), self.items.len()))
    }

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
        RefEntry { name: name.into(), kind, time: 0, commit: String::new() }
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

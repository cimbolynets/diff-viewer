//! Which of the changed files are shown: what is typed for this tab, and the kinds hidden
//! everywhere (a setting). The others are left out of the diff, the tree, search,
//! navigation and the commits' file lists. The menu under the funnel chooses them.

use crate::file_mark::Kind;
use crate::glass::{self, Glass};
use crate::review::{Review, app_icon};
use crate::theme::*;
use crate::ui::TipExt;
use dv_core::DiffDocument;
use dv_core::filter::PathFilter;
use dv_core::model::FileDiff;
use dv_core::tree::FileTree;
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, Entity, Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, anchored, canvas, div, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::collections::HashSet;

/// Which files a tab shows.
#[derive(Clone, Debug, Default)]
pub struct FileFilter {
    /// As typed.
    pub text: String,
    paths: PathFilter,
    hidden: Vec<Kind>,
    /// Files of hidden kinds shown all the same, as they were asked for.
    asked_for: HashSet<String>,
}

impl FileFilter {
    /// Leaves out only files of the kinds in `hidden`.
    pub fn hiding(hidden: &[Kind]) -> FileFilter {
        FileFilter { hidden: hidden.to_vec(), ..FileFilter::default() }
    }

    pub fn shows(&self, file: &FileDiff) -> bool {
        self.paths.matches(file) && (!self.hides_kind_of(file.path()) || self.asked_for.contains(file.path()))
    }

    fn hides_kind_of(&self, path: &str) -> bool {
        !self.hidden.is_empty() && self.hidden.contains(&Kind::to_filter(path))
    }
}

/// Which of `doc`'s files `filter` shows; applies it to `doc`.
pub fn apply(filter: &FileFilter, doc: &mut DiffDocument) -> Vec<bool> {
    let keep: Vec<bool> = doc.diff.files.iter().map(|f| filter.shows(f)).collect();
    // Rebuilding the rows costs milliseconds on a big diff: skip it when nothing changes.
    if (0..keep.len()).any(|f| keep[f] != doc.is_shown(f)) {
        doc.set_shown(|f| keep[f]);
    }
    keep
}

impl Review {
    /// Whether the side panel lists search results.
    pub fn showing_results(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn on_filter_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                self.set_filter_text(text, cx);
            }
            InputEvent::PressEnter { .. } => self.close_filter(window, cx),
            _ => {}
        }
    }

    fn set_filter_text(&mut self, text: String, cx: &mut Context<Self>) {
        let paths = PathFilter::parse(&text);
        self.filter.text = text;
        if paths != self.filter.paths {
            self.filter.paths = paths;
            self.filter_changed(cx);
        }
        cx.notify();
    }

    /// The kinds hidden are now `hidden`. Files asked for stay as long as theirs is.
    pub fn hide_kinds(&mut self, hidden: &[Kind], cx: &mut Context<Self>) {
        // A file opened in its own tab is shown, whatever it is.
        if self.file.is_some() || self.filter.hidden == hidden {
            return;
        }
        let before = std::mem::replace(&mut self.filter.hidden, hidden.to_vec());
        self.filter.asked_for.retain(|path| {
            let kind = Kind::to_filter(path);
            before.contains(&kind) && hidden.contains(&kind)
        });
        self.filter_changed(cx);
    }

    /// Shows `files` if they are hidden. What was typed goes; the kinds hidden stay so, but
    /// for these files.
    pub fn show_hidden(&mut self, files: &[usize], cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        let hidden: Vec<&FileDiff> = files.iter().map(|&f| &doc.diff.files[f]).filter(|f| !self.filter.shows(f)).collect();
        if hidden.is_empty() {
            return;
        }
        if hidden.iter().any(|f| !self.filter.paths.matches(f)) {
            self.filter.text.clear();
            self.filter.paths = PathFilter::default();
            self.filter_input_stale = true;
        }
        let asked_for: Vec<String> = hidden.iter().map(|f| f.path()).filter(|p| self.filter.hides_kind_of(p)).map(str::to_owned).collect();
        self.filter.asked_for.extend(asked_for);
        self.filter_changed(cx);
    }

    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        self.apply_filter();
        self.rerun_commit_search(cx);
        cx.notify();
    }

    /// Re-applies the filter to the shown document: rows, tree and search. What is being
    /// read stays where it is; if its file is now hidden, the next one is shown.
    fn apply_filter(&mut self) {
        self.settle_scroll();
        let current = self.current_file();
        let y = self.scroll_y();
        let Some(doc) = self.doc.as_mut() else { return };
        let into = current.map(|f| y - self.layout.top(doc.file_rows[f] as usize));
        let before = doc.order.clone();
        let keep = apply(&self.filter, doc);
        let tree = FileTree::build_with(&doc.diff, |f| keep[f]);
        self.tree_rows = tree.rows(&doc.diff, &self.collapsed_dirs);
        self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
        self.tree = Some(tree);
        let next = current.and_then(|f| {
            let at = before.iter().position(|&o| o as usize == f)?;
            let shown = |&&o: &&u32| doc.is_shown(o as usize);
            before[at..].iter().find(shown).or_else(|| before[..at].iter().rev().find(shown)).map(|&o| o as usize)
        });
        if !doc.is_shown(self.view_file) {
            self.view_file = next.or_else(|| doc.order.first().map(|&f| f as usize)).unwrap_or(0);
        }
        let place = next.map(|f| (doc.file_rows[f] as usize, if next == current { into.unwrap_or(0.) } else { 0. }));
        self.rows_changed();
        // The shown commit lists its files: the filter's.
        self.commit_rows_changed();
        self.side_scroll.set_offset(point(px(0.), px(0.)));
        self.set_scroll_y(place.map_or(0., |(row, into)| self.layout.top(row) + into));
        self.rerun_search();
        self.find_more();
    }

    // ---- the fields ---------------------------------------------------------------------

    /// Opens the side panel on the files or the commits.
    fn show_files_panel(&mut self, cx: &mut Context<Self>) {
        // The comments' tab has neither field.
        if self.panel == crate::commits_view::Panel::Comments {
            self.set_panel(crate::commits_view::Panel::Files, cx);
        }
        crate::ui::set_panels(cx, |p| p.side_open = true);
        cx.notify();
    }

    /// ⇧⌘F: searching every file (the ⌘F bar closes), for the selected text if there is some.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Pressed again while typing, what is typed stays.
        let typing = self.search_input.focus_handle(cx).is_focused(window);
        self.close_overlays(cx);
        self.close_find(window, cx);
        self.show_files_panel(cx);
        if !typing {
            self.search_selected(window, cx);
        }
        focus_whole(&self.search_input.clone(), window, cx);
    }

    /// Opens the menu under the funnel.
    pub fn open_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(cx);
        self.show_files_panel(cx);
        (self.filter_open, self.compare_open) = (true, false);
        focus_whole(&self.filter_input.clone(), window, cx);
    }

    pub fn close_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.filter_open) {
            window.focus(&self.diff_focus, cx);
            cx.notify();
        }
    }

    fn clear_filter_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.set_filter_text(String::new(), cx);
    }

    /// Sets the filter's text (development scripts).
    #[cfg(feature = "dev-tools")]
    pub fn set_filter_for_script(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_input.update(cx, |s, cx| s.set_value(text, window, cx));
        self.set_filter_text(text.to_owned(), cx);
    }

    // ---- drawing ------------------------------------------------------------------------

    /// How many files are shown, with the funnel: lit when that isn't all of them.
    pub(crate) fn render_totals(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let doc = self.doc.as_ref()?;
        let (shown, all) = (doc.order.len(), doc.diff.files.len());
        let (adds, dels) = if shown == all {
            (doc.diff.additions(), doc.diff.deletions())
        } else {
            doc.order.iter().map(|&f| &doc.diff.files[f as usize]).fold((0, 0), |(a, d), f| (a + f.additions as u64, d + f.deletions as u64))
        };
        let n = |v: usize| dv_core::doc::fmt_thousands(v as u64);
        let on = shown != all || !self.filter.text.is_empty();
        let (button, review) = (self.filter_button.clone(), cx.entity_id());
        let funnel = div()
            .id("filter-files")
            .debug_selector(|| "filter-files".into())
            .relative()
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(ca(if on {
                ACTIVE_SCOPE
            } else if self.filter_open {
                HOVER_STRONG
            } else {
                CLEAR
            }))
            .text_color(c(if on { ICON_ACTIVE } else { FG_DIM }))
            .cursor_pointer()
            .hover(|s| s.bg(ca(HOVER_STRONG)))
            .child(app_icon("funnel").size(px(14.)))
            .child(
                canvas(
                    move |b, _, cx| {
                        // The menu, drawn before this, belongs there.
                        if button.replace(Some(b)) != Some(b) {
                            cx.defer(move |cx| cx.notify(review));
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .when(!self.filter_open, |d| d.tip("Filter files"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_filter(window, cx)));
        let row = div()
            .h(px(ux(28.)))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(16.))
            .pr(px(10.))
            .mb(px(6.))
            .text_size(tx(12.))
            .text_color(c(FG_FAINT))
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(n(shown)))
                    .when(shown != all, |d| d.child(format!("of {}", n(all))))
                    .child(if all == 1 { "file" } else { "files" }),
            )
            .child(crate::diff_pane::counts(adds, dels, 11.5))
            .child(div().flex_1())
            .child(funnel);
        Some(row.into_any_element())
    }

    /// The menu under the funnel, over all else.
    pub(crate) fn render_filter_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panels = crate::ui::panels(cx);
        if !self.filter_open || !panels.side_open || self.panel == crate::commits_view::Panel::Comments {
            return None;
        }
        let (doc, button) = (self.doc.as_ref()?, self.filter_button.get()?);
        let focused = self.filter_input.read(cx).focus_handle(cx).is_focused(window);
        let field = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(30.))
            .mb(px(6.))
            .pl(px(10.))
            .pr(px(4.))
            .glass_field(focused)
            .child(div().flex_1().min_w_0().child(Input::new(&self.filter_input).appearance(false).font_family(MONO_FONT).text_size(tx(12.))))
            .when(!self.filter.text.is_empty(), |d| {
                d.child(
                    div()
                        .id("clear-filter")
                        .debug_selector(|| "clear-filter".into())
                        .size(px(22.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_color(c(FG_DIM))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER_STRONG)))
                        .child(Icon::new(IconName::Close).size(px(12.)))
                        .tip("Clear")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_filter_text(window, cx))),
                )
            });
        // The kinds in this diff, and those hidden: they can be brought back from any.
        let mut files = [0usize; Kind::ALL.len()];
        for f in &doc.diff.files {
            files[Kind::ALL.iter().position(|&k| k == Kind::to_filter(f.path())).unwrap_or_default()] += 1;
        }
        let rows = Kind::ALL.into_iter().zip(files).filter(|&(kind, n)| n > 0 || self.filter.hidden.contains(&kind)).map(|(kind, n)| {
            let on = !self.filter.hidden.contains(&kind);
            div()
                .id(kind.label())
                .debug_selector(move || format!("kind-{}", kind.label()))
                .h(px(ux(28.)))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|s| s.bg(ca(HOVER)))
                .child(
                    div()
                        .size(px(14.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(c(if on { ACCENT } else { CHECK_BORDER }))
                        .when(on, |d| d.bg(c(ACCENT)).child(Icon::new(IconName::Check).size(px(11.)).text_color(c(ON_ACCENT)))),
                )
                .child(kind.glyph())
                .child(div().flex_1().min_w_0().text_color(c(if on { FG } else { FG_MUTED })).child(kind.label()))
                .child(div().flex_none().text_size(tx(11.5)).text_color(c(FG_DIM)).child(dv_core::doc::fmt_thousands(n as u64)))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    crate::settings::update(cx, |s| {
                        s.hidden_files.retain(|&k| k != kind);
                        if on {
                            s.hidden_files.push(kind);
                        }
                    });
                }))
        });
        let width = ux(250.).min(panels.side_w - glass::GAP - 20.);
        let menu = glass::popover(
            div()
                .id("filter-menu")
                .debug_selector(|| "filter-menu".into())
                .occlude()
                .key_context(crate::actions::PALETTE)
                .on_action(cx.listener(|this, _: &crate::actions::Dismiss, window, cx| this.close_filter(window, cx)))
                .on_action(cx.listener(|this, _: &crate::actions::PaletteConfirm, window, cx| this.close_filter(window, cx)))
                .w(px(width))
                .flex()
                .flex_col()
                .p(px(8.))
                .text_size(tx(12.5))
                .child(field)
                .children(rows),
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("filter-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_filter(window, cx))),
                )
                .child(anchored().anchor(Anchor::TopRight).position(button.bottom_right() + point(px(0.), px(4.))).snap_to_window().child(menu))
                .into_any_element(),
        )
    }
}

/// Puts the keys in `input`, its text selected.
pub fn focus_whole(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Review>) {
    input.update(cx, |s, cx| {
        s.focus(window, cx);
        s.select_all(window, cx);
    });
}

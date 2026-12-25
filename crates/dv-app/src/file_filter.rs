//! Which of the changed files are shown: what is typed for this tab, and the kinds hidden
//! everywhere (a setting). The others are left out of the diff, the tree, search,
//! navigation and the commits' file lists. The menu under the funnel chooses them.

use crate::file_mark::Kind;
use crate::side_panel::TreePlace;
use crate::glass;
use crate::popup;
use crate::review::{Review, app_icon};
use crate::theme::*;
use crate::ui::{PANEL_INSET, PANEL_TEXT, ROW_END, TipExt, icon_button, inner_button, list_line};
use dv_core::DiffDocument;
use dv_core::filter::PathFilter;
use dv_core::model::FileDiff;
use dv_core::tree::FileTree;
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, Entity, Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, anchored, div, point, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName};
use std::collections::HashSet;

/// Which files a tab shows.
#[derive(Clone, Debug, Default, PartialEq)]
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

    /// [`FileFilter::shows`] of a file that has the same path on both sides, or isn't in the diff.
    pub(crate) fn shows_path(&self, path: &str) -> bool {
        self.paths.matches_path(path) && (!self.hides_kind_of(path) || self.asked_for.contains(path))
    }

    /// Whether a path is looked for, not only some left out.
    pub(crate) fn looks_for_paths(&self) -> bool {
        self.paths.looks_for()
    }

    fn hides_kind_of(&self, path: &str) -> bool {
        !self.hidden.is_empty() && self.hidden.contains(&Kind::to_filter(path))
    }
}

/// Between the parts of the line over the tree.
const TOTALS_GAP: f32 = 8.;
const COUNTS_SIZE: f32 = SMALL;

/// What the line over the tree is about.
struct Totals {
    shown: usize,
    all: usize,
    adds: u64,
    dels: u64,
    /// Files shown that are viewed, where files are marked.
    viewed: Option<usize>,
}

/// How it is said in the room there is.
#[derive(Debug, PartialEq)]
struct Said {
    /// After the number of files shown.
    files: Option<String>,
    /// Lines in thousands.
    short: bool,
    cut: bool,
    /// The files viewed are said.
    viewed: bool,
}

impl Totals {
    /// As much as fits in `room`; `width` of a text, in the code's font or not, at a size.
    fn in_room(&self, room: f32, width: impl Fn(&str, bool, f32) -> f32) -> Said {
        let noun = if self.all == 1 { "file" } else { "files" };
        let (whole, less) = match self.shown == self.all {
            true => (noun.to_owned(), noun.to_owned()),
            false => (format!("of {} {noun}", thousands(self.all as u64)), format!("of {}", thousands(self.all as u64))),
        };
        let number = width(&thousands(self.shown as u64), false, SECONDARY);
        let lines = |fmt: fn(u64) -> String| {
            let parts: Vec<f32> = [("+", self.adds), ("−", self.dels)].iter().filter(|p| p.1 > 0).map(|(sign, n)| width(&format!("{sign}{}", fmt(*n)), true, COUNTS_SIZE)).collect();
            parts.iter().sum::<f32>() + 6. * parts.len().saturating_sub(1) as f32
        };
        // The files viewed go first when there isn't room for all.
        let viewed = self.viewed.map(|n| 4. + width(&viewed_said(n), false, SECONDARY));
        let base = [(Some(whole), false), (Some(less.clone()), false), (Some(less), true), (None, true)].map(|(files, short)| (files, short, false));
        let ways: Vec<(Option<String>, bool, bool)> = viewed.map(|_| (base[0].0.clone(), false, true)).into_iter().chain(base).collect();
        let fits = |(files, short, said): &(Option<String>, bool, bool)| {
            let files = files.as_ref().map_or(0., |f| 4. + width(f, false, SECONDARY));
            let viewed = if *said { viewed.unwrap_or_default() } else { 0. };
            number + files + viewed + TOTALS_GAP + lines(if *short { in_thousands } else { thousands }) <= room
        };
        let way = ways.iter().position(fits).unwrap_or(ways.len() - 1);
        let (files, short, viewed) = ways.into_iter().nth(way).expect("one of them");
        Said { files, short, cut: way > 0, viewed }
    }

    /// All of it, for when what is said was cut: as it is said with room for all.
    fn tip(&self) -> String {
        let noun = if self.all == 1 { "file" } else { "files" };
        let files = match self.shown == self.all {
            true => format!("{} {noun}", thousands(self.all as u64)),
            false => format!("{} of {} {noun}", thousands(self.shown as u64), thousands(self.all as u64)),
        };
        let viewed = self.viewed.map(|n| format!(" {}", viewed_said(n)));
        let lines = [("+", self.adds), ("−", self.dels)].into_iter().filter(|p| p.1 > 0).map(|(sign, n)| format!("  {sign}{}", thousands(n)));
        std::iter::once(files).chain(viewed).chain(lines).collect()
    }
}

/// `· 3 viewed`.
fn viewed_said(n: usize) -> String {
    format!("· {} viewed", thousands(n as u64))
}

fn thousands(n: u64) -> String {
    dv_core::doc::fmt_thousands(n)
}

/// The most characters [`in_thousands`] takes for any count up to `n`, or a few more.
pub fn in_thousands_room(n: u64) -> usize {
    if n < 1_000 { n.to_string().len() } else { format!("{:.1}k", n as f64 / 1e3).len().max(3) }
}

/// `55.8k` for 55,789.
pub fn in_thousands(n: u64) -> String {
    let (n, unit) = match n {
        0..1_000 => return n.to_string(),
        1_000..999_950 => (n as f64 / 1e3, "k"),
        _ => (n as f64 / 1e6, "M"),
    };
    format!("{}{unit}", format!("{n:.1}").trim_end_matches(".0"))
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
            self.found_closed.clear();
            self.filter_changed(cx);
            // What is found is listed from the top.
            self.tree_scroll.set_offset(Default::default());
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
        let Some(doc) = &self.shown.doc else { return };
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
        self.apply_filter(cx);
        self.rerun_commit_search(cx);
        cx.notify();
    }

    /// Re-applies the filter to the shown document: rows, tree and search. What is being
    /// read stays where it is; if its file is now hidden, the next one is shown.
    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        self.settle_scroll();
        let current = self.current_file();
        let y = self.scroll_y();
        let tree = self.tree_place();
        let Some(doc) = self.shown.doc.as_mut() else { return };
        let into = current.map(|f| y - self.shown.layout.top(doc.file_rows[f] as usize));
        let before = doc.order.clone();
        let keep = apply(&self.filter, doc);
        self.shown.tree = Some(FileTree::build_with(&doc.diff, |f| keep[f]));
        // The file itself, or the next one that is shown.
        let next = |f: usize| {
            let at = before.iter().position(|&o| o as usize == f)?;
            let shown = |&&o: &&u32| doc.is_shown(o as usize);
            before[at..].iter().find(shown).or_else(|| before[..at].iter().rev().find(shown)).map(|&o| o as usize)
        };
        let tree = tree.and_then(|t| Some(TreePlace { file: next(t.file)?, ..t }));
        let next = current.and_then(next);
        if !doc.is_shown(self.shown.view_file) {
            self.shown.view_file = next.or_else(|| doc.order.first().map(|&f| f as usize)).unwrap_or(0);
        }
        let place = next.map(|f| (doc.file_rows[f] as usize, if next == current { into.unwrap_or(0.) } else { 0. }));
        self.refresh_tree();
        self.close_viewed_dirs();
        self.put_tree_back(tree);
        self.rows_changed();
        // The shown commit lists its files: the filter's.
        self.commit_rows_changed();
        self.side_scroll.set_offset(point(px(0.), px(0.)));
        self.set_scroll_y(place.map_or(0., |(row, into)| self.shown.layout.top(row) + into));
        self.rerun_search(cx);
        self.find_more(cx);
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
            self.keys_to_diff(window, cx);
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

    /// The funnel: lit when not all the files are shown.
    pub(crate) fn render_funnel(&self, cx: &Context<Self>) -> AnyElement {
        let some_hidden = self.shown.doc.as_ref().is_some_and(|d| d.order.len() != d.diff.files.len());
        let on = some_hidden || !self.filter.text.is_empty();
        icon_button("filter-files", app_icon("funnel"))
            .debug_selector(|| "filter-files".into())
            .relative()
            .when(self.filter_open, |d| d.bg(ca(HOVER_STRONG)))
            .when(on, |d| d.bg(ca(ACTIVE_SCOPE)).text_color(c(ICON_ACTIVE)))
            .child(crate::ui::measured(&self.filter_button, cx.entity_id()))
            .when(!self.filter_open, |d| d.tip("Filter files"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_filter(window, cx)))
            .into_any_element()
    }

    /// How many files are shown, and of how many.
    pub(crate) fn render_totals(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let doc = self.shown.doc.as_ref()?;
        let (shown, all) = (doc.order.len(), doc.diff.files.len());
        let (adds, dels) = if shown == all {
            (doc.diff.additions(), doc.diff.deletions())
        } else {
            doc.order.iter().map(|&f| &doc.diff.files[f as usize]).fold((0, 0), |(a, d), f| (a + f.counts().0 as u64, d + f.counts().1 as u64))
        };
        let room = crate::ui::panels(cx).side_w - crate::glass::GAP - 2. - PANEL_TEXT - PANEL_INSET - ROW_END;
        let totals = Totals { shown, all, adds, dels, viewed: self.viewed_shown() };
        let said = totals.in_room(room, |text, mono, size| {
            let font = if mono { gpui::font(MONO_FONT) } else { gpui::Font { weight: FontWeight::SEMIBOLD, ..gpui::font(UI_FONT) } };
            // What a text is in is whole pixels wide.
            f32::from(crate::ui::text_width(text.to_owned(), font, tx(size), window)).ceil()
        });
        // The lines changed end where those of the rows under it do.
        let row = list_line()
            .pr(px(PANEL_INSET + ROW_END))
            .child(
                div()
                    .id("totals")
                    .debug_selector(|| "totals".into())
                    .h_full()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .justify_between()
                    .gap(px(TOTALS_GAP))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(4.))
                            .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(thousands(shown as u64)))
                            .children(said.files)
                            .when_some(totals.viewed.filter(|_| said.viewed), |d, n| {
                                d.debug_selector(|| "totals-viewed".into())
                                    .child(div().text_color(c(FG_DIM)).child("·"))
                                    .child(div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(thousands(n as u64)))
                                    .child("viewed")
                            }),
                    )
                    .child(crate::diff_pane::counts_as(adds, dels, if said.short { in_thousands } else { thousands }).debug_selector(|| "totals-said".into()))
                    // What was left out.
                    .when(said.cut, |d| d.tip(totals.tip())),
            );
        Some(row.into_any_element())
    }

    /// The menu under the funnel, over all else.
    pub(crate) fn render_filter_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panels = crate::ui::panels(cx);
        if !self.filter_open || !panels.side_open || self.panel == crate::commits_view::Panel::Comments {
            return None;
        }
        let (doc, button) = (self.shown.doc.as_ref()?, self.filter_button.get()?);
        let clear = (!self.filter.text.is_empty()).then(|| {
            inner_button("clear-filter", Icon::new(IconName::Close))
                .debug_selector(|| "clear-filter".into())
                .tip("Clear")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_filter_text(window, cx)))
                .into_any_element()
        });
        // The kinds in this diff, and those hidden: they can be brought back from any.
        let mut files = [0usize; Kind::ALL.len()];
        for f in &doc.diff.files {
            files[Kind::ALL.iter().position(|&k| k == Kind::to_filter(f.path())).unwrap_or_default()] += 1;
        }
        let rows = Kind::ALL.into_iter().zip(files).filter(|&(kind, n)| n > 0 || self.filter.hidden.contains(&kind)).map(|(kind, n)| {
            let on = !self.filter.hidden.contains(&kind);
            popup::row(kind.label(), false)
                .debug_selector(move || format!("kind-{}", kind.label()))
                .h(px(ux(popup::MENU_ROW_H)))
                .child(crate::ui::check_box(on))
                .child(div().flex_1().min_w_0().text_color(c(if on { FG } else { FG_MUTED })).child(kind.label()))
                .child(popup::aside(dv_core::doc::fmt_thousands(n as u64)).text_size(tx(popup::MENU_ASIDE)))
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
            popup::frame("filter-menu", width)
                .text_size(tx(popup::MENU_TEXT))
                .on_action(cx.listener(|this, _: &crate::actions::Dismiss, window, cx| this.close_filter(window, cx)))
                .on_action(cx.listener(|this, _: &crate::actions::PaletteConfirm, window, cx| this.close_filter(window, cx)))
                .child(popup::menu_search(&self.filter_input, clear))
                .child(div().flex().flex_col().p(px(6.)).children(rows)),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_for_counts_up_to_a_total() {
        for n in [0, 7, 999, 1_000, 1_500, 2_000, 9_999, 10_000, 123_456] {
            let widest = (0..=n).map(|k| in_thousands(k).len()).max().unwrap();
            assert!(in_thousands_room(n) >= widest, "{n}: {} < {widest}", in_thousands_room(n));
            assert!(in_thousands_room(n) <= widest + 2, "{n}");
        }
    }

    #[test]
    fn the_totals_say_what_there_is_room_for() {
        let width = |t: &str, _: bool, _: f32| t.chars().count() as f32;
        let t = Totals { shown: 1024, all: 1361, adds: 55_789, dels: 1_828, viewed: None };
        let said = |room: f32| {
            let s = t.in_room(room, width);
            (s.files, s.short, s.cut)
        };
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(said(100.), (some("of 1,361 files"), false, false));
        assert_eq!(said(49.), (some("of 1,361"), false, true));
        assert_eq!(said(43.), (some("of 1,361"), true, true));
        assert_eq!(said(31.), (None, true, true));
        let one = Totals { shown: 1, all: 1, adds: 3, dels: 0, viewed: None };
        assert_eq!(one.in_room(100., width), Said { files: some("file"), short: false, cut: false, viewed: false });
        // The files viewed come after them, and go first when there isn't room.
        let v = Totals { viewed: Some(3), ..t };
        let said = |room: f32| {
            let s = v.in_room(room, width);
            (s.files, s.short, s.cut, s.viewed)
        };
        assert_eq!(said(64.), (some("of 1,361 files"), false, false, true));
        assert_eq!(said(63.), (some("of 1,361 files"), false, true, false));
        assert_eq!(said(49.), (some("of 1,361"), false, true, false));
        assert_eq!(v.tip(), "1,024 of 1,361 files · 3 viewed  +55,789  −1,828");
        // What was cut, said whole.
        assert_eq!(t.tip(), "1,024 of 1,361 files  +55,789  −1,828");
        assert_eq!(one.tip(), "1 file  +3");
        assert_eq!(Totals { shown: 0, all: 1, adds: 0, dels: 0, viewed: None }.tip(), "0 of 1 file");
        assert_eq!([0, 999, 1_000, 1_828, 55_789, 999_949, 999_950, 2_000_000].map(in_thousands), ["0", "999", "1k", "1.8k", "55.8k", "999.9k", "1M", "2M"]);
    }
}

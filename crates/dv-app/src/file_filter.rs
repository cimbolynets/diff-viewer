//! The search field's second mode: filtering the changed files by path. The filter hides
//! files from the diff, the tree, search, navigation and the commits' file lists.

use crate::review::Review;
use dv_core::DiffDocument;
use dv_core::filter::PathFilter;
use dv_core::tree::FileTree;
use gpui::{Context, Entity, Window, point, px};
use gpui_component::input::{InputEvent, InputState};

/// What the search field does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    /// Search the diff's lines.
    #[default]
    Content,
    /// Filter the changed files by path.
    Files,
}

/// Which of `doc`'s files `filter` keeps; applies it to `doc`.
pub fn apply(filter: &PathFilter, doc: &mut DiffDocument) -> Vec<bool> {
    let keep: Vec<bool> = doc.diff.files.iter().map(|f| filter.matches(f)).collect();
    // Rebuilding the rows costs milliseconds on a big diff: skip it when nothing changes.
    if (0..keep.len()).any(|f| keep[f] != doc.is_shown(f)) {
        doc.set_shown(|f| keep[f]);
    }
    keep
}

impl Review {
    /// Whether the side panel lists search results (a query, and the field searching
    /// content); while filtering, it lists files or commits.
    pub fn showing_results(&self) -> bool {
        !self.query.is_empty() && self.search_mode == SearchMode::Content
    }

    pub fn on_filter_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                self.set_filter_text(text, cx);
            }
            InputEvent::PressEnter { .. } => window.focus(&self.diff_focus, cx),
            _ => {}
        }
    }

    fn set_filter_text(&mut self, text: String, cx: &mut Context<Self>) {
        let filter = PathFilter::parse(&text);
        self.filter_text = text;
        if filter != self.filter {
            self.filter = filter;
            self.apply_filter();
            self.rerun_commit_search(cx);
        }
        cx.notify();
    }

    /// Re-applies the filter to the shown document: rows, tree, search, and where the diff
    /// is scrolled (the current file stays at the top if it is still shown).
    pub fn apply_filter(&mut self) {
        let current = self.current_file();
        self.settle_scroll();
        let Some(doc) = self.doc.as_mut() else { return };
        let keep = apply(&self.filter, doc);
        let tree = FileTree::build_with(&doc.diff, |f| keep[f]);
        self.tree_rows = tree.rows(&doc.diff, &self.collapsed_dirs);
        self.tree_layout = crate::side_panel::tree_layout(self.tree_rows.len());
        self.tree = Some(tree);
        if !doc.is_shown(self.view_file) {
            self.view_file = doc.order.first().map_or(0, |&f| f as usize);
        }
        let header = current.filter(|&f| doc.is_shown(f)).map(|f| doc.file_rows[f] as usize);
        self.rows_changed();
        // The shown commit lists its files: the filter's.
        self.commit_rows_changed();
        self.side_scroll.set_offset(point(px(0.), px(0.)));
        self.set_scroll_y(header.map_or(0., |row| self.layout.top(row)));
        self.rerun_search();
        self.find_more();
    }

    /// Switches the search field's mode and focuses it.
    pub fn set_search_mode(&mut self, mode: crate::file_filter::SearchMode, window: &mut Window, cx: &mut Context<Self>) {
        self.search_mode = mode;
        // The comments' tab has no search field.
        if self.panel == crate::commits_view::Panel::Comments {
            self.set_panel(crate::commits_view::Panel::Files, cx);
        }
        let input = match mode {
            SearchMode::Content => self.search_input.clone(),
            SearchMode::Files => self.filter_input.clone(),
        };
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        crate::ui::set_panels(cx, |p| p.side_open = true);
        cx.notify();
    }

    /// ⇧⌘F: searching every file (the ⌘F bar closes).
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(cx);
        self.close_find(window, cx);
        self.set_search_mode(SearchMode::Content, window, cx);
    }

    pub fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.set_filter_text(String::new(), cx);
    }

    /// Sets the filter's text (development scripts).
    #[cfg(feature = "dev-tools")]
    pub fn set_filter_for_script(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_mode = SearchMode::Files;
        self.filter_input.update(cx, |s, cx| s.set_value(text, window, cx));
        self.set_filter_text(text.to_owned(), cx);
    }
}

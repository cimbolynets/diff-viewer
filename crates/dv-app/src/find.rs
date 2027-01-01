//! ⌘F: find in a file, in a bar over the diff: the current one. While it has a query,
//! the diff highlights its matches and Enter, n/N (⌘G/⇧⌘G) step through them from the first (or
//! from the selected text it was opened with); the search in the side panel (⇧⌘F) covers every
//! file.

use crate::selection::SelSide;
use crate::review::Review;
use crate::searching::{Place, Searching, What};
use crate::glass;
use crate::theme::*;
use crate::ui::{TipExt, icon_button, sign_toggle};
use dv_core::search::{Match, SearchOptions, SearchResult, literal, matcher};
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    Stateful, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName};

pub struct Find {
    pub input: Entity<InputState>,
    /// The file searched.
    pub file: usize,
    pub query: String,
    pub opts: SearchOptions,
    pub result: SearchResult,
    pub current: Option<usize>,
    /// The search goes on: nothing is found yet.
    pub searching: Option<Searching>,
    pub error: bool,
    _sub: Subscription,
}

impl Find {
    /// The match to highlight as current.
    pub fn current_match(&self) -> Option<Match> {
        self.current.and_then(|i| self.result.matches.get(i).copied())
    }
}

impl Review {
    /// The file to find in: the one with the selected text while that is on screen, or the
    /// current one.
    fn find_file(&self) -> Option<usize> {
        let selected = self.selected_in_line().filter(|s| self.row_on_screen(s.row, self.shown.text_sel.map_or(SelSide::Unified, |s| s.side)));
        selected.and_then(|s| Some(self.shown.doc.as_ref()?.rows[s.row].file as usize)).or_else(|| self.current_file())
    }

    /// Opens the bar (or focuses it again) with its text selected: what is selected in the
    /// diff, if something is, with its match the current one.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.find_file() else { return };
        let selected = self.selected_in_line();
        self.close_overlays(cx);
        if self.find.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx));
            let sub = cx.subscribe_in(&input, window, Self::on_find_input);
            self.find = Some(Find {
                input,
                file,
                query: String::new(),
                opts: SearchOptions { limit: crate::review::MAX_MATCHES, ..SearchOptions::default() },
                result: SearchResult::default(),
                current: None,
                searching: None,
                error: false,
                _sub: sub,
            });
        }
        self.retarget_find(file, window, cx);
        if let Some(f) = self.find.as_mut()
            // Pressed again while typing, what is typed stays.
            && !f.input.focus_handle(cx).is_focused(window)
            && let Some(selected) = selected
        {
            f.query = literal(&selected.text, f.opts);
            f.input.update(cx, |s, cx| s.set_value(f.query.clone(), window, cx));
            self.run_find(cx);
            self.once_found(Place::FindBar, cx, move |r, _| {
                if let Some(f) = r.find.as_mut() {
                    f.current = selected.among(&f.result);
                }
            });
        }
        if let Some(f) = &self.find {
            f.input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        cx.notify();
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            window.focus(&self.diff_focus, cx);
            cx.notify();
        }
    }

    /// Whether the bar's matches are the ones shown (it is open with a query).
    pub fn finding(&self) -> bool {
        self.find.as_ref().is_some_and(|f| !f.query.is_empty())
    }

    /// The matches the diff highlights, and the current one.
    pub fn highlights(&self) -> (&SearchResult, Option<Match>) {
        match &self.find {
            Some(f) if !f.query.is_empty() => (&f.result, f.current_match()),
            _ => match self.found_marks() {
                Some(marks) => (marks, None),
                None => (&self.search, self.current()),
            },
        }
    }

    /// Searches `file` from now on (the placeholder names it).
    fn retarget_find(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = &self.shown.doc else { return };
        let name = doc.diff.files[file].path().rsplit('/').next().unwrap_or_default().to_owned();
        let Some(f) = self.find.as_mut() else { return };
        let changed = f.file != file;
        f.file = file;
        f.input.update(cx, |s, cx| s.set_placeholder(format!("Find in {name}"), window, cx));
        if changed || f.result.matches.is_empty() && f.searching.is_none() {
            self.run_find(cx);
        }
    }

    fn on_find_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                if self.find.as_ref().is_some_and(|f| f.query != q) {
                    // Typing searches the file being read now.
                    if let Some(file) = self.find_file() {
                        self.retarget_find(file, window, cx);
                    }
                    self.find.as_mut().unwrap().query = q;
                    self.run_find(cx);
                    cx.notify();
                }
            }
            InputEvent::PressEnter { shift, .. } => self.step_find(!*shift, window, cx),
            _ => {}
        }
    }

    /// Searches the file again: every match is highlighted, none is current (Enter goes to
    /// the first) and the diff stays where it is.
    pub fn run_find(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_mut() else { return };
        f.current = None;
        let re = matcher(&f.query, f.opts);
        f.error = re.is_err();
        // Nothing in a file that is filtered out: it can't be gone to.
        let doc = self.shown.doc.as_ref().filter(|d| re.as_ref().is_ok_and(Option::is_some) && d.is_shown(f.file));
        let re = re.ok().flatten().filter(|_| doc.is_some());
        let lines = What::Lines(f.file, doc.map(|d| d.lines_of(f.file).collect()).unwrap_or_default());
        let opts = f.opts;
        self.search_for(Place::FindBar, re, opts, lines, cx);
    }

    /// Has match `m` be the current one, if it is found.
    pub(crate) fn stay_at_found(&mut self, m: Option<Match>) {
        if let Some(f) = self.find.as_mut() {
            f.current = m.and_then(|m| f.result.matches.iter().position(|x| *x == m));
        }
    }

    /// Searches again after more of the file is shown; the current match stays.
    pub fn find_more(&mut self, cx: &mut Context<Self>) {
        let current = self.find.as_ref().and_then(Find::current_match);
        self.run_find(cx);
        self.once_found(Place::FindBar, cx, move |r, _| r.stay_at_found(current));
    }

    /// The next (or previous) match, from the first (or last). Scrolled away from the
    /// current match to another file, it searches that file instead.
    pub fn step_find(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.find else { return };
        let on_screen = f.current_match().zip(self.shown.doc.as_ref()).is_some_and(|(m, doc)| {
            doc.line_row(m.line).is_some_and(|row| self.row_on_screen(row as usize, doc.diff.lines[m.line as usize].kind.into()))
        });
        if !on_screen && let Some(file) = self.find_file().filter(|&file| file != f.file) {
            self.retarget_find(file, window, cx);
        }
        self.once_found(Place::FindBar, cx, move |r, cx| {
            cx.notify();
            let Some(f) = r.find.as_mut() else { return };
            let n = f.result.matches.len();
            if n > 0 {
                f.current = Some(crate::review::step(f.current, forward, n));
                r.reveal_find();
            }
        });
    }

    fn reveal_find(&mut self) {
        if let Some(m) = self.find.as_ref().and_then(Find::current_match) {
            self.reveal_line_match(m);
        }
    }

    fn toggle_find_opt(&mut self, f: impl FnOnce(&mut SearchOptions), cx: &mut Context<Self>) {
        if let Some(find) = self.find.as_mut() {
            f(&mut find.opts);
            self.run_find(cx);
            cx.notify();
        }
    }

    /// Types `text` into the bar (development scripts).
    #[cfg(feature = "dev-tools")]
    pub fn set_find_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.find.as_ref().map(|f| f.input.clone()) else { return };
        input.update(cx, |s, cx| s.set_value(text, window, cx));
        self.on_find_input(&input, &InputEvent::Change, window, cx);
    }

    pub fn render_find_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.find.as_ref()?;
        let n = f.result.matches.len();
        let total = crate::review::count(n, f.result.more);
        let count = if f.error {
            "Invalid regex".to_owned()
        } else if f.query.is_empty() {
            String::new()
        } else if n == 0 {
            "No results".to_owned()
        } else {
            match f.current {
                Some(i) => format!("{} of {total}", dv_core::doc::fmt_thousands(i as u64 + 1)),
                None if n == 1 => "1 match".to_owned(),
                None => format!("{total} matches"),
            }
        };
        let known = f.searching.is_none().then(|| count.into());
        let count = crate::ui::said("said-in-file", known, || "…".into(), window, cx);
        let button = |id: &'static str, icon: IconName, tip: &'static str, keys: &'static str| icon_button(id, Icon::new(icon)).tip_keys(tip, Some(keys));
        // Fainter couldn't be read over some of the code.
        let soft = |d: Stateful<Div>| d.text_color(c(FG_MUTED));
        Some(
            glass::over_code(div()
                .id("find-bar")
                .occlude()
                .absolute()
                .top(px(self.head_h() + 8.))
                .right(px(16.))
                .flex()
                .items_center()
                .gap(px(4.))
                .p(px(4.))
                .pl(px(6.))
                .on_action(cx.listener(|this, _: &gpui_component::input::Escape, window, cx| this.close_find(window, cx)))
                // It steps through the matches: passed on, it could be typed over the selected text.
                .on_action(|_: &gpui_component::input::Enter, _, _| {})
                .child(crate::ui::faint_placeholder(&f.input))
                .child(div().w(px(ux(230.))).child(crate::ui::bare_input(&f.input, crate::ui::CONTROL_H, ui_font(), px(0.875 * 13. * metrics().ui), cx)))
                .child(
                    div()
                        .w(px(ux(84.)))
                        .flex_none()
                        .text_right()
                        .pr(px(4.))
                        .whitespace_nowrap()
                        .text_size(tx(SECONDARY))
                        .text_color(c(if f.error || (n == 0 && !f.query.is_empty() && f.searching.is_none()) { DEL_ON_CLEAR } else { FG_MUTED }))
                        .child(count),
                )
                .child(
                    sign_toggle("find-case", "Aa", f.opts.case_sensitive).when(!f.opts.case_sensitive, soft).tip("Match case")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_find_opt(|o| o.case_sensitive = !o.case_sensitive, cx))),
                )
                .child(
                    sign_toggle("find-regex", ".*", f.opts.regex).when(!f.opts.regex, soft).tip("Regular expression")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_find_opt(|o| o.regex = !o.regex, cx))),
                )
                .child(
                    button("find-prev", IconName::ChevronUp, "Previous match", "⇧↩")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_find(false, window, cx))),
                )
                .child(
                    button("find-next", IconName::ChevronDown, "Next match", "↩")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.step_find(true, window, cx))),
                )
                .child(
                    button("find-close", IconName::Close, "Close", "esc")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_find(window, cx))),
                )).into_any_element(),
        )
    }
}

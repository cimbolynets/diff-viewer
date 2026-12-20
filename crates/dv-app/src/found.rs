//! What the side panel's search finds outside the diff: where a name is used, and text in the whole
//! repository. Both are of one version of it, and the hits in files of the diff come first.

use crate::commits_view::Panel;
use crate::file_tab::Version;
use crate::glass::Glass;
use crate::navigation::{Answer, Name, spot_of};
use crate::review::{Review, ReviewEvent, count};
use crate::side_panel::{excerpt, hit_row, path_row};
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::Match;
use dv_core::doc::fmt_thousands;
use dv_core::model::FileStatus;
use dv_core::search::{SearchResult, literal, matcher};
use dv_core::snapshot::{Occurrences, occurrences};
use dv_navigation::{Action, Backend, Hit};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, font, point, prelude::FluentBuilder, px,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

/// Hits listed at most.
const LIMIT: usize = 20_000;
/// How long typing pauses before the repository is searched.
const PAUSE: Duration = Duration::from_millis(120);
const H_SECTION: f32 = 27.;
const H_FILE: f32 = 30.;
const H_HIT: f32 = 22.;

/// What the side panel's field searches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Diff,
    Repository,
    /// Where one name is used, whatever else is called the same.
    References,
}

#[derive(Clone, Debug, PartialEq)]
enum Progress {
    Looking,
    Ready,
    /// Why nothing is listed.
    Note(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Section(&'static str, usize),
    /// A path, its file in the diff, how many hits are in it, and the first one.
    File { path: String, file: Option<usize>, hits: usize, first: usize },
    Hit(usize),
}

pub struct List {
    version: Version,
    /// What this list was read from, while a newer one can be on its way.
    rev: Option<String>,
    progress: Progress,
    /// As listed: the definitions, those in the diff's files, the others.
    pub hits: Vec<Hit>,
    definitions: usize,
    more: bool,
    /// Some files couldn't be searched.
    incomplete: bool,
    rows: Vec<Row>,
    layout: Layout,
    pub current: Option<usize>,
    /// The user went from hit to hit: the summary counts them.
    stepped: bool,
    /// Where they are in the diff.
    marks: SearchResult,
    /// The document and its number of lines that it was grouped for.
    grouped: Option<(u64, usize)>,
}

impl List {
    fn new(version: Version, rev: Option<String>, progress: Progress) -> List {
        List {
            version,
            rev,
            progress,
            hits: Vec::new(),
            definitions: 0,
            more: false,
            incomplete: false,
            rows: Vec::new(),
            layout: Layout::default(),
            current: None,
            stepped: false,
            marks: SearchResult::default(),
            grouped: None,
        }
    }

    /// In how many files the hits are, not counting definitions.
    fn files(&self) -> usize {
        let mut paths: Vec<&str> = self.hits[self.definitions..].iter().map(|h| h.path.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        paths.len()
    }

    fn summary(&self) -> SharedString {
        let n = self.hits.len() - self.definitions;
        let total = count(n, self.more);
        match &self.progress {
            Progress::Looking => return dv_navigation::progress().unwrap_or_else(|| "…".to_owned()).into(),
            Progress::Note(_) => return "".into(),
            Progress::Ready if n == 0 => return "0 matches".into(),
            Progress::Ready => {}
        }
        if let Some(i) = self.current.filter(|_| self.stepped).and_then(|i| i.checked_sub(self.definitions)) {
            return format!("{} / {total}", fmt_thousands(i as u64 + 1)).into();
        }
        let files = self.files();
        let unread = if self.incomplete { ", some unread" } else { "" };
        format!("{total} in {} {}{unread}", fmt_thousands(files as u64), if files == 1 { "file" } else { "files" }).into()
    }
}

/// What the repository was searched for.
#[derive(Clone, Debug, PartialEq)]
struct Searched {
    query: String,
    case_sensitive: bool,
    regex: bool,
    rev: Option<String>,
    /// The document and the last read of the working tree.
    serial: (u64, u64),
}

#[derive(Default)]
pub struct Finder {
    scope: Scope,
    /// Where a changed text is searched for while references are listed.
    text_scope: Scope,
    /// The name whose references are listed.
    of: Option<Name>,
    references: Option<List>,
    /// The document when they were asked for.
    asked_for: (u64, u64),
    refreshes: u64,
    repository: Option<List>,
    searched: Option<Searched>,
    /// Only the latest of each counts.
    asked: u64,
    searches: u64,
    /// A step asked for before the current query finished.
    pending_step: Option<bool>,
    /// Told when the running search isn't needed any more.
    wanted: Arc<AtomicBool>,
}

impl Finder {
    pub fn cancel_step(&mut self) {
        self.pending_step = None;
    }

    /// Other files may have changed even if the one shown didn't.
    pub fn refreshed(&mut self) {
        self.refreshes += 1;
    }

    /// Beside a file on its own there is only the repository to search.
    pub fn of(file: bool) -> Finder {
        let scope = if file { Scope::Repository } else { Scope::Diff };
        Finder { scope, text_scope: scope, ..Finder::default() }
    }
}

impl Review {
    // ---- which panel -------------------------------------------------------------------

    /// What a file was opened from, whose side panel shows beside it: the diff, over other files if
    /// need be, or the first of those when there is no diff (any more).
    pub fn panel_owner(&self, cx: &gpui::App) -> Option<Entity<Review>> {
        let opener = |r: &Review| r.opener.as_ref().filter(|_| r.file.is_some())?.upgrade();
        let mut at = opener(self)?;
        while let Some(next) = opener(at.read(cx)) {
            at = next;
        }
        Some(at)
    }

    /// Whether this was opened from `other`, or from what was.
    pub fn comes_from(&self, other: &Entity<Review>, cx: &gpui::App) -> bool {
        let mut at = self.opener.as_ref().and_then(|o| o.upgrade());
        while let Some(r) = at {
            if r == *other {
                return true;
            }
            at = r.read(cx).opener.as_ref().and_then(|o| o.upgrade());
        }
        false
    }

    /// Does `f` with the review whose side panel shows here, and shows it: a file's tab has that of
    /// the diff it was opened from, if that is still there.
    pub fn with_panel(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Review, &mut Window, &mut Context<Review>)) {
        self.has_panel |= self.file.is_some();
        crate::ui::set_panels(cx, |p| p.side_open = true);
        match self.panel_owner(cx) {
            Some(diff) => diff.update(cx, |r, cx| f(r, window, cx)),
            None => f(self, window, cx),
        }
        cx.notify();
    }

    // ---- scopes ------------------------------------------------------------------------

    /// What the field searches now. The commits have a search of their own.
    pub fn scope(&self) -> Scope {
        if self.file.is_some() || self.panel == Panel::Files { self.finder.scope } else { Scope::Diff }
    }

    fn list(&self) -> Option<&List> {
        match self.scope() {
            Scope::Diff => None,
            Scope::Repository => self.finder.repository.as_ref(),
            Scope::References => self.finder.references.as_ref(),
        }
    }

    fn list_mut(&mut self) -> Option<&mut List> {
        match self.scope() {
            Scope::Diff => None,
            Scope::Repository => self.finder.repository.as_mut(),
            Scope::References => self.finder.references.as_mut(),
        }
    }

    /// Whether the side panel lists what was found outside the diff too.
    pub fn lists_found(&self) -> bool {
        self.scope() != Scope::Diff && self.showing_results()
    }

    pub fn found_looking(&self) -> bool {
        self.list().is_some_and(|l| l.progress == Progress::Looking)
    }

    /// What is listed is what is marked in the diff; `None` while its own search is.
    pub fn found_marks(&self) -> Option<&SearchResult> {
        Some(&self.list().filter(|_| self.showing_results())?.marks)
    }

    #[cfg(all(test, feature = "dev-tools"))]
    pub fn found(&self) -> Option<&List> {
        self.list()
    }

    #[cfg(all(test, feature = "dev-tools"))]
    pub fn found_note(&self) -> Option<SharedString> {
        match &self.list()?.progress {
            Progress::Note(note) => Some(note.clone()),
            _ => None,
        }
    }

    /// An explicit choice wins over a name listed earlier with the same spelling.
    pub fn references_name(&self) -> Option<Name> {
        if self.scope() == Scope::Repository
            && let Some(list) = self.finder.repository.as_ref()
            && let Some(hit) = list.current.and_then(|i| list.hits.get(i))
        {
            let name = Name { spot: spot_of(hit, &list.version), rev: list.rev.clone() };
            return crate::navigation::is_name(&name).then_some(name);
        }
        if self.scope() == Scope::Diff && let Some(m) = self.current() {
            return self.name_of_match(m);
        }
        let mut of = self.finder.of.clone().filter(|n| literal(n.symbol(), self.search_opts) == self.query)?;
        of.rev = self.read_rev(&of.spot.version);
        Some(of)
    }

    pub fn pick_scope(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        if scope == self.scope() {
            return;
        }
        if scope == Scope::References {
            let Some(name) = self.references_name() else { return };
            if self.finder.of.as_ref() != Some(&name) || self.finder.references.as_ref().is_none_or(|l| l.rev != name.rev) {
                return self.find_references(name, window, cx);
            }
        } else {
            self.finder.text_scope = scope;
        }
        self.set_scope(scope, window, cx);
        self.search_found(cx);
    }

    fn set_scope(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        self.finder.cancel_step();
        self.finder.scope = scope;
        self.results_serial += 1;
        self.side_scroll.set_offset(point(px(0.), px(0.)));
        let placeholder = if scope == Scope::Diff { "Search diff" } else { "Search repository" };
        self.search_input.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        cx.notify();
    }

    /// The query or its options changed: the diff is searched again, and the repository if that is
    /// the scope.
    pub fn query_changed(&mut self, cx: &mut Context<Self>) {
        self.finder.cancel_step();
        self.rerun_search();
        self.rerun_commit_search(cx);
        if self.finder.scope == Scope::References {
            let of = self.finder.of.as_ref().map(|n| literal(n.symbol(), self.search_opts));
            if of.as_ref() != Some(&self.query) {
                // A text of its own now, not a name in a place.
                self.finder.scope = self.finder.text_scope;
            }
        }
        if self.query.is_empty() && self.file.is_none() {
            (self.finder.scope, self.finder.text_scope) = (Scope::Diff, Scope::Diff);
        }
        self.search_found(cx);
    }

    /// ⇧R: searches the repository for `text`, or for what is typed next.
    pub fn search_repository_for(&mut self, text: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_beside(cx);
        self.with_panel(window, cx, |r, window, cx| {
            r.close_overlays(cx);
            r.close_find(window, cx);
            r.set_panel(Panel::Files, cx);
            if let Some(text) = &text {
                r.set_query_text(&literal(text, r.search_opts), window, cx);
            }
            r.pick_scope(Scope::Repository, window, cx);
            if text.is_none() {
                crate::file_filter::focus_whole(&r.search_input.clone(), window, cx);
            }
        });
    }

    /// ⇧⌘F beside a file: the repository is searched, for the selected text if there is some.
    pub fn focus_search_of_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.selected_in_line().map(|s| s.text);
        self.search_repository_for(text, window, cx);
        let field = self.panel_owner(cx).map_or_else(|| self.search_input.clone(), |d| d.read(cx).search_input.clone());
        crate::file_filter::focus_whole(&field, window, cx);
    }

    // ---- finding -----------------------------------------------------------------------

    /// Searches the repository if that is the scope and it wasn't for this yet. What was found
    /// before stays until then.
    fn search_found(&mut self, cx: &mut Context<Self>) {
        if self.scope() != Scope::Repository {
            return;
        }
        let Some(version) = self.version(false) else { return };
        let o = self.search_opts;
        let rev = self.read_rev(&version);
        let serial = (self.doc_serial, if rev.is_none() { self.finder.refreshes } else { 0 });
        let search = Searched { query: self.query.clone(), case_sensitive: o.case_sensitive, regex: o.regex, rev: rev.clone(), serial };
        if self.finder.searched.as_ref() == Some(&search) {
            return;
        }
        let before = self.finder.searched.replace(search.clone());
        // Only the files changed: the reader stays where they were.
        let again = before.is_some_and(|b| Searched { serial: b.serial, ..search.clone() } == b);
        if !again {
            self.finder.cancel_step();
        }
        self.finder.searches += 1;
        self.finder.wanted.store(false, Relaxed);
        self.finder.wanted = Arc::new(AtomicBool::new(true));
        let re = match matcher(&search.query, o) {
            Ok(Some(re)) => re,
            Ok(None) => {
                self.finder.repository = None;
                return cx.notify();
            }
            Err(_) => {
                self.finder.repository = Some(List::new(version, rev, Progress::Note("Invalid regex".into())));
                return cx.notify();
            }
        };
        self.finder.repository.get_or_insert_with(|| List::new(version.clone(), rev.clone(), Progress::Looking)).progress = Progress::Looking;
        let (token, wanted, repo) = (self.finder.searches, self.finder.wanted.clone(), self.repo.clone());
        cx.spawn(async move |this, cx| {
            if !again {
                cx.background_executor().timer(PAUSE).await;
            }
            if !wanted.load(Relaxed) {
                return;
            }
            let found = cx.background_executor().spawn(async move { occurrences(&repo, rev.as_deref(), &re, false, LIMIT, || wanted.load(Relaxed)) }).await;
            crate::pause("repository").await;
            this.update(cx, |this, cx| {
                if this.finder.searches != token {
                    return;
                }
                let mut list = List::new(version, search.rev, Progress::Ready);
                match found {
                    Ok(Occurrences { hits, more, incomplete }) => (list.hits, list.more, list.incomplete) = (hits, more, incomplete),
                    Err(e) => list.progress = Progress::Note(e.to_string().into()),
                }
                if list.hits.is_empty() && list.progress == Progress::Ready {
                    list.progress = Progress::Note(if list.incomplete { "No matches, some files unread" } else { "No matches." }.into());
                }
                let old = this.finder.repository.take();
                this.put_list(list, old.filter(|_| again), Scope::Repository);
                this.step_when_ready(Scope::Repository, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Lists where `name` is used.
    pub fn list_references(&mut self, name: Name, backend: Backend, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(cx);
        self.close_find(window, cx);
        self.set_panel(Panel::Files, cx);
        self.set_query_text(&literal(name.symbol(), self.search_opts), window, cx);
        self.finder.references = Some(List::new(name.spot.version.clone(), name.rev.clone(), Progress::Looking));
        self.set_scope(Scope::References, window, cx);
        self.ask_references(name, backend, window, cx);
    }

    fn ask_references(&mut self, name: Name, backend: Backend, window: &mut Window, cx: &mut Context<Self>) {
        self.finder.asked += 1;
        self.finder.asked_for = (self.doc_serial, self.finder.refreshes);
        self.finder.of = Some(name.clone());
        if let Some(list) = &mut self.finder.references {
            list.progress = Progress::Looking;
        }
        let token = self.finder.asked;
        self.look_up(backend, &name.clone(), Action::References, window, cx, move |this, found, _, cx| {
            if this.finder.asked != token {
                return;
            }
            let mut list = List::new(name.spot.version.clone(), name.rev.clone(), Progress::Ready);
            match found {
                Ok(Answer { results, .. }) => {
                    list.definitions = results.definitions.len();
                    list.hits = results.definitions.into_iter().chain(results.references).collect();
                    list.more = results.more;
                    if list.hits.is_empty() {
                        list.progress = Progress::Note(results.note.unwrap_or_else(|| "No references".to_owned()).into());
                    }
                }
                Err(e) => list.progress = Progress::Note(e),
            }
            list.current = list.hits.iter().position(|h| {
                let s = &name.spot;
                h.path == s.path && h.line == s.line && h.start <= s.range.start && s.range.start < h.end
            });
            this.put_list(list, None, Scope::References);
            this.step_when_ready(Scope::References, cx);
            this.reveal_found();
            cx.notify();
        });
    }

    /// Takes `list` as what `scope` found, with the current hit of `old`.
    fn put_list(&mut self, mut list: List, old: Option<List>, scope: Scope) {
        if let Some((hit, old)) = old.and_then(|o| Some((o.hits.get(o.current?)?.clone(), o))) {
            list.current = list.hits.iter().position(|h| *h == hit);
            list.stepped = old.stepped;
        } else if scope == self.scope() && list.current.is_none() {
            self.side_scroll.set_offset(point(px(0.), px(0.)));
        }
        let list = self.grouped(list);
        match scope {
            Scope::References => self.finder.references = Some(list),
            _ => self.finder.repository = Some(list),
        }
        self.results_serial += 1;
    }

    /// Before the panel is drawn: what is listed fits the diff as it is now.
    pub fn update_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scope = self.scope();
        if scope == Scope::Diff || !self.showing_results() {
            return;
        }
        // Files may have changed, or another commit is shown.
        self.search_found(cx);
        if scope == Scope::References
            && let Some(mut name) = self.finder.of.clone()
            && (self.read_rev(&name.spot.version) != name.rev
                || name.rev.is_none() && self.finder.asked_for != (self.doc_serial, self.finder.refreshes))
            && let Some(backend) = self.backend_of(&name, cx)
        {
            name.rev = self.read_rev(&name.spot.version);
            self.ask_references(name, backend, window, cx);
        }
        let now = self.doc.as_ref().map(|d| (self.doc_serial, d.diff.lines.len()));
        if self.list().is_some_and(|l| l.grouped != now) {
            let list = match scope {
                Scope::References => self.finder.references.take(),
                _ => self.finder.repository.take(),
            };
            let list = list.map(|l| self.grouped(l));
            match scope {
                Scope::References => self.finder.references = list,
                _ => self.finder.repository = list,
            }
            self.results_serial += 1;
        }
    }

    /// `list` in the order it is shown in, with the rows for that.
    fn grouped(&self, mut list: List) -> List {
        list.grouped = self.doc.as_ref().map(|d| (self.doc_serial, d.diff.lines.len()));
        let base = if self.file.is_some() { None } else { self.side_of(&list.version) };
        let doc = self.doc.as_ref().filter(|_| base.is_some());
        let base = base.unwrap_or_default();
        let mut files: HashMap<&str, usize> = HashMap::new();
        for (i, f) in doc.iter().flat_map(|d| d.diff.files.iter().enumerate()) {
            if let Some(path) = if base { &f.old_path } else { &f.new_path } {
                files.insert(path, i);
            }
        }
        let file_of = |h: &Hit| files.get(h.path.as_str()).copied();
        let current = list.current.and_then(|i| list.hits.get(i)).cloned();
        // Those in the diff first, in its order; hidden files after the ones it shows.
        let place = |h: &Hit| {
            let file = file_of(h);
            let shown = file.zip(doc).map(|(f, d)| if d.is_shown(f) { d.position[f] } else { u32::MAX });
            (file.is_none(), shown.unwrap_or(0))
        };
        let order = |a: &Hit, b: &Hit| (place(a), &a.path, a.line, a.start).cmp(&(place(b), &b.path, b.line, b.start));
        let definitions = list.definitions;
        list.hits[..definitions].sort_by(order);
        list.hits[definitions..].sort_by(order);
        list.current = current.and_then(|c| list.hits.iter().position(|h| *h == c));

        let in_diff = list.hits[definitions..].iter().take_while(|h| file_of(h).is_some()).count();
        let mut rows = Vec::new();
        let mut add = |title: &'static str, range: std::ops::Range<usize>, n: usize, heading: bool| {
            if range.is_empty() {
                return;
            }
            if heading {
                rows.push(Row::Section(title, n));
            }
            let mut start = range.start;
            for group in list.hits[range].chunk_by(|a, b| a.path == b.path) {
                rows.push(Row::File { path: group[0].path.clone(), file: file_of(&group[0]), hits: group.len(), first: start });
                rows.extend((start..start + group.len()).map(Row::Hit));
                start += group.len();
            }
        };
        let end = list.hits.len();
        add("DEFINITION", 0..definitions, 0, true);
        add("IN THIS DIFF", definitions..definitions + in_diff, in_diff, true);
        add("ELSEWHERE", definitions + in_diff..end, end - definitions - in_diff, definitions + in_diff > 0);
        list.layout = Layout::new(rows.iter().map(|r| match r {
            Row::Section(..) => ux(H_SECTION),
            Row::File { .. } => ux(H_FILE),
            Row::Hit(_) => ux(H_HIT),
        }));
        list.rows = rows;

        list.marks = SearchResult::default();
        if let Some(doc) = doc {
            let mut per_file: Vec<(u32, Vec<Match>)> = Vec::new();
            let mut lines: HashMap<u32, u32> = HashMap::new();
            let mut in_files: Vec<(usize, &Hit)> = list.hits.iter().filter_map(|h| Some((file_of(h)?, h))).collect();
            in_files.sort_by_key(|(f, h)| (doc.position[*f], *f, h.line, h.start));
            for (f, h) in in_files {
                if per_file.last().is_none_or(|p| p.0 != f as u32) {
                    let numbers = doc.lines_of(f).map(|l| (if base { doc.diff.lines[l as usize].old_no } else { doc.diff.lines[l as usize].new_no }, l));
                    lines = numbers.filter(|(no, _)| *no > 0).collect();
                    per_file.push((f as u32, Vec::new()));
                }
                // Edited since: its line says something else.
                if let Some(&line) = lines.get(&h.line).filter(|&&l| doc.diff.line_text(&doc.diff.lines[l as usize]) == h.text.trim_end_matches('\r')) {
                    per_file.last_mut().expect("just added").1.push(Match { line, start: h.start as u32, end: h.end as u32 });
                }
            }
            per_file.retain(|p| !p.1.is_empty());
            list.marks = SearchResult::of(per_file);
        }
        list
    }

    // ---- going through it --------------------------------------------------------------

    pub fn step_found(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.found_looking() {
            self.finder.pending_step = Some(forward);
            return;
        }
        let Some(list) = self.list().filter(|l| !l.hits.is_empty()) else { return };
        let next = match list.current {
            // The first is the first use, not where it is defined.
            None if forward => list.definitions.min(list.hits.len() - 1),
            current => crate::review::step(current, forward, list.hits.len()),
        };
        self.select_found(next, cx);
    }

    fn step_when_ready(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope() == scope && let Some(forward) = self.finder.pending_step.take() {
            self.step_found(forward, cx);
        }
    }

    pub fn select_found(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(list) = self.list_mut() else { return };
        let Some(to) = list.hits.get(ix).map(|h| spot_of(h, &list.version)) else { return };
        let rev = list.rev.clone();
        (list.current, list.stepped) = (Some(ix), true);
        self.finder.cancel_step();
        self.reveal_found();
        cx.emit(ReviewEvent::Go { to, rev, beside: true });
        cx.notify();
    }

    /// Scrolls the list so that its current hit is in view.
    fn reveal_found(&mut self) {
        let Some(list) = self.list() else { return };
        let Some(row) = list.current.and_then(|i| list.rows.iter().position(|r| *r == Row::Hit(i))) else { return };
        let (top, height) = (list.layout.top(row), list.layout.height(row));
        let y = f32::from(-self.side_scroll.offset().y);
        let h = f32::from(self.side_scroll.bounds().size.height).max(1.);
        if top < y || top + height > y + h {
            self.side_scroll.set_offset(point(px(0.), px(-(top - h / 2.).max(0.))));
        }
    }

    /// What was found, in short.
    pub fn found_summary(&self) -> SharedString {
        self.list().map(List::summary).unwrap_or_default()
    }

    pub fn render_found(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = self.list() else { return div().flex_1().into_any_element() };
        if let Progress::Note(note) = &list.progress {
            return div().p(px(10.)).text_size(tx(12.5)).text_color(c(FG_FAINT)).child(note.clone()).into_any_element();
        }
        let mono = font(MONO_FONT);
        let status = |file: Option<usize>| -> Option<FileStatus> { Some(self.doc.as_ref()?.diff.files.get(file?)?.status) };
        let row_el = |ix: usize| -> AnyElement {
            match &list.rows[ix] {
                Row::Section(title, n) => div()
                    .size_full()
                    .flex()
                    .items_end()
                    .pb(px(4.))
                    .px(px(8.))
                    .text_size(tx(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG_DIM))
                    .child(div().flex_1().child(*title))
                    .when(*n > 0, |d| d.child(count(*n, false)))
                    .into_any_element(),
                Row::File { path, file, hits, first } => {
                    let first = *first;
                    let row = path_row(crate::diff_pane::eid("found-file", ix), status(*file), path, if first < list.definitions { 0 } else { *hits })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_found(first, cx)));
                    let menu = crate::review::MenuTarget::Dir { path: path.clone() };
                    crate::menus::menu_row(div().pt(px(4.)).size_full().child(row).into_any_element(), menu, cx)
                }
                Row::Hit(i) => {
                    let i = *i;
                    let h = &list.hits[i];
                    let at = Match { line: 0, start: h.start as u32, end: h.end as u32 };
                    let (shown, runs) = excerpt(&h.text, &[at], &at, &mono);
                    let row = hit_row(crate::diff_pane::eid("found-hit", ix), h.line, None, shown, runs, list.current == Some(i))
                        .debug_selector(move || format!("found-{i}"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_found(i, cx)));
                    crate::menus::menu_row(row.into_any_element(), crate::review::MenuTarget::Dir { path: h.path.clone() }, cx)
                }
            }
        };
        self.with_list_menu(self.side_list(&list.layout, row_el, cx), cx).into_any_element()
    }

    /// Diff | Repository | References, under the search field.
    pub fn render_scopes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shows = if self.file.is_some() { true } else { self.panel == Panel::Files && (self.showing_results() || self.finder.scope != Scope::Diff) };
        if !shows {
            return None;
        }
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let seg = |id: &'static str, label: &'static str, share: f32, scope: Scope, enabled: bool| {
            let on = self.scope() == scope;
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .map(|mut d| {
                    d.style().flex_grow = Some(share);
                    d
                })
                .flex_basis(px(0.))
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .glass_segment(on)
                .text_size(tx(if narrow { 10.5 } else { 12. }))
                .text_color(c(if on { FG_ON } else { FG_MUTED }))
                .when(!enabled, |d| d.opacity(0.4))
                // The field keeps the keys.
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .when(enabled && !on, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_scope(scope, window, cx)))
                })
                .child(label)
        };
        let references = self.scope() == Scope::References || self.references_name().is_some_and(|n| self.knows(&n.spot.path, cx));
        Some(
            div()
                .flex()
                .gap(px(2.))
                .p(px(2.))
                .glass_track()
                .child(seg("scope-diff", "Diff", 0.8, Scope::Diff, self.file.is_none()))
                .child(seg("scope-repository", "Repository", 1.1, Scope::Repository, true))
                .child(seg("scope-references", "References", 1.1, Scope::References, references))
                .into_any_element(),
        )
    }
}

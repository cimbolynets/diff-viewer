//! What the side panel's search finds outside the diff: where a name is used, and text in the whole
//! repository. Both are of one version of it, and the hits in files of the diff come first.

use crate::commits_view::Panel;
use crate::file_filter::FileFilter;
use crate::file_tab::Version;
use crate::navigation::{Locations, Name, spot_of};
use crate::review::{Review, ReviewEvent, count};
use crate::side_panel::{excerpt, hit_row, path_row};
use crate::theme::*;
use crate::vlist::{At, Layout, Wanted};
use crate::ui::{equal, heading, segment, segments};
use dv_core::Match;
use dv_core::doc::fmt_thousands;
use dv_core::model::FileStatus;
use dv_core::search::{SearchResult, literal, matcher};
use dv_core::snapshot::{Occurrences, occurrences};
use dv_navigation::{Action, Backend, Hit};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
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
    /// Several possible definitions of a name.
    Definitions,
    /// Where one name is used, whatever else is called the same.
    References,
}

#[derive(Clone, Debug, PartialEq)]
enum Progress {
    /// By a language server or the compiler, if that is what is asked.
    Looking(Option<Backend>),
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
            Progress::Looking(_) => return "…".into(),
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
    /// The files it is searched in.
    filter: FileFilter,
    /// The document and the last read of the working tree.
    serial: (u64, u64),
}

#[derive(Default)]
pub struct Finder {
    scope: Scope,
    /// Where a changed text is searched for while references are listed.
    text_scope: Scope,
    /// The name whose definitions or references are listed.
    of: Option<Name>,
    locations: Option<List>,
    /// Last worktree refresh included in the references.
    asked_for: u64,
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

    /// Whether this has a list of definitions or references, also while its field searches for text.
    pub fn owns_locations(&self) -> bool {
        self.finder.of.is_some()
    }

    /// The review whose list shows beside this file: what it was gone to from, while that lists
    /// what was found. Without one there is the explorer.
    pub fn list_beside(&self, cx: &gpui::App) -> Option<Entity<Review>> {
        let list = if self.has_panel { self.lists.clone().or_else(|| self.diff_of(cx)) } else { None };
        list.filter(|l| l.read(cx).showing_results())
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

    /// Does `f` with the review whose side panel shows here, and shows it: that of the list a file
    /// was gone to from, while it is there.
    pub fn with_panel(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Review, &mut Window, &mut Context<Review>)) {
        crate::ui::set_panels(cx, |p| p.side_open = true);
        match self.list_beside(cx) {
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
            Scope::Definitions | Scope::References => self.finder.locations.as_ref(),
        }
    }

    fn list_mut(&mut self) -> Option<&mut List> {
        match self.scope() {
            Scope::Diff => None,
            Scope::Repository => self.finder.repository.as_mut(),
            Scope::Definitions | Scope::References => self.finder.locations.as_mut(),
        }
    }

    /// Whether the side panel lists what was found outside the diff too.
    pub fn lists_found(&self) -> bool {
        self.scope() != Scope::Diff && self.showing_results()
    }

    pub fn found_looking(&self) -> bool {
        self.list().is_some_and(|l| matches!(l.progress, Progress::Looking(_)))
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
            return self.find_references(name, cx);
        }
        self.finder.text_scope = scope;
        self.set_scope(scope, window, cx);
        self.search_found(cx);
    }

    fn set_scope(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_step();
        self.finder.scope = scope;
        self.results_serial += 1;
        self.side_scroll.to_top();
        let placeholder = if scope == Scope::Diff { "Search diff" } else { "Search repository" };
        self.search_input.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        cx.notify();
    }

    /// The query or its options changed: the diff is searched again, and the repository if that is
    /// the scope.
    pub fn query_changed(&mut self, cx: &mut Context<Self>) {
        self.finder.cancel_step();
        self.rerun_search(cx);
        self.rerun_commit_search(cx);
        if matches!(self.finder.scope, Scope::References | Scope::Definitions) {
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
        let field = self.list_beside(cx).map_or_else(|| self.search_input.clone(), |d| d.read(cx).search_input.clone());
        crate::file_filter::focus_whole(&field, window, cx);
    }

    // ---- finding -----------------------------------------------------------------------

    /// Searches the repository if that is the scope and it wasn't for this yet. What was found
    /// before stays until then.
    fn search_found(&mut self, cx: &mut Context<Self>) {
        if self.scope() != Scope::Repository {
            return;
        }
        let Some(version) = self.version(false) else {
            // Nothing to search: what was found, or is on its way, is of what was there before.
            if self.finder.searched.take().is_some() || self.finder.repository.is_some() {
                self.finder.cancel_step();
                self.finder.searches += 1;
                self.finder.wanted.store(false, Relaxed);
                self.finder.repository = None;
                cx.notify();
            }
            return;
        };
        let o = self.search_opts;
        let rev = self.read_rev(&version);
        let serial = (self.shown.serial, if rev.is_none() { self.finder.refreshes } else { 0 });
        let search = Searched { query: self.query.clone(), case_sensitive: o.case_sensitive, regex: o.regex, rev: rev.clone(), filter: self.filter.clone(), serial };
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
        self.finder.repository.get_or_insert_with(|| List::new(version.clone(), rev.clone(), Progress::Looking(None))).progress = Progress::Looking(None);
        let (token, wanted, repo) = (self.finder.searches, self.finder.wanted.clone(), self.repo.clone());
        // A renamed file is found by either name, as in the diff.
        let changed = self.shown.doc.iter().flat_map(|d| &d.diff.files).filter(|f| f.old_path.is_some() && f.old_path != f.new_path);
        let renamed: HashMap<String, bool> = changed.filter_map(|f| Some((f.new_path.clone()?, self.filter.shows(f)))).collect();
        let filter = self.filter.clone();
        let include = move |path: &str| renamed.get(path).copied().unwrap_or_else(|| filter.shows_path(path));
        cx.spawn(async move |this, cx| {
            if !again {
                cx.background_executor().timer(PAUSE).await;
            }
            if !wanted.load(Relaxed) {
                return;
            }
            let found = cx.background_executor().spawn(async move { occurrences(&repo, rev.as_deref(), &re, false, LIMIT, include, || wanted.load(Relaxed)) }).await;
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

    /// The tab owns both the source and its list. Set the scope before filling the field so
    /// that this never kicks off a repository text search.
    pub fn list_locations(&mut self, name: &Name, locations: &Locations, window: &mut Window, cx: &mut Context<Self>) {
        let scope = match locations {
            Locations::References(_) => Scope::References,
            Locations::Definitions(_) => Scope::Definitions,
        };
        self.finder.of = Some(name.clone());
        self.set_scope(scope, window, cx);
        self.set_query_text(&literal(name.symbol(), self.search_opts), window, cx);
        match locations {
            Locations::References(backend) => self.ask_locations(name.clone(), backend.clone(), window, cx),
            Locations::Definitions(results) => {
                self.show_locations(name, scope, Ok(results.clone()), cx);
            }
        }
    }

    fn ask_locations(&mut self, name: Name, backend: Backend, window: &mut Window, cx: &mut Context<Self>) {
        self.finder.asked += 1;
        self.finder.asked_for = self.finder.refreshes;
        self.finder.of = Some(name.clone());
        let list = self.finder.locations.get_or_insert_with(|| List::new(name.spot.version.clone(), name.rev.clone(), Progress::Looking(None)));
        list.progress = Progress::Looking(Some(backend.clone()));
        let token = self.finder.asked;
        let scope = self.scope();
        let action = if scope == Scope::Definitions { Action::Definition } else { Action::References };
        self.look_up(backend, &name.clone(), action, window, cx, move |this, found, _, cx| {
            if this.finder.asked == token {
                this.show_locations(&name, scope, found.map(|a| a.results), cx);
            }
        });
    }

    fn show_locations(&mut self, name: &Name, scope: Scope, found: Result<dv_navigation::Results, crate::navigation::Failed>, cx: &mut Context<Self>) {
        let mut list = List::new(name.spot.version.clone(), name.rev.clone(), Progress::Ready);
        match found {
            Ok(results) => {
                // In References only the uses count. In Definitions every hit is a destination.
                if scope == Scope::References {
                    list.definitions = results.definitions.len();
                }
                list.hits = results.definitions.into_iter().chain(results.references).collect();
                (list.more, list.incomplete) = (results.more, results.incomplete);
                if list.hits.is_empty() {
                    list.progress = Progress::Note(results.note.map_or_else(|| "No matches".to_owned(), |n| n.to_string()).into());
                }
            }
            Err(failed) => list.progress = Progress::Note(failed.failure.why.into()),
        }
        let spot = self.nav.landed.as_ref().unwrap_or(&name.spot);
        list.current = list.hits.iter().position(|h| {
            h.path == spot.path && h.line == spot.line && (h.start..h.end).contains(&spot.range.start)
        });
        self.put_list(list, None, scope);
        self.step_when_ready(scope, cx);
        self.reveal_found();
        cx.notify();
    }

    /// Takes `list` as what `scope` found, with the current hit of `old`.
    fn put_list(&mut self, mut list: List, old: Option<List>, scope: Scope) {
        if let Some(old) = old {
            if let Some(hit) = old.current.and_then(|c| old.hits.get(c)) {
                list.current = list.hits.iter().position(|h| h == hit);
                list.stepped = old.stepped;
            }
        } else if scope == self.scope() && list.current.is_none() {
            self.side_scroll.to_top();
        }
        let list = self.grouped(list);
        match scope {
            Scope::Definitions | Scope::References => self.finder.locations = Some(list),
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
        if matches!(scope, Scope::Definitions | Scope::References)
            && !self.reading_file
            && let Some(mut name) = self.finder.of.clone()
            && (self.read_rev(&name.spot.version) != name.rev
                || name.rev.is_none() && self.finder.asked_for != self.finder.refreshes)
            && let Some(backend) = self.backend_of(&name, cx)
        {
            name.rev = self.read_rev(&name.spot.version);
            self.ask_locations(name, backend, window, cx);
        }
        let now = self.shown.doc.as_ref().map(|d| (self.shown.serial, d.diff.lines.len()));
        if self.list().is_some_and(|l| l.grouped != now) {
            let list = match scope {
                Scope::Definitions | Scope::References => self.finder.locations.take(),
                _ => self.finder.repository.take(),
            };
            let list = list.map(|l| self.grouped(l));
            match scope {
                Scope::Definitions | Scope::References => self.finder.locations = list,
                _ => self.finder.repository = list,
            }
            self.results_serial += 1;
        }
    }

    /// `list` in the order it is shown in, with the rows for that.
    fn grouped(&self, mut list: List) -> List {
        list.grouped = self.shown.doc.as_ref().map(|d| (self.shown.serial, d.diff.lines.len()));
        let base = self.side_of(&list.version);
        let doc = self.shown.doc.as_ref().filter(|_| base.is_some());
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
        add("Definition", 0..definitions, 0, true);
        add(if self.file.is_some() { "In this file" } else { "In this diff" }, definitions..definitions + in_diff, in_diff, true);
        add("Elsewhere", definitions + in_diff..end, end - definitions - in_diff, definitions + in_diff > 0);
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
        self.side_scroll.show(Wanted { top: list.layout.top(row), bottom: list.layout.top(row + 1), at: At::Down(0.5) });
    }

    /// What was found, in short.
    pub fn found_summary(&self) -> SharedString {
        self.list().map(List::summary).unwrap_or_default()
    }

    pub fn render_found(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = self.list() else { return div().flex_1().into_any_element() };
        if let Progress::Note(note) = &list.progress {
            return crate::ui::note(note.clone()).into_any_element();
        }
        if let Progress::Looking(asked) = &list.progress
            && list.rows.is_empty()
        {
            let busy = asked.as_ref().and_then(crate::navigation::progress);
            return crate::ui::busy_note("found-loading", busy.unwrap_or_else(|| "Searching…".into())).into_any_element();
        }
        let mono = code_font();
        let diff = self.shown.doc.as_ref().filter(|_| self.file.is_none());
        let status = |file: Option<usize>| -> Option<FileStatus> { Some(diff?.diff.files.get(file?)?.status) };
        let row_el = |ix: usize| -> AnyElement {
            match &list.rows[ix] {
                Row::Section(title, n) => div()
                    .size_full()
                    .flex()
                    .items_end()
                    .pb(px(4.))
                    .px(px(8.))
                    .text_size(tx(SECONDARY))
                    .text_color(c(FG_DIM))
                    .child(heading(*title).flex_1())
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
        self.with_list_menu(self.side_list(&list.layout, row_el, window, cx), cx).into_any_element()
    }

    /// Diff | Repository | References, under the search field.
    pub fn render_scopes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.scope() == Scope::Definitions {
            return None;
        }
        let shows = if self.file.is_some() { self.showing_results() } else { self.panel == Panel::Files && (self.showing_results() || self.finder.scope != Scope::Diff) };
        if !shows {
            return None;
        }
        let narrow = crate::ui::panels(cx).side_w < ux(270.);
        let seg = |id: &'static str, label: &'static str, scope: Scope, enabled: bool| {
            let on = self.scope() == scope;
            equal(segment(id, label, on, enabled))
                .debug_selector(move || id.to_owned())
                .when(narrow, |d| d.text_size(tx(SMALL)))
                // The field keeps the keys.
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .when(enabled && !on, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_scope(scope, window, cx))))
        };
        let references = self.scope() == Scope::References || self.references_name().is_some_and(|n| self.knows(&n.spot.path, cx));
        Some(
            segments()
                .child(seg("scope-diff", "Diff", Scope::Diff, self.file.is_none()))
                .child(seg("scope-repository", "Repository", Scope::Repository, true))
                .child(seg("scope-references", "References", Scope::References, references))
                .into_any_element(),
        )
    }
}

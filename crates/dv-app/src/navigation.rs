//! Code navigation: the name that ⌘ points at or that a key asks about, where it is defined, and
//! going there. What is known about a name shows beside it (`beside.rs`); where it is used, in the
//! side panel (`found.rs`).

use crate::file_tab::Version;
use crate::language_servers::{self as servers, State};
use crate::persist::Definitions;
use crate::review::{Review, ReviewEvent};
use crate::selection::{SelSide, TextPos, row_text};
use crate::theme::*;
use dv_core::doc::NO_ROW;
use dv_core::highlight::Style;
use dv_core::{DiffDocument, Repo, RowKind};
use dv_navigation::servers::Known;
use dv_navigation::{Action, Backend, Failure, Hit, Note, Request, Results};
use gpui::{Context, Pixels, Point, SharedString, Window, px};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the pointer rests on a name before it is looked up: on its way it passes over others.
const REST: Duration = Duration::from_millis(150);
/// And before what was found shows.
const PEEK: Duration = Duration::from_millis(450);
/// A lookup that is over by then shows nothing while it runs.
const SOON: Duration = Duration::from_millis(250);
/// How long what shows beside a name waits for the pointer that left it: it may be on its way
/// there, and cross other names, or have missed it by a little.
const GRACE: Duration = Duration::from_millis(200);
/// How often what a lookup is busy with is drawn again.
const TICK: Duration = Duration::from_millis(100);
/// Lines of a definition shown beside a name, with the comment over it: all of them, up to this
/// many.
const PEEK_MOST: u32 = 500;
const PEEK_COMMENT: u32 = 4;
/// Longer files are shown plain there.
const PEEK_HIGHLIGHT: u32 = 20_000;

/// A place in a version of the repository: some characters of a line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub version: Version,
    pub path: String,
    /// One-based.
    pub line: u32,
    pub range: Range<usize>,
    /// The line when the place was found, without its end.
    pub text: SharedString,
}

/// A name in a line that is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub spot: Spot,
    /// What its version was read as: a branch may have moved since.
    pub rev: Option<String>,
}

impl Name {
    pub fn symbol(&self) -> &str {
        self.spot.text.get(self.spot.range.clone()).unwrap_or_default()
    }

    /// Whether `hit` is this name itself: it is where it is defined.
    pub(crate) fn is_at(&self, hit: &Hit) -> bool {
        hit.path == self.spot.path && hit.line == self.spot.line && (hit.start..hit.end).contains(&self.spot.range.start)
    }
}

/// The start of a definition, to show beside a name.
#[derive(Clone)]
pub struct Peek {
    pub doc: Arc<DiffDocument>,
    /// Of its lines, from 0.
    pub lines: Range<u32>,
    /// One-based line numbers in the preview that the comparison added.
    pub added: Vec<u32>,
}

#[derive(Clone)]
pub struct Answer {
    pub results: Results,
    pub peek: Option<Peek>,
}

/// Multiple definitions are already known. References load in the new tab.
pub enum Locations {
    Definitions(Results),
    References(Backend),
}

/// A language server that isn't there yet, and how far it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub server: Known,
    pub state: State,
}

/// A lookup that gave no answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub backend: Backend,
    pub failure: Failure,
}

/// The language that `backend` answers for, and the program that does.
pub fn names_of(backend: &Backend) -> (SharedString, SharedString) {
    match backend {
        Backend::TypeScript => ("TypeScript".into(), "".into()),
        Backend::Local(server) => (title(&server.language), server.command.rsplit('/').next().unwrap_or_default().to_owned().into()),
    }
}

/// What `backend` is busy with, for whoever waits for its answer.
pub fn progress(backend: &Backend) -> Option<SharedString> {
    let busy = dv_navigation::progress(backend)?;
    Some(format!("{} · {busy}", names_of(backend).1).into())
}

/// How the names in a file are looked up.
enum Way {
    Ask(Backend),
    /// Once it is known whether the server is there.
    Wait,
    Needs(Need),
    /// Nothing knows the language, or it is turned off.
    Never,
    /// No server runs in the repository.
    Off,
}

/// What shows beside a name.
#[derive(Clone)]
pub enum Shows {
    /// It wasn't looked up, or not yet.
    Nothing,
    /// What is asked, once that is known.
    Looking(Option<Backend>),
    Answer(Answer),
    /// A few words, and whether to offer the text search.
    Note(SharedString, bool),
    Failed(Failed),
    Needs(Need),
}

#[derive(Clone)]
pub struct Beside {
    pub name: Name,
    pub shows: Shows,
    /// Until it is dismissed, rather than while the pointer is on the name.
    pub stays: bool,
    /// A click asked: the definition is gone to once it is found.
    pub goes: bool,
    /// The pointer rested on the name long enough for it to show.
    pub visible: bool,
    /// ⌘ is held over the name: it is a link, which a click goes to the definition of.
    pub link: bool,
    pub view: PeekView,
}

/// The card of a definition as it is used: where it was drawn, scrolled, its text selected.
#[derive(Clone, Default)]
pub struct PeekView {
    pub scroll: gpui::UniformListScrollHandle,
    /// The card, and its lines, as drawn.
    pub card_at: crate::ui::Bounds,
    pub code_at: crate::ui::Bounds,
    /// From where a drag over its text began to where it is.
    pub sel: Option<(PeekPos, PeekPos)>,
    selecting: bool,
    /// The pointer is on it.
    on_card: bool,
    pub code: crate::sideways::Sideways,
    /// A press on it is held: it stays, wherever the pointer goes, till let go.
    held: bool,
}

/// A place in the text of a definition's card: a line of it (from 0), and a byte offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PeekPos {
    pub line: u32,
    pub offset: u32,
}

/// What `sel` covers of `line` (`len` long) of a card's text.
pub fn selected_in(sel: Option<(PeekPos, PeekPos)>, line: u32, len: usize) -> Option<Range<u32>> {
    let (a, b) = sel?;
    let (s, e) = if a <= b { (a, b) } else { (b, a) };
    if s == e || line < s.line || line > e.line {
        return None;
    }
    let from = if line == s.line { s.offset.min(len as u32) } else { 0 };
    let to = if line == e.line { e.offset.min(len as u32) } else { len as u32 };
    Some(from..to.max(from))
}

#[derive(Default)]
pub struct Navigation {
    pub beside: Option<Beside>,
    /// The name last gone to, outlined until something else is done.
    pub landed: Option<Spot>,
    /// Where the pointer is over the code, unless something was gone to since it moved.
    pointer: Option<Point<Pixels>>,
    /// Only the latest lookup counts.
    asked: u64,
    /// Asked for, until a server is there for it.
    waiting: Option<(Name, Action)>,
    /// Something was asked for before the repository was read, which says whether servers run in it.
    early: std::cell::Cell<bool>,
    /// It is drawn again and again meanwhile.
    ticks: bool,
    leaving: Option<Leaving>,
}

/// The pointer left the card that shows, and its name.
struct Leaving {
    /// Which card it is: `asked` as it was then.
    asked: u64,
    /// The other name the pointer is over, whether as a link, and since when.
    over: Option<(Name, bool, Instant)>,
    _hides: gpui::Task<()>,
}

/// When the definition of a name shows beside it.
fn shown_how(cx: &gpui::App) -> Definitions {
    cx.try_global::<crate::persist::Settings>().map_or_else(Definitions::default, |s| s.navigation.definitions)
}

/// The name at `offset` of `text`: not a number. `dollar`: in names, as in JavaScript.
fn identifier_at(text: &str, offset: usize, dollar: bool) -> Option<Range<usize>> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || dollar && c == '$' || crate::wrap::char_cols(c) == 0;
    let offset = text.floor_char_boundary(offset);
    let before: usize = text[..offset].chars().rev().take_while(|&c| part(c)).map(char::len_utf8).sum();
    let after: usize = text[offset..].chars().take_while(|&c| part(c)).map(char::len_utf8).sum();
    let name = offset - before..offset + after;
    text[name.clone()].chars().next().filter(|c| !c.is_numeric() && crate::wrap::char_cols(*c) > 0)?;
    Some(name)
}

/// Whether `line`, indented as the definition it comes after (`above`), is still part of it: it
/// closes a list or the body, or opens the body. A block after a finished statement is not its body.
fn goes_on(line: &str, above: &[&str]) -> bool {
    let (line, last) = (line.trim(), above.last().map_or("", |l| l.trim_end()));
    let opens = line.starts_with('{') || line == "where" || line.starts_with("where ");
    line.starts_with([')', ']', '}', '>']) || opens && !last.is_empty() && !last.ends_with([';', '}']) && !is_given(above)
}

/// Whether `head` is of a name that is given a value which ends there. In languages without `;`,
/// a block after that is another statement.
fn is_given(head: &[&str]) -> bool {
    let (mut depth, mut value) = (0, None);
    let head = head.join("\n");
    let signs = head.as_bytes();
    for (i, &sign) in signs.iter().enumerate() {
        let (before, after) = (i.checked_sub(1).map_or(b' ', |i| signs[i]), signs.get(i + 1).copied().unwrap_or(b' '));
        match sign {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'>' if before != b'=' && before != b'-' => depth -= 1,
            b'=' if depth == 0 && value.is_none() && !b"=!<>".contains(&before) && !b"=>".contains(&after) => value = Some(i + 1),
            _ => {}
        }
    }
    let Some(value) = value.map(|at| head[at..].trim()) else { return false };
    let is_head = value.ends_with("=>") || value.starts_with('[') && value.ends_with(')') || ["func", "async func", "new ", "class"].iter().any(|word| value.starts_with(word));
    !value.is_empty() && !is_head
}

/// The lines of `text` (from 0) to show for the definition in line `at`: the end of the comment
/// over it, and down to where its block ends.
fn peek_lines(text: &[&str], at: u32) -> Range<u32> {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let line = |i: u32| text.get(i as usize).copied();
    let Some(own) = line(at) else { return at..at };
    let comment = |l: &str| ["//", "/*", "*", "#", "@", "\"\"\""].iter().any(|s| l.trim_start().starts_with(s));
    let above = (1..=at.min(PEEK_COMMENT)).take_while(|&k| line(at - k).is_some_and(comment)).count() as u32;
    let from = at - above;
    let mut to = at + 1;
    let mut last = to;
    while let Some(l) = line(to).filter(|_| to - from < PEEK_MOST) {
        if !l.trim().is_empty() {
            let deeper = indent(l) > indent(own);
            let level = indent(l) == indent(own);
            if !deeper && !(level && goes_on(l, &text[at as usize..to as usize])) {
                break;
            }
            last = to + 1;
        }
        to += 1;
    }
    from..last
}

impl Peek {
    fn read(repo: &Repo, rev: Option<&str>, hit: &Hit) -> Option<Peek> {
        let bytes = repo.read_file(rev, &hit.path).ok()??;
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
        let at = hit.line.checked_sub(1)?;
        if lines.get(at as usize).copied()? != hit.text.trim_end_matches('\r') {
            return None;
        }
        let range = peek_lines(&lines, at);
        if range.is_empty() {
            return None;
        }
        let mut doc = DiffDocument::of_file(&hit.path, &text);
        if range.end <= PEEK_HIGHLIGHT {
            doc.highlight_head(range.end);
        }
        (range.end as usize <= doc.diff.lines.len()).then(|| Peek { doc: Arc::new(doc), lines: range, added: Vec::new() })
    }

    fn mark_added(&mut self, review: &Review, version: &Version, path: &str) {
        self.added.clear();
        if review.side_of(version) != Some(false) {
            return;
        }
        let Some(file) = review.file_of(path, false) else { return };
        let doc = review.shown.doc.as_ref().unwrap();
        for no in self.lines.clone().map(|l| l + 1) {
            if let Some(l) = doc.line_numbered(file, false, no)
                && doc.diff.lines[l as usize].kind == dv_core::model::LineKind::Added
            {
                self.added.push(no);
            }
        }
    }
}

/// Looks a name up. Blocking.
fn answer(generation: dv_navigation::Generation, backend: Backend, mut req: Request, preview: bool) -> Result<Answer, Failure> {
    let repo = Repo::new(&req.root).offline();
    let mut verify = None;
    if let (Backend::Local(server), Some(rev)) = (&backend, &req.rev) {
        let commit = dv_core::repo::resolve(&repo, rev).map_err(|e| Failure::of(e.into()))?;
        let Some(commit) = commit.filter(|c| server.sees(&req.root, c).unwrap_or(false)) else {
            let results = Results::none(ONLY_HERE);
            return Ok(Answer { results, peek: None });
        };
        verify = Some((commit, req.path.clone(), req.line, req.text.clone()));
        req.rev = None;
    }
    let rev = req.rev.clone();
    #[cfg(all(test, feature = "dev-tools"))]
    let results = {
        // Each test has its own app and provider. Only the worker pool shares a generation.
        let _ = generation;
        dv_navigation::query_here(backend, req).map_err(Failure::of)?
    };
    #[cfg(not(all(test, feature = "dev-tools")))]
    let results = generation.query(backend, req).map_err(Failure::of)?;
    if let Some((commit, path, line, text)) = &verify
        && !same_files(&repo, commit, (path, *line, text), &results)
    {
        let results = Results::none(ONLY_HERE);
        return Ok(Answer { results, peek: None });
    }
    let first = results.definitions.first().filter(|_| preview && results.definitions.len() == 1);
    let rev = verify.as_ref().map(|(commit, ..)| commit).or(rev.as_ref());
    let peek = first.and_then(|d| Peek::read(&repo, rev.map(String::as_str), d));
    Ok(Answer { results, peek })
}

/// What to say of a name that has no definition here, for the reason `note`.
fn why_none(note: Option<Note>) -> Shows {
    let search = !matches!(note, Some(Note::Outside(_)));
    Shows::Note(note.map_or_else(|| "No definition found".into(), |n| n.to_string().into()), search)
}

/// Language servers read what is on disk.
const ONLY_HERE: &str = "Only in the working tree";

/// A server can point into files of any extension. Read each once, including ignored changes.
fn same_files(repo: &Repo, commit: &str, (path, no, text): (&str, u32, &str), results: &Results) -> bool {
    use dv_core::snapshot::Tree;
    if dv_core::repo::resolve(repo, "HEAD").ok().flatten().as_deref() != Some(commit) {
        return false;
    }
    let mut files = std::collections::HashMap::from([(path, vec![(no, text)])]);
    for h in results.definitions.iter().chain(&results.references) {
        files.entry(&h.path).or_default().push((h.line, &h.text));
    }
    let wanted = |p: &str| files.contains_key(p);
    let Ok(mut then) = Tree::open(repo, Some(commit), wanted) else { return false };
    let Ok(mut now) = Tree::open(repo, None, wanted) else { return false };
    for (path, hits) in files {
        let (Some(a), Some(b)) = (then.read(path), now.read(path)) else { return false };
        if a != b && !a.lines().eq(b.lines()) {
            return false;
        }
        let lines: Vec<_> = a.lines().collect();
        if hits.iter().any(|&(n, line)| lines.get(n as usize - 1) != Some(&line)) {
            return false;
        }
    }
    true
}

/// What a language is called.
pub fn title(language: &str) -> SharedString {
    if let Some(known) = Known::ALL.into_iter().find(|k| k.language() == language) {
        return known.title().into();
    }
    let mut chars = language.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default().into()
}

impl Review {
    // ---- names -------------------------------------------------------------------------

    /// The version and path that `side` of `row` is of, and its line there.
    fn line_version(&self, row: usize, side: SelSide) -> Option<(Version, String, u32, u32)> {
        let doc = self.shown.doc.as_ref()?;
        let r = doc.rows.get(row).filter(|r| r.kind == RowKind::Line)?;
        let file = &doc.diff.files[r.file as usize];
        let split = doc.split_file(r.file as usize);
        let index = if split && side == SelSide::New { r.right } else { r.index };
        let line = doc.diff.lines.get(index as usize).filter(|_| index != NO_ROW)?;
        let base = if split { side == SelSide::Old } else { line.new_no == 0 };
        let (path, no) = if base { (&file.old_path, line.old_no) } else { (&file.new_path, line.new_no) };
        Some((self.version(base)?, path.clone().filter(|_| no > 0)?, no, index))
    }

    /// The name at `offset` of `row`'s text on `side`.
    pub fn name_in(&self, row: usize, side: SelSide, offset: usize) -> Option<Name> {
        let doc = self.shown.doc.as_ref()?;
        let shown = row_text(doc, row, side)?;
        let (version, path, line, index) = self.line_version(row, side)?;
        let range = identifier_at(shown, offset, dv_navigation::bundled(&path))?;
        let rev = self.read_rev(&version);
        let text = doc.diff.line_text(&doc.diff.lines[index as usize]).to_owned().into();
        Some(Name { spot: Spot { version, path, line, range, text }, rev })
    }

    /// The name under window point `p`.
    pub fn name_at(&self, p: Point<Pixels>) -> Option<Name> {
        let b = self.diff_scroll.bounds();
        if !b.contains(&p) {
            return None;
        }
        let side = self.side_at(f32::from(p.x));
        let pos = self.pos_at(p, side, true)?;
        let name = self.name_in(pos.row as usize, side, pos.offset as usize)?;
        // A point past a line's end is nearest to its last name, but not on it.
        let (x, y) = (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y) + self.scroll_y());
        let on = self.boxes(pos.row as usize, side, &name.spot.range).iter().any(|b| (b.x..b.x + b.w).contains(&x) && (b.y..b.y + metrics().line_h).contains(&y));
        on.then_some(name)
    }

    /// The selected name, if that is what is selected.
    fn selected_name(&self) -> Option<Name> {
        let sel = self.shown.text_sel.filter(|s| !s.is_empty())?;
        let (TextPos { row, offset: start }, end) = sel.ordered();
        let name = self.name_in(row as usize, sel.side, start as usize)?;
        (end.row == row && name.spot.range == (start as usize..end.offset as usize)).then_some(name)
    }

    /// The name that a key is about: under the pointer, else selected, else the one gone to.
    fn name_meant(&self) -> Option<Name> {
        let landed = || {
            let spot = self.nav.landed.as_ref()?;
            self.row_of_spot(spot)?;
            let name = Name { rev: self.read_rev(&spot.version), spot: spot.clone() };
            is_name(&name).then_some(name)
        };
        self.nav.pointer.and_then(|p| self.name_at(p)).or_else(|| self.selected_name()).or_else(landed)
    }

    /// The row and side that show `spot`, if they do.
    pub fn row_of_spot(&self, spot: &Spot) -> Option<(usize, SelSide)> {
        let base = self.side_of(&spot.version)?;
        let doc = self.shown.doc.as_ref()?;
        let file = self.file_of(&spot.path, base)?;
        let line = doc.line_numbered(file, base, spot.line)?;
        if doc.diff.line_text(&doc.diff.lines[line as usize]) != spot.text.as_ref() {
            return None;
        }
        let row = doc.line_row(line)? as usize;
        Some((row, if !doc.split_file(file) { SelSide::Unified } else if base { SelSide::Old } else { SelSide::New }))
    }

    /// The files were read again: only names that are still where they were stay marked.
    pub fn keep_marks(&mut self, pending: bool) {
        if !pending && self.nav.landed.as_ref().is_some_and(|s| self.row_of_spot(s).is_none()) {
            self.nav.landed = None;
        }
        if self.nav.beside.as_ref().is_some_and(|b| self.row_of_spot(&b.name.spot).is_none()) {
            self.nav.beside = None;
            self.nav.waiting = None;
            self.nav.asked += 1;
        }
    }

    /// The document's line `no` of `file`, on its old (`base`) or new side.
    pub fn line_numbered(&self, file: usize, base: bool, no: u32) -> Option<u32> {
        self.shown.doc.as_ref()?.line_numbered(file, base, no)
    }

    /// Recompute the few preview colours when the answer or the diff changes.
    pub fn mark_preview(&mut self) {
        if let Some(mut beside) = self.nav.beside.take() {
            if let Shows::Answer(a) = &mut beside.shows
                && let (Some(peek), Some(hit)) = (&mut a.peek, a.results.definitions.first())
            {
                peek.mark_added(self, &beside.name.spot.version, &hit.path);
            }
            self.nav.beside = Some(beside);
        }
    }

    /// Which side of what is shown `version` is: the old one (`true`), the new one, or none.
    pub fn side_of(&self, version: &Version) -> Option<bool> {
        [false, true].into_iter().find(|&base| self.version(base).is_some_and(|v| v.rev == version.rev))
    }

    /// The file that is at `path` on the old (`base`) or new side.
    pub fn file_of(&self, path: &str, base: bool) -> Option<usize> {
        let on_side = |f: &dv_core::model::FileDiff| if base { f.old_path.as_deref() == Some(path) } else { f.new_path.as_deref() == Some(path) };
        self.shown.doc.as_ref()?.diff.files.iter().position(on_side)
    }

    /// Whether `spot` is in a file shown here.
    pub fn shows_spot(&self, spot: &Spot) -> bool {
        match &self.file {
            Some(f) => f.path == spot.path && f.version.rev == spot.version.rev,
            None => self.side_of(&spot.version).and_then(|base| self.file_of(&spot.path, base)).is_some_and(|f| !self.shown.doc.as_ref().is_some_and(|d| d.diff.files[f].binary)),
        }
    }

    // ---- looking up --------------------------------------------------------------------

    fn way(&self, path: &str, cx: &mut Context<Self>) -> Way {
        let s = crate::settings::settings(cx).navigation;
        if dv_navigation::bundled(path) && s.is_on(crate::persist::Navigation::TYPESCRIPT) {
            return Way::Ask(Backend::TypeScript);
        }
        let own = s.servers.iter().find(|o| o.matches(path) && s.is_on(&o.language));
        let known = Known::of(path).filter(|k| own.is_none() && s.is_on(k.language()));
        if own.is_none() && known.is_none() {
            return Way::Never;
        }
        let Some(info) = &self.info else {
            self.nav.early.set(true);
            return Way::Wait;
        };
        if !s.runs_in(&info.main_root) {
            return Way::Off;
        }
        if let Some(own) = own {
            return Way::Ask(Backend::Local(own.clone()));
        }
        let Some(known) = known else { return Way::Never };
        servers::look(cx);
        match servers::state(known, cx) {
            State::Unknown => Way::Wait,
            state => match servers::server(known, cx) {
                Some(server) => Way::Ask(Backend::Local(server)),
                None => Way::Needs(Need { server: known, state }),
            },
        }
    }

    /// What can be asked about `name`, if it can right now.
    pub fn backend_of(&self, name: &Name, cx: &mut Context<Self>) -> Option<Backend> {
        if let Way::Ask(backend) = self.way(&name.spot.path, cx) { Some(backend) } else { None }
    }

    /// Whether what `name` is is known in a moment: a language server may have a project to read.
    pub fn known_soon(&self, name: &Name) -> bool {
        dv_navigation::bundled(&name.spot.path)
    }

    /// Whether names in `path` can be looked up, or could be.
    pub fn knows(&self, path: &str, cx: &gpui::App) -> bool {
        let none = crate::persist::Navigation::default();
        let s = cx.try_global::<crate::persist::Settings>().map_or(&none, |s| &s.navigation);
        if dv_navigation::bundled(path) && s.is_on(crate::persist::Navigation::TYPESCRIPT) {
            return true;
        }
        let served = s.servers.iter().any(|o| o.matches(path) && s.is_on(&o.language)) || Known::of(path).is_some_and(|k| s.is_on(k.language()));
        served && self.info.as_ref().is_none_or(|i| s.runs_in(&i.main_root))
    }

    fn request(&self, name: &Name, action: Action) -> Request {
        let spot = &name.spot;
        Request {
            root: self.root(),
            rev: name.rev.clone(),
            path: spot.path.clone(),
            line: spot.line,
            column: spot.range.start,
            text: spot.text.to_string(),
            symbol: name.symbol().to_owned(),
            action,
        }
    }

    /// The sources shown that the bundled compiler can read before it is asked about them, the one
    /// in view first. Enough of them to know their projects.
    #[cfg(any(not(test), feature = "dev-tools"))]
    pub fn preparation(&self, cx: &gpui::App) -> Option<dv_navigation::Preparation> {
        if !crate::settings::settings(cx).navigation.is_on(crate::persist::Navigation::TYPESCRIPT) {
            return None;
        }
        let (doc, version) = (self.shown.doc.as_ref()?, self.version(false)?);
        let files = self.current_file().into_iter().chain(doc.order.iter().map(|&f| f as usize));
        let sources = files.filter_map(|f| doc.diff.files[f].new_path.as_deref()).filter(|p| dv_navigation::bundled(p));
        let paths: Vec<_> = sources.take(500).map(str::to_owned).collect();
        (!paths.is_empty()).then(|| dv_navigation::Preparation { root: self.root(), rev: self.read_rev(&version), paths })
    }

    /// Looks `name` up in the background, then does `then` with the answer.
    pub fn look_up(
        &mut self,
        backend: Backend,
        name: &Name,
        action: Action,
        window: &Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<Answer, Failed>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let req = self.request(name, action);
        let generation = dv_navigation::Generation::current();
        let preview = self.nav.beside.as_ref().is_some_and(|b| b.name == *name && !b.goes);
        let asked = backend.clone();
        let looked = cx.background_executor().spawn(async move { answer(generation, asked, req, preview) });
        cx.spawn_in(window, async move |this, cx| {
            let found = looked.await;
            crate::pause("lookup").await;
            this.update_in(cx, |this, window, cx| then(this, found.map_err(|failure| Failed { backend, failure }), window, cx)).ok();
        })
        .detach();
        self.tick(cx);
    }

    /// Draws again while something is being looked up, for what it is busy with.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.nav.ticks, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let goes_on = this.update(cx, |this, cx| {
                    cx.notify();
                    this.nav.ticks = matches!(&this.nav.beside, Some(Beside { shows: Shows::Looking(_), .. })) || this.found_looking();
                    this.nav.ticks
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    // ---- pointing ----------------------------------------------------------------------

    /// The pointer is at `p`, with ⌘ held or not (`link`). A name it rests on has its definition
    /// shown beside it; ⌘ makes the name a link.
    pub fn point(&mut self, p: Point<Pixels>, link: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.pointer = Some(p);
        if self.nav.beside.as_ref().is_some_and(|b| b.stays || b.view.held) {
            return;
        }
        let name = self.link_at(p, cx).filter(|_| link || shown_how(cx) == Definitions::Hover);
        if self.nav.beside.as_ref().map(|b| &b.name) == name.as_ref() {
            self.nav.leaving = None;
            if let Some(b) = self.nav.beside.as_mut().filter(|b| b.link != link) {
                b.link = link;
                cx.notify();
            }
            return;
        }
        if self.card_drawn() {
            if let Some(b) = self.nav.beside.as_mut().filter(|b| b.link) {
                b.link = false;
                cx.notify();
            }
            // On the way from the name to its card, and on that, the card stays.
            if self.on_way_to_card(p) {
                self.nav.leaving = None;
            } else {
                self.hide_soon(name.map(|name| (name, link)), window, cx);
            }
            return;
        }
        self.rest_on(name, link, Duration::ZERO, window, cx);
    }

    /// The pointer is over `name`, and has been for `rested`. Each name is rested on: passing over
    /// names shows nothing.
    fn rest_on(&mut self, name: Option<Name>, link: bool, rested: Duration, window: &mut Window, cx: &mut Context<Self>) {
        // A pending hover has nothing on screen yet. Replace the lookup and its
        // timers, repainting only for a link or to remove something already drawn.
        let redraw = self.nav.beside.as_ref().is_some_and(|b| b.visible || b.link) || (link && name.is_some());
        self.nav.asked += 1;
        self.nav.beside = name.map(|name| Beside { name, shows: Shows::Nothing, stays: false, goes: false, visible: false, link, view: PeekView::default() });
        if redraw {
            cx.notify();
        }
        if self.nav.beside.is_none() {
            return;
        }
        // It is a link all the same, and looked up for a click.
        if shown_how(cx) != Definitions::Never {
            self.show_after(PEEK.saturating_sub(rested), cx);
        }
        let asked = self.nav.asked;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST.saturating_sub(rested)).await;
            this.update_in(cx, |this, window, cx| this.look_at_pointed(asked, window, cx)).ok();
        })
        .detach();
    }

    /// Whether the card beside a name is drawn.
    fn card_drawn(&self) -> bool {
        self.nav.beside.as_ref().is_some_and(|b| b.visible && b.view.card_at.get().is_some())
    }

    /// Whether `p` is on the card beside a name, or on the way there from the name: across the
    /// gap between them, as wide as the name where it starts and as the card where it ends.
    fn on_way_to_card(&self, p: Point<Pixels>) -> bool {
        let Some(b) = self.nav.beside.as_ref().filter(|b| b.visible) else { return false };
        let Some(card) = b.view.card_at.get() else { return false };
        if card.contains(&p) {
            return true;
        }
        let Some(name) = self.name_box(&b.name) else { return false };
        let (from, to) = if card.top() >= name.bottom() { (name.bottom(), card.top()) } else { (name.top(), card.bottom()) };
        if from == to || p.y < from.min(to) || p.y > from.max(to) {
            return false;
        }
        let t = (p.y - from) / (to - from);
        let (left, right) = (name.left() + (card.left() - name.left()) * t, name.right() + (card.right() - name.right()) * t);
        left <= p.x && p.x <= right
    }

    /// Where `name` is in the window.
    fn name_box(&self, name: &Name) -> Option<gpui::Bounds<Pixels>> {
        let (row, side) = self.row_of_spot(&name.spot)?;
        let at = *self.boxes(row, side, &name.spot.range).first()?;
        let origin = self.diff_scroll.bounds().origin + gpui::point(px(at.x), px(at.y - self.scroll_y()));
        Some(gpui::Bounds::new(origin, gpui::size(px(at.w), px(crate::theme::metrics().line_h))))
    }

    /// Takes the card that shows away in a moment, unless the pointer is back on its name, on
    /// its way there, or on the card by then. If not, the name it is `over` is next.
    fn hide_soon(&mut self, over: Option<(Name, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let asked = self.nav.asked;
        if let Some(leaving) = self.nav.leaving.as_mut().filter(|l| l.asked == asked) {
            let since = leaving.over.take();
            leaving.over = over.map(|(name, link)| {
                let since = since.filter(|(was, ..)| *was == name).map_or(now, |(.., since)| since);
                (name, link, since)
            });
            return;
        }
        let hides = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(GRACE).await;
            this.update_in(cx, |this, window, cx| {
                let Some(leaving) = this.nav.leaving.take_if(|l| l.asked == asked) else { return };
                if this.nav.asked != asked || this.nav.beside.as_ref().is_some_and(|b| b.stays || b.view.held) {
                    return;
                }
                let over = leaving.over.filter(|(name, ..)| this.row_of_spot(&name.spot).is_some());
                let rested = over.as_ref().map_or(Duration::ZERO, |&(.., since)| cx.background_executor().now().saturating_duration_since(since));
                let (name, link) = over.map_or((None, false), |(name, link, _)| (Some(name), link));
                this.rest_on(name, link, rested, window, cx);
            })
            .ok();
        });
        self.nav.leaving = Some(Leaving { asked, over: over.map(|(name, link)| (name, link, now)), _hides: hides });
    }

    /// The pointer left the code for `p`: onto the card beside a name, which takes it, or away.
    pub fn left_code(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.nav.beside.as_ref().is_some_and(|b| b.view.held || b.view.card_at.get().is_some_and(|c| c.contains(&p))) {
            return;
        }
        if !self.card_drawn() || self.nav.beside.as_ref().is_some_and(|b| b.stays) {
            return self.point_away(cx);
        }
        self.nav.pointer = None;
        self.hide_soon(None, window, cx);
    }

    /// The pointer is on the card beside a name, or left it for `p`: back over the code it is
    /// followed again; anywhere else the card goes in a moment.
    pub fn on_card(&mut self, over: bool, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.nav.beside.as_mut() {
            b.view.on_card = over;
            if b.view.held {
                return;
            }
        }
        if over {
            self.nav.leaving = None;
        } else if self.diff_scroll.bounds().contains(&p) {
            self.point(p, false, window, cx);
        } else {
            self.left_code(p, window, cx);
        }
    }

    /// A press in the code: what stayed beside a name goes, and so does a card that the pointer
    /// has left.
    pub fn press_code(&mut self, cx: &mut Context<Self>) {
        self.dismiss_beside(cx);
        if self.nav.leaving.take().is_some() {
            self.drop_peek(cx);
        }
    }

    // ---- the card's text -------------------------------------------------------------

    /// The definition whose lines the card beside a name shows.
    fn card_peek(&self) -> Option<&Peek> {
        match &self.nav.beside.as_ref()?.shows {
            Shows::Answer(a) if a.results.definitions.len() == 1 => a.peek.as_ref(),
            _ => None,
        }
    }

    /// The place in the card's text at `p`; with `inside`, only over its lines.
    fn card_pos(&self, p: Point<Pixels>, inside: bool) -> Option<PeekPos> {
        let view = &self.nav.beside.as_ref()?.view;
        let code = view.code_at.get().filter(|c| !inside || c.contains(&p))?;
        let peek = self.card_peek()?;
        let m = crate::theme::metrics();
        let scrolled = f32::from(view.scroll.0.borrow().base_handle.offset().y);
        let last = peek.lines.len().saturating_sub(1) as f32;
        let line = ((f32::from(p.y - code.top()) - scrolled) / m.line_h).floor().clamp(0., last) as u32;
        let text = peek.doc.display_text((peek.lines.start + line) as usize);
        let col = (f32::from(p.x - code.left()) - m.gutter_w - crate::beside::PEEK_GAP + view.code.x) / m.char_w;
        Some(PeekPos { line, offset: crate::selection::offset_at_col(text, col) as u32 })
    }

    /// A press on the card: over its lines it selects, a word with a double click and the line
    /// with a triple.
    pub fn card_press(&mut self, ev: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let at = self.card_pos(ev.position, true);
        let text = at.and_then(|at| self.card_peek().map(|p| p.doc.display_text((p.lines.start + at.line) as usize).to_owned()));
        let Some(b) = self.nav.beside.as_mut() else { return };
        b.view.sel = at.zip(text).map(|(at, text)| match ev.click_count {
            2 => {
                let word = crate::selection::word_at(&text, at.offset as usize);
                (PeekPos { offset: word.start as u32, ..at }, PeekPos { offset: word.end as u32, ..at })
            }
            n if n >= 3 => (PeekPos { offset: 0, ..at }, PeekPos { offset: text.len() as u32, ..at }),
            _ => (at, at),
        });
        b.view.selecting = b.view.sel.is_some() && ev.click_count == 1;
        // One selection at a time.
        self.clear_selection();
        cx.notify();
    }

    pub fn card_drag(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(head) = self.nav.beside.as_ref().filter(|b| b.view.selecting).and_then(|_| self.card_pos(p, false)) else { return };
        if let Some((_, h)) = self.nav.beside.as_mut().and_then(|b| b.view.sel.as_mut()).filter(|(_, h)| *h != head) {
            *h = head;
            cx.notify();
        }
    }

    /// A press anywhere on the card: it stays till let go.
    pub fn hold_card(&mut self) {
        if let Some(b) = self.nav.beside.as_mut() {
            b.view.held = true;
        }
    }

    /// The press on the card was let go at `p`, on it or off it; off it, the pointer left it.
    pub fn card_release(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.nav.beside.as_mut().filter(|b| b.view.held) else { return };
        (b.view.selecting, b.view.held) = (false, false);
        if !b.view.on_card {
            self.on_card(false, p, window, cx);
        }
    }

    /// The text selected in the card beside a name.
    pub fn card_selection_text(&self) -> Option<String> {
        let sel = self.nav.beside.as_ref()?.view.sel;
        let peek = self.card_peek()?;
        let (a, b) = sel?;
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        let lines: Vec<&str> = (s.line..=e.line)
            .filter_map(|l| {
                let text = peek.doc.display_text((peek.lines.start + l) as usize);
                selected_in(sel, l, text.len()).map(|r| &text[r.start as usize..r.end as usize])
            })
            .collect();
        (s != e).then(|| lines.join("\n"))
    }

    pub fn clear_card_selection(&mut self) {
        if let Some(b) = self.nav.beside.as_mut() {
            (b.view.sel, b.view.selecting) = (None, false);
        }
    }

    /// The name under `p`, if a click there with ⌘ goes to its definition.
    pub fn link_at(&self, p: Point<Pixels>, cx: &gpui::App) -> Option<Name> {
        self.name_at(p).filter(|n| self.may_be_link(n, cx))
    }

    /// Over something else than code.
    pub fn point_away(&mut self, cx: &mut Context<Self>) {
        self.nav.pointer = None;
        self.drop_peek(cx);
    }

    /// The code moved under the pointer.
    pub fn drop_peek(&mut self, cx: &mut Context<Self>) {
        if self.nav.beside.take_if(|b| !b.stays).is_some() {
            self.nav.asked += 1;
            cx.notify();
        }
    }

    /// Where the pointer was last, for a key that is pressed over the code.
    pub fn pointer(&self) -> Option<Point<Pixels>> {
        self.nav.pointer
    }

    fn style_of(&self, name: &Name) -> Option<Style> {
        let doc = self.shown.doc.as_ref()?;
        let base = self.side_of(&name.spot.version).unwrap_or(false);
        let line = self.line_numbered(self.file_of(&name.spot.path, base)?, base, name.spot.line)?;
        let at = name.spot.range.start as u32;
        doc.highlights.line(line as usize).iter().find(|s| (s.start..s.end).contains(&at)).map(|s| s.style)
    }

    /// Words in a string are names now and then: there is nothing to say of those that aren't.
    pub fn in_string(&self, name: &Name) -> bool {
        self.style_of(name) == Some(Style::String)
    }

    /// Not a keyword, nor in a comment; and something could know it.
    fn may_be_link(&self, name: &Name, cx: &gpui::App) -> bool {
        self.shown.doc.is_some() && !matches!(self.style_of(name), Some(Style::Keyword | Style::Comment)) && self.knows(&name.spot.path, cx)
    }

    /// Looks up the name that is pointed at, or that what stays is beside, for that to show.
    fn look_at_pointed(&mut self, asked: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.nav.beside.as_ref().filter(|b| self.nav.asked == asked && !b.goes).map(|b| b.name.clone()) else { return };
        let shows = match self.way(&name.spot.path, cx) {
            Way::Ask(backend) => {
                self.look_up(backend.clone(), &name.clone(), Action::Definition, window, cx, move |this, found, _, cx| {
                    if this.nav.asked == asked {
                        this.show_found(name, found, cx);
                    }
                });
                Shows::Looking(Some(backend))
            }
            Way::Wait => {
                self.tick(cx);
                Shows::Looking(None)
            }
            Way::Needs(need) => Shows::Needs(need),
            Way::Never | Way::Off => Shows::Nothing,
        };
        if let Some(beside) = self.nav.beside.as_mut() {
            beside.shows = shows;
            cx.notify();
        }
    }

    /// What was found for the name that `beside` is of.
    fn show_found(&mut self, name: Name, found: Result<Answer, Failed>, cx: &mut Context<Self>) {
        if self.nav.beside.as_ref().is_some_and(|b| b.goes) {
            return self.finish_definition(name, found, cx);
        }
        let shows = match found {
            Ok(a) if a.results.definitions.is_empty() => why_none(a.results.note),
            Ok(a) => Shows::Answer(a),
            Err(failed) => Shows::Failed(failed),
        };
        let word = matches!(shows, Shows::Note(_, true)) && self.in_string(&name);
        if let Some(beside) = self.nav.beside.as_mut() {
            beside.shows = if word && !beside.stays { Shows::Nothing } else { shows };
        }
        self.mark_preview();
        cx.notify();
    }

    // ---- going -------------------------------------------------------------------------

    fn show_beside(&mut self, name: &Name, shows: Shows, cx: &mut Context<Self>) {
        self.nav.asked += 1;
        let visible = !matches!(shows, Shows::Looking(_));
        self.nav.beside = Some(Beside { name: name.clone(), shows, stays: true, goes: true, visible, link: false, view: PeekView::default() });
        self.mark_preview();
        if !visible {
            self.show_after(SOON, cx);
        }
        cx.notify();
    }

    /// Shows what is beside the name after `wait`, if it is still that.
    fn show_after(&self, wait: Duration, cx: &mut Context<Self>) {
        let asked = self.nav.asked;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                if let Some(b) = this.nav.beside.as_mut().filter(|_| this.nav.asked == asked) {
                    b.visible = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The server isn't to be installed now: what asked for it goes, whether a click or a rest
    /// asked.
    pub fn not_now(&mut self, cx: &mut Context<Self>) {
        self.nav.waiting = None;
        self.close_beside(cx);
    }

    /// Takes away what stays beside a name.
    pub fn dismiss_beside(&mut self, cx: &mut Context<Self>) -> bool {
        self.nav.waiting = None;
        let gone = self.nav.beside.take_if(|b| b.stays).is_some();
        if gone {
            self.nav.asked += 1;
            cx.notify();
        }
        gone
    }

    /// D: where the name meant is defined.
    pub fn definition_of_meant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.name_meant() {
            Some(name) => self.go_to_definition(name, window, cx),
            // With no file open there is nothing to point at.
            None if self.shown.doc.is_none() => {}
            None => self.say("Point at a name or select one".into(), cx),
        }
    }

    /// Whether ⌘ is held over a name.
    pub fn points_at_name(&self) -> bool {
        self.nav.beside.as_ref().is_some_and(|b| !b.stays && b.link)
    }

    /// R: where it is used.
    pub fn references_of_meant(&mut self, cx: &mut Context<Self>) {
        match self.name_meant() {
            Some(name) => self.find_references(name, cx),
            // With no file open there is nothing to point at.
            None if self.shown.doc.is_none() => {}
            None => self.say("Point at a name or select one".into(), cx),
        }
    }

    /// The text that a search of the repository is for: selected, else the name meant.
    pub fn text_meant(&self) -> Option<String> {
        self.selected_in_line().map(|s| s.text).or_else(|| self.name_meant().map(|n| n.symbol().to_owned()))
    }

    /// Asks `action` about `name`, once something can be asked; what is missing shows beside it.
    fn ask(&mut self, name: Name, action: Action, cx: &mut Context<Self>) -> Option<(Name, Backend)> {
        match self.way(&name.spot.path, cx) {
            Way::Ask(backend) => {
                self.nav.waiting = None;
                return Some((name, backend));
            }
            Way::Wait => {
                self.show_beside(&name, Shows::Looking(None), cx);
                self.tick(cx);
                self.nav.waiting = Some((name, action));
            }
            Way::Needs(need) => {
                self.show_beside(&name, Shows::Needs(need), cx);
                self.nav.waiting = Some((name, action));
            }
            Way::Never => {
                let file = name.spot.path.rsplit('/').next().unwrap_or_default();
                let kind = file.rsplit_once('.').map_or(file.to_owned(), |(_, ext)| format!(".{ext}"));
                self.show_beside(&name, Shows::Note(format!("No language server for {kind}").into(), true), cx);
            }
            Way::Off => self.show_beside(&name, Shows::Note("Language servers are off in this repository".into(), true), cx),
        }
        None
    }

    pub fn go_to_definition(&mut self, name: Name, window: &mut Window, cx: &mut Context<Self>) {
        // A click can arrive while the hover is still running. Let that lookup finish the jump.
        if let Some(b) = self.nav.beside.as_mut().filter(|b| b.name == name) {
            match &b.shows {
                Shows::Answer(a) => {
                    let found = a.clone();
                    return self.follow(name, found, cx);
                }
                Shows::Looking(Some(_)) => {
                    (b.stays, b.goes) = (true, true);
                    self.show_after(SOON, cx);
                    return cx.notify();
                }
                _ => {}
            }
        }
        let Some((name, backend)) = self.ask(name, Action::Definition, cx) else { return };
        self.show_beside(&name, Shows::Looking(Some(backend.clone())), cx);
        let asked = self.nav.asked;
        self.look_up(backend, &name.clone(), Action::Definition, window, cx, move |this, found, _, cx| {
            if this.nav.asked == asked {
                this.finish_definition(name, found, cx);
            }
        });
    }

    fn finish_definition(&mut self, name: Name, found: Result<Answer, Failed>, cx: &mut Context<Self>) {
        match found {
            Ok(found) => self.follow(name, found, cx),
            Err(failed) => self.show_beside(&name, Shows::Failed(failed), cx),
        }
    }

    /// Asks once more for the definition that a lookup failed to give, a server that starts anew.
    pub fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(beside) = self.nav.beside.as_mut() else { return };
        let Shows::Failed(failed) = &beside.shows else { return };
        let language = if let Backend::Local(server) = &failed.backend { Some(server.language.clone()) } else { None };
        let stop = dv_navigation::cancel_one(language.as_deref());
        cx.background_executor().spawn(async move { stop() }).detach();
        if beside.goes {
            let name = beside.name.clone();
            return self.go_to_definition(name, window, cx);
        }
        // The pointer is where the button was, not on the name.
        beside.stays = true;
        self.nav.asked += 1;
        self.look_at_pointed(self.nav.asked, window, cx);
    }

    /// Goes where `name` is defined; from there, to where it is used.
    fn follow(&mut self, name: Name, found: Answer, cx: &mut Context<Self>) {
        let definitions = &found.results.definitions;
        if definitions.iter().any(|d| name.is_at(d)) {
            self.close_beside(cx);
            return self.find_references(name, cx);
        }
        match &definitions[..] {
            [] => self.show_beside(&name, why_none(found.results.note), cx),
            [one] => {
                let to = spot_of(one, &name.spot.version);
                self.go_to(to, name.rev, cx);
            }
            _ => {
                self.close_beside(cx);
                cx.emit(ReviewEvent::Locations { name, list: Locations::Definitions(found.results) });
            }
        }
    }

    fn close_beside(&mut self, cx: &mut Context<Self>) {
        self.nav.beside = None;
        self.nav.asked += 1;
        cx.notify();
    }

    /// Opens the definition in its own tab.
    pub fn go_to(&mut self, to: Spot, rev: Option<String>, cx: &mut Context<Self>) {
        self.close_beside(cx);
        cx.emit(ReviewEvent::Go { to, rev, beside: false });
    }

    /// Keep the source tab's search, selection and scroll position intact.
    pub fn find_references(&mut self, name: Name, cx: &mut Context<Self>) {
        let Some((name, backend)) = self.ask(name, Action::References, cx) else { return };
        self.close_beside(cx);
        cx.emit(ReviewEvent::Locations { name, list: Locations::References(backend) });
    }

    /// A server was found or installed, or is being; or the settings changed: goes on with what was
    /// asked for.
    pub fn servers_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What the pointer rests on waits for the server to be found or installed.
        if matches!(&self.nav.beside, Some(b) if !b.goes && matches!(b.shows, Shows::Looking(None) | Shows::Needs(_))) {
            return self.look_at_pointed(self.nav.asked, window, cx);
        }
        let Some((name, action)) = self.nav.waiting.clone() else { return };
        match action {
            Action::Definition => self.go_to_definition(name, window, cx),
            Action::References => self.find_references(name, cx),
        }
    }

    /// Goes on with what was asked for before the repository was read.
    pub(crate) fn follow_early_lookup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.info.is_some() && self.nav.early.take() {
            cx.defer_in(window, |this, window, cx| this.servers_changed(window, cx));
        }
    }

    /// The button of a server that isn't there.
    pub fn install_server(&mut self, server: Known, cx: &mut Context<Self>) {
        // Its answer is waited for, wherever the pointer goes meanwhile.
        if let Some(b) = self.nav.beside.as_mut() {
            b.stays = true;
        }
        servers::install(server, cx);
    }

    /// Shows `to`, a spot in what this tab shows, outlined.
    pub fn land(&mut self, to: &Spot, cx: &mut Context<Self>) {
        self.close_beside(cx);
        self.clear_selection();
        self.nav.pointer = None;
        self.nav.landed = Some(to.clone());
        if self.file.is_some() {
            // Once it is read.
            return self.show_file(to.path.clone(), Some(to.line), cx);
        }
        let Some((file, base)) = self.side_of(&to.version).and_then(|base| Some((self.file_of(&to.path, base)?, base))) else { return };
        self.show_hidden(&[file], cx);
        self.go_to_numbered(file, base, to.line, cx);
        self.check_landing(cx);
    }

    /// Also covers a line that was removed altogether, once any hidden context has arrived.
    pub fn check_landing(&mut self, cx: &mut Context<Self>) {
        if self.shown.pending_line.is_none() && self.nav.landed.as_ref().is_some_and(|s| self.row_of_spot(s).is_none()) {
            self.nav.landed = None;
            self.say("This line has changed".into(), cx);
        }
    }

    /// Goes to line `no` of `file`'s old (`base`) or new side.
    fn go_to_numbered(&mut self, file: usize, base: bool, no: u32, cx: &mut Context<Self>) {
        let Some(line) = self.line_numbered(file, base, no) else {
            // An old line that isn't shown is around the hunks: it has a new number too.
            let f = &self.shown.doc.as_ref().expect("has the file").diff.files[file];
            let no = f.since_viewed.as_ref().filter(|_| base).map_or(no, |s| s.was_at(no));
            let hunks = &f.hunks;
            let before = hunks.iter().take_while(|h| h.old_start + h.old_count <= no);
            let moved: i64 = if base { before.map(|h| i64::from(h.new_count) - i64::from(h.old_count)).sum() } else { 0 };
            self.go_to_line(file, (i64::from(no) + moved).max(1) as u32, cx);
            // The name is outlined, not the file.
            self.shown.flash = None;
            return;
        };
        let Some(row) = self.shown.doc.as_mut().and_then(|doc| doc.reveal_line(line)) else { return cx.notify() };
        self.rows_changed();
        self.reveal_landed(line, row as usize);
        cx.notify();
    }

    /// Reveals the name only if the line now shown is the one it was found in.
    pub fn reveal_landed(&mut self, line: u32, row: usize) {
        if let Some(spot) = &self.nav.landed
            && self.row_of_spot(spot).is_some_and(|(r, _)| r == row)
        {
            return self.reveal_match_in_row(row, dv_core::Match { line, start: spot.range.start as u32, end: spot.range.end as u32 });
        }
        self.reveal_row(row);
    }

    // ---- where names are drawn ---------------------------------------------------------

    /// Where bytes `range` of `row`'s text on `side` are drawn: a box for each wrapped row of the
    /// line they are in, from the left of the scroll area and the top of everything in it.
    pub fn boxes(&self, row: usize, side: SelSide, range: &Range<usize>) -> Vec<Box> {
        let Some((doc, text)) = self.shown.doc.as_ref().and_then(|d| Some((d, row_text(d, row, side)?))) else { return Vec::new() };
        let m = metrics();
        let file = doc.rows[row].file as usize;
        let (shown, map) = crate::diff_pane::expand_tabs(text);
        let at = |o: usize| crate::diff_pane::expanded_offset(text, map.as_deref(), o);
        let (start, end) = (at(range.start), at(range.end));
        let x0 = self.code_left(file, side);
        let (mut cuts, mut hang) = (vec![0], 0.);
        if let Some(cols) = self.file_wrap_cols(file)
            && let Some(line) = crate::selection::side_line(doc, row, side)
        {
            cuts.extend(crate::diff_pane::line_breaks(doc, line as usize, cols));
            hang = crate::wrap::hang(&shown, cols) as f32 * m.char_w;
        }
        cuts.push(shown.len());
        let mut out = Vec::new();
        for (k, part) in cuts.windows(2).enumerate() {
            let (s, e) = (start.max(part[0]), end.min(part[1]));
            if s >= e {
                continue;
            }
            let (from, to) = (self.width_of(&shown[part[0]..s]), self.width_of(&shown[part[0]..e]));
            let x = self.file_x(file);
            let into = if k > 0 { hang } else { 0. };
            let (left, right) = ((from - x).max(0.) + into, (to - x + into).min(self.code_width(file)));
            out.push(Box { x: x0 + left, y: self.shown.layout.top(row) + k as f32 * m.line_h, w: right - left });
        }
        out.retain(|b| b.w > 0.);
        out
    }

    /// How wide `text` is drawn in the code's font.
    pub fn width_of(&self, text: &str) -> f32 {
        let m = metrics();
        match &self.text_system {
            // Where characters of other widths are, only the text system knows.
            Some(ts) if !text.is_ascii() => {
                let run = gpui::TextRun { len: text.len(), font: crate::theme::code_font(), ..Default::default() };
                f32::from(ts.shape_line(text.to_owned().into(), px(m.code), &[run], None).width())
            }
            _ => crate::wrap::columns(text) as f32 * m.char_w,
        }
    }
}

/// A part of a line as it is drawn, as high as a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

/// Whether `name`'s characters are all of a name, and nothing else.
pub fn is_name(name: &Name) -> bool {
    identifier_at(&name.spot.text, name.spot.range.start, dv_navigation::bundled(&name.spot.path)).as_ref() == Some(&name.spot.range)
}

pub fn spot_of(hit: &Hit, version: &Version) -> Spot {
    let text = hit.text.trim_end_matches('\r').to_owned().into();
    Spot { version: version.clone(), path: hit.path.clone(), line: hit.line, range: hit.start..hit.end, text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_letters_digits_and_in_javascript_dollars() {
        let name = |text: &str, at: usize, dollar: bool| identifier_at(text, at, dollar).map(|r| text[r].to_owned());
        assert_eq!(name("let $a_1 = b;", 6, true).as_deref(), Some("$a_1"));
        assert_eq!(name("let $a_1 = b;", 6, false).as_deref(), Some("a_1"));
        assert_eq!(name("a.bc", 4, false).as_deref(), Some("bc"), "at its end");
        assert_eq!(name("x = 12e;", 5, false), None, "a number");
        assert_eq!(name("a  b", 2, false), None);
        assert_eq!(name("été()", 2, false).as_deref(), Some("été"));
        assert_eq!(name("", 3, false), None);
    }

    fn show(text: &str, at: u32) -> String {
        let lines: Vec<&str> = text.split('\n').collect();
        let r = peek_lines(&lines, at);
        lines[r.start as usize..r.end as usize].join("\n")
    }

    #[test]
    fn a_definition_is_shown_with_its_comment_until_its_block_ends() {
        let class = "class A {\n  /** Drops. */\n  drop(id) {\n    this.ids.delete(id)\n\n    go()\n  }\n\n  next() {}\n}";
        assert_eq!(show(class, 2), "  /** Drops. */\n  drop(id) {\n    this.ids.delete(id)\n\n    go()\n  }");
        assert_eq!(show(class, 8), "  next() {}", "one line");
        assert_eq!(show("fn a(\n    b: u32,\n) {\n    b\n}\nfn c() {}", 0), "fn a(\n    b: u32,\n) {\n    b\n}");
        assert_eq!(show("def a():\n    return 1\n\nb = 2", 0), "def a():\n    return 1", "without the empty line after it");
        let long = format!("// 1\n// 2\n// 3\n// 4\n// 5\nfn a() {{\n{}}}", "    x();\n".repeat(50));
        assert_eq!(show(&long, 5).lines().count(), 56, "all of it, however long");
        assert!(show(&long, 5).starts_with("// 2\n"), "the end of a long comment");
        let longer = format!("fn a() {{\n{}}}", "    x();\n".repeat(2000));
        assert_eq!(show(&longer, 0).lines().count(), PEEK_MOST as usize, "up to a limit");
        assert_eq!(peek_lines(&["a"], 9), 9..9);
    }

    #[test]
    fn a_definition_goes_on_after_a_head_of_several_lines() {
        for whole in [
            "export interface A<\n  T = Record<string, unknown> | null,\n  U = T,\n> {\n  data: T;\n}",
            "function a<\n  T,\n>(\n  b: T,\n): T {\n  return b;\n}",
            "type A<\n  T,\n> = T | null;",
            "fn a<T>(b: T)\nwhere\n    T: Copy,\n{\n    b\n}",
            "struct A<T>(T)\nwhere\n    T: Copy;",
            "int A()\n{\n    return 1;\n}",
            "void A(int b = 1, bool c = a >= b)\n{\n    d();\n}",
            "class A<T = B<C>>\n{\n    d: T;\n}",
            "bool operator==(A b)\n{\n    return true;\n}",
            "const a =\n{\n    b: 1,\n}",
            "const a = () =>\n{\n    b();\n}",
            "const a = function ()\n{\n    b();\n}",
            "auto a = [&](int b)\n{\n    return b;\n}",
        ] {
            assert_eq!(show(&format!("{whole}\nnext"), 0), whole);
        }
        for (text, own) in [
            ("let a = 1;\n{\n    b();\n}", "let a = 1;"),
            ("a = 1\n\n{\n    b();\n}", "a = 1"),
            ("const a = 1\n{\n    b()\n}", "const a = 1"),
            ("const a = b(1, 2)\n{\n    c()\n}", "const a = b(1, 2)"),
        ] {
            assert_eq!(show(text, 0), own, "a block after it is not its body");
        }
    }

    #[test]
    fn languages_are_written_as_names() {
        assert_eq!((title("rust").as_ref(), title("zig").as_ref(), title("").as_ref()), ("Rust", "Zig", ""));
    }
}

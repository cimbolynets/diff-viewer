//! Messages as they are drawn: Markdown, in blocks one under another. A line break stays one,
//! nothing that was written is left out, and nothing is loaded for it (an image is its text).
//! How high a message is, is worked out before it is drawn: cards are measured first.

use crate::mentions::{self, Mention};
use crate::theme::*;
use crate::ui::{TipExt, check_box};
use dv_core::highlight::{Span, Style, snippet};
use gpui::{
    AnyElement, Bounds, FontStyle, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement,
    StrikethroughStyle, Styled, StyledText, TextRun, UnderlineStyle, WindowTextSystem, WrappedLineLayout, canvas, div, font, point, prelude::FluentBuilder, px, size,
};
use markdown::mdast::{AlignKind, Node};
use markdown::{Constructs, ParseOptions};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

// Heights and widths, at an interface font of 13 px.
const ROW: f32 = 19.;
/// Between blocks, and between the items of a list without space between them.
const GAP: f32 = 9.;
const TIGHT: f32 = 2.;
/// Over a heading, unless it is the first.
const OVER_HEADING: f32 = 14.;
const BULLET_W: f32 = 16.;
const TASK_W: f32 = 21.;
const QUOTE_W: f32 = 13.;
/// What is in others further in than this is no further in than they are.
const DEEPEST: f32 = 96.;
/// What is in more blocks than this is told as it was written: a row of `>` isn't that many quotes.
const MOST_NESTED: usize = 50;
const CODE_ROW: f32 = 18.;
const CODE_TEXT: f32 = 12.5;
const CODE_PAD: (f32, f32) = (10., 7.);
const CELL_PAD: (f32, f32) = (9., 4.);
/// Beside the text of a cell where a table is short of room.
const CLOSE_PAD: f32 = 5.;
/// A column of a table is made narrower than its longest word only if that is longer than this.
const LONG_WORD: f32 = 150.;
const RULE_H: f32 = 9.;

/// How a part of a text is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ink {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: bool,
    /// A place in a file ([`Flow::places`]).
    place: bool,
    /// A commit ([`Flow::revisions`]).
    revision: bool,
}

/// Text in one flow.
#[derive(Clone, Debug, Default, PartialEq)]
struct Flow {
    text: String,
    parts: Vec<(usize, Ink)>,
    /// What leads to a page, and which.
    links: Vec<(Range<usize>, SharedString)>,
    /// The places in files it tells.
    places: Vec<Mention>,
    /// The commits it may name, and what is between two.
    revisions: Vec<Range<usize>>,
}

/// Goes to a file's line, in a tab of its own if asked to.
type Go = Rc<dyn Fn(&str, u32, bool, &mut gpui::App)>;

/// Goes to a commit by its name, in a tab of its own if asked to.
type Show = Rc<dyn Fn(&str, bool, &mut gpui::App)>;

/// The files that the places in a message are in, by what it calls them, and what goes to one; and
/// the commits it names, with what they say.
#[derive(Clone)]
pub struct Leads {
    pub files: Rc<HashMap<String, String>>,
    pub go: Go,
    pub revisions: Rc<HashMap<String, SharedString>>,
    pub show: Show,
}

/// What a link goes to.
#[derive(Clone)]
enum Goal {
    Page(SharedString),
    Place { file: String, line: u32, go: Go },
    Revision { name: String, says: SharedString, show: Show },
}

#[derive(Clone, Debug, PartialEq)]
enum Marker {
    Bullet,
    Number(String),
    Task(bool),
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Text(Flow),
    Code { text: String, spans: Vec<(Range<usize>, Style)> },
    /// The first row is its head.
    Table { rows: Vec<Vec<Flow>>, align: Vec<AlignKind> },
    Rule,
}

/// A block, the space over it, and how far in it is.
#[derive(Clone, Debug, PartialEq)]
struct Block {
    what: What,
    gap: f32,
    x: f32,
    /// The quotes it is in, by where their bars are, and whether each goes on from the block over it.
    quotes: Vec<(f32, bool)>,
    /// Beside its first row, and from where.
    markers: Vec<(f32, Marker)>,
}

/// A message, read.
pub struct Read {
    blocks: Vec<Block>,
    /// Its blocks as they were last laid out, and for what width and sizes.
    laid: RefCell<Option<(Sizes, Rc<Vec<Laid>>)>>,
}

/// What a layout depends on: the width, and the sizes of the texts.
type Sizes = (f32, Metrics);

/// A block laid out: how high it is, and the columns of a table.
struct Laid {
    h: f32,
    columns: Option<Columns>,
}

/// How many bytes of messages are kept read: more than a branch has, as all are gone through for a
/// search, or when the width changes.
const KEPT: usize = 8 << 20;

/// `text`, read as Markdown.
pub fn read(text: &str) -> Rc<Read> {
    thread_local! {
        static KEEP: RefCell<(HashMap<String, Rc<Read>>, usize)> = RefCell::default();
    }
    KEEP.with_borrow_mut(|(kept, bytes)| {
        if let Some(r) = kept.get(text) {
            return r.clone();
        }
        if *bytes > KEPT {
            kept.clear();
            *bytes = 0;
        }
        let r = Rc::new(Read { blocks: blocks_of(text), laid: RefCell::default() });
        kept.insert(text.to_owned(), r.clone());
        *bytes += text.len();
        r
    })
}

fn blocks_of(text: &str) -> Vec<Block> {
    let options = ParseOptions {
        constructs: Constructs {
            // Code is full of `<T>`; a definition or a footnote would be left out of what is shown;
            // a line of dashes is no heading of the line over it.
            html_flow: false,
            html_text: false,
            definition: false,
            gfm_footnote_definition: false,
            gfm_label_start_footnote: false,
            heading_setext: false,
            ..Constructs::gfm()
        },
        // "~5" is about five.
        gfm_strikethrough_single_tilde: false,
        ..ParseOptions::gfm()
    };
    let mut reader = Reader { source: text, out: Vec::new(), markers: Vec::new() };
    if let Ok(Node::Root(root)) = markdown::to_mdast(text, &options) {
        reader.blocks(&root.children, &In::default(), 0., GAP);
    }
    if reader.out.is_empty() {
        reader.push(plain(text), &In::default(), 0.);
    }
    reader.out
}

fn plain(text: &str) -> What {
    What::Text(Flow { text: text.to_owned(), parts: vec![(text.len(), Ink::default())], ..Flow::default() }.with_places())
}

/// What blocks are in.
#[derive(Clone, Default)]
struct In {
    x: f32,
    quotes: Vec<f32>,
    /// How many blocks.
    depth: usize,
}

struct Reader<'a> {
    source: &'a str,
    out: Vec<Block>,
    /// Those of the items begun, for their first block.
    markers: Vec<(f32, Marker)>,
}

/// The number a list's item was written with, and the sign after it.
fn written_number(source: &str, item: &Node) -> Option<(usize, char)> {
    let item = source.get(item.position()?.start.offset..)?.trim_start_matches([' ', '\t']);
    let digits = item.bytes().take_while(u8::is_ascii_digit).count();
    Some((item[..digits].parse().ok()?, item[digits..].chars().next()?))
}

impl Reader<'_> {
    fn push(&mut self, what: What, at: &In, gap: f32) {
        let over = self.out.last().map(|b| b.quotes.iter().map(|q| q.0).collect::<Vec<_>>()).unwrap_or_default();
        let quotes = at.quotes.iter().enumerate().map(|(i, &x)| (x, gap > 0. && over.get(i) == Some(&x))).collect();
        self.out.push(Block { what, gap, x: at.x, quotes, markers: std::mem::take(&mut self.markers) });
    }

    /// `nodes`, the first with `first` over it and the others with `between`.
    fn blocks(&mut self, nodes: &[Node], at: &In, first: f32, between: f32) {
        for (i, node) in nodes.iter().enumerate() {
            let gap = if i == 0 { first } else { between };
            // What is a box of its own has room around it, in a tight list too.
            let boxed = if gap > 0. { gap.max(GAP - 2.) } else { gap };
            match node {
                _ if at.depth > MOST_NESTED => {
                    let written = node.position().and_then(|p| self.source.get(p.start.offset..p.end.offset));
                    self.push(plain(written.unwrap_or_default()), at, gap);
                }
                Node::Heading(h) => {
                    let mut flow = flow_of(&h.children);
                    flow.parts.iter_mut().for_each(|p| p.1.bold = true);
                    self.push(What::Text(flow), at, if i == 0 { gap } else { OVER_HEADING });
                }
                Node::Blockquote(q) => {
                    let mut inner = at.clone();
                    if at.x < DEEPEST {
                        inner.quotes.push(at.x);
                    }
                    inner.x = at.x.min(DEEPEST) + QUOTE_W;
                    inner.depth += 1;
                    // Quotes one after another are apart.
                    let from = self.out.len();
                    self.blocks(&q.children, &inner, gap, GAP);
                    if let Some(bar) = self.out.get_mut(from).and_then(|b| b.quotes.get_mut(at.quotes.len())) {
                        bar.1 = false;
                    }
                }
                Node::List(list) => {
                    // Its numbers as they were written, counted on where one isn't more than the last.
                    let mut last = None;
                    let number = |item: &Node| {
                        let (n, sign) = written_number(self.source, item).unwrap_or((1, '.'));
                        let n = last.map_or(n, |last: usize| n.max(last + 1));
                        last = Some(n);
                        format!("{n}{sign}")
                    };
                    let numbers: Vec<String> = if list.ordered { list.children.iter().map(number).collect() } else { Vec::new() };
                    let w = numbers.iter().map(String::len).max().map_or(BULLET_W, |n| 7.5 * n as f32 + 5.);
                    let x = at.x.min(DEEPEST);
                    for (n, item) in list.children.iter().enumerate() {
                        let Node::ListItem(item) = item else { continue };
                        let mut into = x;
                        if let Some(number) = numbers.get(n) {
                            self.markers.push((into, Marker::Number(number.clone())));
                            into += w;
                        }
                        if let Some(done) = item.checked {
                            self.markers.push((into, Marker::Task(done)));
                            into += TASK_W;
                        } else if !list.ordered {
                            self.markers.push((into, Marker::Bullet));
                            into += w;
                        }
                        let inner = In { x: into, quotes: at.quotes.clone(), depth: at.depth + 1 };
                        let over = if n == 0 { gap } else if list.spread { GAP } else { TIGHT };
                        if item.children.is_empty() {
                            self.push(What::Text(Flow::default()), &inner, over);
                        }
                        self.blocks(&item.children, &inner, over, if item.spread { GAP } else { TIGHT });
                    }
                }
                Node::Code(code) => {
                    // Its tabs as wide as in the diff.
                    let lines = code.value.split('\n').map(|l| crate::diff_pane::expand_tabs(l.strip_suffix('\r').unwrap_or(l)).0);
                    let mut text = lines.collect::<Vec<_>>().join("\n");
                    let lang = code.lang.as_deref().unwrap_or_default();
                    let styled = snippet(lang, &text);
                    // The line it begins with may say more than the language, or be code itself.
                    let is_name = styled.is_some() || lang.chars().all(|c| c.is_alphanumeric() || "+#_.-".contains(c));
                    let said = match &code.meta {
                        Some(more) if styled.is_some() => more.clone(),
                        Some(more) => format!("{lang} {more}"),
                        None if is_name => String::new(),
                        None => lang.to_owned(),
                    };
                    let mut spans = Vec::new();
                    let mut start = if said.is_empty() { 0 } else { said.len() + 1 };
                    if let Some(lines) = styled {
                        for (line, styled) in text.split('\n').zip(lines) {
                            spans.extend(styled.into_iter().map(|Span { start: a, end: b, style }| (start + a as usize..start + b as usize, style)));
                            start += line.len() + 1;
                        }
                    }
                    if !said.is_empty() {
                        text = if text.is_empty() { said } else { format!("{said}\n{text}") };
                    }
                    self.push(What::Code { text, spans }, at, boxed);
                }
                Node::Table(table) => {
                    let cells = |row: &Node| row.children().into_iter().flatten().map(|cell| flow_of(cell.children().map_or(&[], Vec::as_slice))).collect();
                    let mut rows: Vec<Vec<Flow>> = table.children.iter().map(cells).collect();
                    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
                    rows.iter_mut().for_each(|r| r.resize(n, Flow::default()));
                    for flow in rows.first_mut().into_iter().flatten() {
                        flow.parts.iter_mut().for_each(|p| p.1.bold = true);
                    }
                    self.push(What::Table { rows, align: table.align.clone() }, at, boxed);
                }
                Node::ThematicBreak(_) => self.push(What::Rule, at, gap),
                Node::Paragraph(p) => self.push(What::Text(flow_of(&p.children)), at, gap),
                // Nothing else is read as a block.
                other => self.push(What::Text(flow_of(std::slice::from_ref(other))), at, gap),
            }
        }
    }
}

fn flow_of(nodes: &[Node]) -> Flow {
    let mut flow = Flow::default();
    flow.add(nodes, Ink::default());
    flow.with_places()
}

impl Flow {
    /// With the places and the commits in it found, each a part of its own.
    fn with_places(mut self) -> Flow {
        let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
        self.places = mentions::find(&self.text, &self.code());
        self.places.retain(|p| !self.links.iter().any(|(l, _)| meet(l, &p.at)));
        self.revisions = mentions::revisions(&self.text);
        // `6960e94:src/a.ts:12` is a line as that commit has it: the commit leads somewhere. Nor has a
        // file as many lines as a hash of digits says.
        let leads = |r: &Range<usize>, p: &Mention| r.start == p.at.start && self.text[r.end..].starts_with(':') || r.start > p.at.start + p.path.len();
        self.places.retain(|p| !self.revisions.iter().any(|r| meet(&p.at, r) && leads(r, p)));
        self.revisions.retain(|r| !self.links.iter().map(|l| &l.0).chain(self.places.iter().map(|p| &p.at)).any(|at| meet(at, r)));
        let places = self.places.iter().map(|p| (p.at.clone(), Ink { place: true, ..Ink::default() }));
        for (own, kind) in places.chain(self.revisions.iter().map(|r| (r.clone(), Ink { revision: true, ..Ink::default() }))) {
            let (mut at, mut parts) = (0, Vec::new());
            for &(len, ink) in &self.parts {
                let (a, b) = (own.start.clamp(at, at + len), own.end.clamp(at, at + len));
                let inked = Ink { place: ink.place || kind.place, revision: ink.revision || kind.revision, ..ink };
                parts.extend([(a - at, ink), (b - a, inked), (at + len - b, ink)].into_iter().filter(|p| p.0 > 0));
                at += len;
            }
            self.parts = parts;
        }
        self
    }

    fn put(&mut self, text: &str, ink: Ink) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        match self.parts.last_mut() {
            Some((len, last)) if *last == ink => *len += text.len(),
            _ => self.parts.push((text.len(), ink)),
        }
    }

    fn add(&mut self, nodes: &[Node], ink: Ink) {
        for node in nodes {
            match node {
                Node::Text(t) => self.put(&t.value, ink),
                Node::InlineCode(code) => self.put(&code.value, Ink { code: true, ..ink }),
                Node::Strong(s) => self.add(&s.children, Ink { bold: true, ..ink }),
                Node::Emphasis(e) => self.add(&e.children, Ink { italic: true, ..ink }),
                Node::Delete(d) => self.add(&d.children, Ink { strike: true, ..ink }),
                Node::Break(_) => self.put("\n", ink),
                Node::Link(link) => {
                    let start = self.text.len();
                    let page = ["https://", "http://", "mailto:"].iter().any(|s| link.url.get(..s.len()).is_some_and(|u| u.eq_ignore_ascii_case(s)));
                    // `<std::string>` is taken for an address too.
                    let in_signs = !page && link.position.as_ref().is_some_and(|p| p.end.offset - p.start.offset == link.url.len() + 2);
                    self.put(if in_signs { "<" } else { "" }, ink);
                    self.add(&link.children, Ink { link: page, ..ink });
                    self.put(if in_signs { ">" } else { "" }, ink);
                    if self.text.len() == start {
                        self.put(&link.url, Ink { link: page, ..ink });
                    }
                    if page {
                        self.links.push((start..self.text.len(), link.url.clone().into()));
                    } else if !in_signs && self.text[start..] != link.url {
                        // It leads nowhere from here: what it says it leads to is told.
                        self.put(&format!(" ({})", link.url), ink);
                    }
                    self.add_title(&link.title, ink);
                }
                Node::Image(image) => {
                    let start = self.text.len();
                    self.put(if image.alt.is_empty() { &image.url } else { &image.alt }, ink);
                    if self.text[start..] != image.url {
                        self.put(&format!(" ({})", image.url), ink);
                    }
                    self.add_title(&image.title, ink);
                }
                other => self.put(&other.to_string(), ink),
            }
        }
    }

    fn add_title(&mut self, title: &Option<String>, ink: Ink) {
        if let Some(title) = title {
            self.put(&format!(" ({title})"), ink);
        }
    }

    /// With the places and commits that lead somewhere (all others are just text) drawn as links.
    fn runs(&self, tone: Tone, leads: Option<&Leads>) -> Vec<TextRun> {
        let place = |at: usize| leads.is_some_and(|l| self.places.iter().any(|p| p.at.contains(&at) && l.files.contains_key(&p.path)));
        let revision = |at: usize| leads.is_some_and(|l| self.revisions.iter().any(|r| r.contains(&at) && l.revisions.contains_key(&self.text[r.clone()])));
        let (ui, mono) = (font(UI_FONT), code_font());
        let mut at = 0;
        self.parts
            .iter()
            .map(|&(len, ink)| {
                at += len;
                let link = ink.link || ink.place && place(at - 1) || ink.revision && revision(at - 1);
                let color = c(if link { FG_ACTIVE } else { tone });
                let mut font = if ink.code { mono.clone() } else { ui.clone() };
                if ink.bold {
                    font.weight = FontWeight::SEMIBOLD;
                }
                if ink.italic {
                    font.style = FontStyle::Italic;
                }
                TextRun {
                    len,
                    font,
                    color,
                    background_color: None,
                    underline: link.then(|| UnderlineStyle { thickness: px(1.), color: Some(color.opacity(0.4)), wavy: false }),
                    strikethrough: ink.strike.then(|| StrikethroughStyle { thickness: px(1.), color: Some(color) }),
                }
            })
            .collect()
    }

    fn rows(&self, w: f32, text: &WindowTextSystem) -> usize {
        rows(&self.text, &self.runs(FG, None), w, tx(TEXT), text)
    }

    /// The words of it, each drawn as in it.
    fn words(&self) -> Vec<Flow> {
        let mut out = vec![Flow::default()];
        let mut at = 0;
        for &(len, ink) in &self.parts {
            for (i, word) in self.text[at..at + len].split(char::is_whitespace).enumerate() {
                if i > 0 {
                    out.push(Flow::default());
                }
                out.last_mut().unwrap().put(word, ink);
            }
            at += len;
        }
        out
    }

    /// How wide it is in one row.
    fn width(&self, text: &WindowTextSystem) -> f32 {
        let lines = text.shape_text(self.text.clone().into(), tx(TEXT), &self.runs(FG, None), None, None);
        lines.map_or(0., |l| l.iter().map(|l| f32::from(l.width())).fold(0., f32::max)).ceil()
    }

    /// It, `w` wide; `id` is its own.
    fn view(&self, id: (usize, usize), w: f32, tone: Tone, leads: &Leads, text: &WindowTextSystem) -> gpui::Div {
        let runs = self.runs(tone, Some(leads));
        let pages = self.links.iter().map(|(at, page)| (at.clone(), Goal::Page(page.clone())));
        let mut goals: Vec<(Range<usize>, Goal)> = pages.collect();
        for p in &self.places {
            // Code that is one place comes before what is in it.
            if let Some(file) = leads.files.get(&p.path) && !goals.iter().any(|(at, _)| at.contains(&p.at.start)) {
                goals.push((p.at.clone(), Goal::Place { file: file.clone(), line: p.line, go: leads.go.clone() }));
            }
        }
        goals.extend(self.revisions.iter().filter_map(|at| {
            let name = &self.text[at.clone()];
            Some((at.clone(), Goal::Revision { name: name.to_owned(), says: leads.revisions.get(name)?.clone(), show: leads.show.clone() }))
        }));
        // Each row of a link is a button over it.
        let lines = if goals.is_empty() { None } else { text.shape_text(self.text.clone().into(), tx(TEXT), &runs, Some(px(w.max(1.))), None).ok() };
        let links = lines.into_iter().flat_map(|lines| {
            let link = |(i, (range, goal)): (usize, &(Range<usize>, Goal))| {
                let rows = boxes(lines.iter().map(|l| &***l), range, px(ux(ROW)));
                rows.into_iter().enumerate().map(|(k, at)| link_button((id, i, k), at, goal.clone())).collect::<Vec<_>>()
            };
            goals.iter().enumerate().flat_map(link).collect::<Vec<_>>()
        });
        let styled = StyledText::new(self.text.clone()).with_runs(runs);
        let code = self.code();
        let layout = styled.layout().clone();
        let el = div().relative().flex_none().w(px(w)).line_height(px(ux(ROW)));
        // Under the text, which is laid out by then.
        let el = el.when(!code.is_empty(), |d| {
            let paint = move |_, _, window: &mut gpui::Window, _: &mut gpui::App| {
                let (origin, h, lines) = (layout.bounds().origin, layout.line_height(), layout.line_layouts());
                for at in code.iter().flat_map(|r| boxes(lines.iter().map(|l| &**l), r, h)) {
                    let at = Bounds::new(origin + at.origin + point(px(-1.5), px(1.5)), size(at.size.width + px(3.), h - px(3.)));
                    window.paint_quad(gpui::fill(at, ca(CODE_SPAN_BG)).corner_radii(px(4.)));
                }
            };
            d.child(canvas(|_, _, _| (), paint).absolute().size_0())
        });
        el.child(styled).children(links)
    }

    fn code(&self) -> Vec<Range<usize>> {
        let mut at = 0;
        let mut out: Vec<Range<usize>> = Vec::new();
        for &(len, ink) in &self.parts {
            match out.last_mut().filter(|r| r.end == at) {
                Some(last) if ink.code => last.end += len,
                _ if ink.code => out.push(at..at + len),
                _ => {}
            }
            at += len;
        }
        out
    }
}

/// How many rows `text` takes at `w`.
fn rows(text: &str, runs: &[TextRun], w: f32, size: gpui::Pixels, system: &WindowTextSystem) -> usize {
    let lines = system.shape_text(text.to_owned().into(), size, runs, Some(px(w.max(1.))), None);
    lines.map_or(1, |l| l.iter().map(|l| l.wrap_boundaries().len() + 1).sum())
}

/// The button over a row of a link, that goes to `goal`: `id` is the text's it is in, which of its
/// links it is of, and which row of that.
fn link_button(id: ((usize, usize), usize, usize), at: Bounds<Pixels>, goal: Goal) -> AnyElement {
    let ((block, cell), link, row) = id;
    div()
        .id(SharedString::from(format!("message-link-{block}-{cell}-{link}-{row}")))
        .debug_selector(move || format!("message-link-{link}-{row}"))
        .absolute()
        .left(at.left())
        .top(at.top())
        .w(at.size.width)
        .h(at.size.height)
        .cursor_pointer()
        .tip(match &goal {
            Goal::Page(page) => page.clone(),
            Goal::Place { file, line, .. } => format!("{file}:{line}").into(),
            Goal::Revision { says, .. } => says.clone(),
        })
        .on_click(move |ev, _, cx| {
            cx.stop_propagation();
            match &goal {
                Goal::Page(page) => cx.open_url(page),
                Goal::Place { file, line, go } => go(file, *line, ev.modifiers().secondary(cx), cx),
                Goal::Revision { name, show, .. } => show(name, ev.modifiers().secondary(cx), cx),
            }
        })
        .into_any_element()
}

/// Where the text at `range` is in `lines` with rows `h` high: a box for each row it is in.
fn boxes<'a>(lines: impl Iterator<Item = &'a WrappedLineLayout>, range: &Range<usize>, h: Pixels) -> Vec<Bounds<Pixels>> {
    let mut out = Vec::new();
    let (mut start, mut y) = (0, px(0.));
    for line in lines {
        let of = &line.unwrapped_layout;
        let ends = line.wrap_boundaries.iter().map(|b| of.runs[b.run_ix].glyphs[b.glyph_ix].index).chain([line.len()]);
        let mut from = 0;
        for end in ends {
            let (a, b) = (range.start.max(start + from), range.end.min(start + end));
            if a < b {
                let x = |i: usize| of.x_for_index(i - start) - of.x_for_index(from);
                out.push(Bounds::new(point(x(a), y), size(x(b) - x(a), h)));
            }
            from = end;
            y += h;
        }
        start += line.len() + 1;
    }
    out
}

fn code_runs(text: &str, spans: &[(Range<usize>, Style)]) -> Vec<TextRun> {
    let font = code_font();
    let run = |len: usize, color: gpui::Hsla| TextRun { len, font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
    let mut out = Vec::new();
    let mut at = 0;
    for (r, style) in spans {
        if r.start > at {
            out.push(run(r.start - at, c(FG_CODE)));
        }
        out.push(run(r.len(), gpui::rgb(syntax(*style)).into()));
        at = r.end;
    }
    if at < text.len() {
        out.push(run(text.len() - at, c(FG_CODE)));
    }
    out
}

/// How a table is laid out: how wide each column is and the space beside the text in it, how high
/// each row is without the line under it, and how wide the text of each of its cells.
struct Columns {
    widths: Vec<f32>,
    pad: f32,
    heights: Vec<f32>,
    cells: Vec<Vec<f32>>,
}

impl Columns {
    /// Those of `rows` in `w`: what each needs, or if there isn't room for all, no word cut while
    /// that is possible.
    fn new(rows: &[Vec<Flow>], w: f32, text: &WindowTextSystem) -> Columns {
        let cells: Vec<Vec<f32>> = rows.iter().map(|r| r.iter().map(|cell| cell.width(text)).collect()).collect();
        let (widths, pad) = Self::widths(rows, &cells, w, text);
        let high = |row: &Vec<Flow>| {
            let rows = row.iter().zip(&widths).map(|(cell, w)| cell.rows(w - 2. * pad, text)).max().unwrap_or(1);
            rows as f32 * ux(ROW) + 2. * ux(CELL_PAD.1)
        };
        Columns { heights: rows.iter().map(high).collect(), widths, pad, cells }
    }

    fn widths(rows: &[Vec<Flow>], cells: &[Vec<f32>], w: f32, text: &WindowTextSystem) -> (Vec<f32>, f32) {
        let n = rows.first().map_or(0, Vec::len);
        let wants: Vec<f32> = (0..n).map(|i| cells.iter().map(|r| r[i]).fold(0., f32::max)).collect();
        // Lines are between them, and around them.
        let room = |pad: f32| (w - n as f32 - 1. - 2. * pad * n as f32).max(0.);
        let with = |widths: Vec<f32>, pad: f32| (widths.into_iter().map(|w| (w + 2. * pad).floor()).collect(), pad);
        let (wide, close) = (ux(CELL_PAD.0), ux(CLOSE_PAD));
        let wanted = wants.iter().sum::<f32>();
        if wanted <= room(wide) {
            return with(wants, wide);
        }
        let word = |f: &Flow| f.words().iter().map(|w| w.width(text)).fold(0., f32::max);
        let least: Vec<f32> = (0..n).map(|i| rows.iter().map(|r| word(&r[i])).fold(0., f32::max).min(ux(LONG_WORD))).collect();
        let needed = least.iter().sum::<f32>();
        let pad = if needed <= room(wide) { wide } else { close };
        let room = room(pad);
        if needed <= room {
            // What is left goes to those that want more.
            let more = if wanted > needed { (room - needed).min(wanted - needed) / (wanted - needed) } else { 0. };
            return with(wants.iter().zip(least).map(|(want, least)| least + (want - least) * more).collect(), pad);
        }
        // Short even of that, the widest give way.
        let (mut left, mut sorted) = (room, least.clone());
        sorted.sort_by(f32::total_cmp);
        let mut most = 0.;
        for (i, w) in sorted.into_iter().enumerate() {
            most = left / (n - i) as f32;
            if w > most {
                break;
            }
            left -= w;
        }
        with(least.iter().map(|w| w.min(most)).collect(), pad)
    }
}

impl Block {
    fn flows(&self) -> Vec<&Flow> {
        match &self.what {
            What::Text(f) => vec![f],
            What::Table { rows, .. } => rows.iter().flatten().collect(),
            _ => Vec::new(),
        }
    }

    fn lay(&self, w: f32, text: &WindowTextSystem) -> Laid {
        let w = w - ux(self.x);
        let h = match &self.what {
            What::Text(flow) => flow.rows(w, text) as f32 * ux(ROW),
            What::Code { text: code, spans } => {
                rows(code, &code_runs(code, spans), w - 2. * ux(CODE_PAD.0), tx(CODE_TEXT), text) as f32 * ux(CODE_ROW) + 2. * ux(CODE_PAD.1)
            }
            What::Table { rows, .. } => {
                let columns = Columns::new(rows, w, text);
                return Laid { h: 1. + columns.heights.iter().map(|h| h + 1.).sum::<f32>(), columns: Some(columns) };
            }
            What::Rule => ux(RULE_H),
        };
        Laid { h, columns: None }
    }

    fn view(&self, id: usize, w: f32, laid: &Laid, leads: &Leads, text: &WindowTextSystem) -> gpui::Div {
        let (x, inner) = (ux(self.x), w - ux(self.x));
        let gap = ux(self.gap);
        let tone = if self.quotes.is_empty() { FG } else { FG_MUTED };
        let body = match &self.what {
            What::Text(flow) => flow.view((id, 0), inner, tone, leads, text),
            What::Code { text, spans } => div()
                .w(px(inner))
                .px(px(ux(CODE_PAD.0)))
                .py(px(ux(CODE_PAD.1)))
                .rounded(px(6.))
                .bg(ca(CODE_SPAN_BG))
                .text_size(tx(CODE_TEXT))
                .line_height(px(ux(CODE_ROW)))
                .child(StyledText::new(text.clone()).with_runs(code_runs(text, spans))),
            What::Table { rows, align } => {
                let Some(Columns { widths, pad, heights, cells }) = &laid.columns else { return div() };
                let pad = *pad;
                let line = || c(NOTE_BORDER);
                let last = rows.len() - 1;
                div().flex().child(div().rounded(px(6.)).border_1().border_color(line()).overflow_hidden().children(rows.iter().enumerate().map(|(r, row)| {
                    div().flex().h(px(heights[r] + if r < last { 1. } else { 0. })).when(r < last, |d| d.border_b_1().border_color(line())).when(r == 0, |d| d.bg(ca(CODE_SPAN_BG))).children(
                        row.iter().enumerate().map(|(i, cell)| {
                            let w = widths[i] - 2. * pad;
                            div()
                                .flex_none()
                                .w(px(widths[i] + if i > 0 { 1. } else { 0. }))
                                .when(i > 0, |d| d.border_l_1().border_color(line()))
                                .px(px(pad))
                                .py(px(ux(CELL_PAD.1)))
                                .flex()
                                .map(|d| match align.get(i) {
                                    Some(AlignKind::Right) => d.justify_end(),
                                    Some(AlignKind::Center) => d.justify_center(),
                                    _ => d,
                                })
                                .child(cell.view((id, 1 + r * row.len() + i), cells[r][i].min(w), tone, leads, text))
                        }),
                    )
                })))
            }
            What::Rule => div().w(px(inner)).h(px(ux(RULE_H))).flex().items_center().child(div().w_full().h(px(1.)).bg(c(NOTE_BORDER))),
        };
        div()
            .relative()
            .w(px(w))
            .h(px(gap + laid.h))
            .pt(px(gap))
            .pl(px(x))
            .children(self.quotes.iter().map(|&(x, joined)| {
                let top = if joined { 0. } else { gap };
                div().absolute().left(px(ux(x))).top(px(top)).bottom_0().w(px(3.)).when(!joined, |d| d.rounded_t(px(1.5))).bg(c(NOTE_BORDER))
            }))
            .children(self.markers.iter().map(|(x, marker)| {
                let at = div().absolute().left(px(ux(*x))).top(px(gap)).h(px(ux(ROW))).flex().items_center();
                match marker {
                    Marker::Bullet => at.pl(px(ux(4.))).child(div().size(px(ux(5.))).rounded_full().bg(c(FG_DIM))),
                    Marker::Number(n) => at.text_color(c(FG_DIM)).child(n.clone()),
                    Marker::Task(done) => at.child(check_box(*done)),
                }
            }))
            .child(body)
    }
}

impl Read {
    /// How high it is, `w` wide.
    pub fn height(&self, w: f32, text: &WindowTextSystem) -> f32 {
        self.blocks.iter().zip(&*self.lay(w, text)).map(|(b, laid)| ux(b.gap) + laid.h).sum()
    }

    fn lay(&self, w: f32, text: &WindowTextSystem) -> Rc<Vec<Laid>> {
        let of = (w, metrics());
        if let Some((was, laid)) = &*self.laid.borrow()
            && *was == of
        {
            return laid.clone();
        }
        let laid = Rc::new(self.blocks.iter().map(|b| b.lay(w, text)).collect::<Vec<_>>());
        *self.laid.borrow_mut() = Some((of, laid.clone()));
        laid
    }

    /// It, `w` wide; `id` is its own. Its blocks have their heights, and are made once in view: a
    /// line can have many long messages under it.
    pub fn view(self: Rc<Self>, id: usize, w: f32, leads: &Leads, text: &WindowTextSystem) -> AnyElement {
        let laid = self.lay(w, text);
        let block = |i: usize| {
            let (read, laid, leads, h) = (self.clone(), laid.clone(), leads.clone(), ux(self.blocks[i].gap) + laid[i].h);
            let make = move |at: Bounds<Pixels>, window: &mut gpui::Window, cx: &mut gpui::App| {
                window.content_mask().bounds.intersects(&at).then(|| {
                    let mut block = read.blocks[i].view(id * 1000 + i, w, &laid[i], &leads, window.text_system()).into_any_element();
                    block.prepaint_as_root(at.origin, at.size.map(gpui::AvailableSpace::Definite), window, cx);
                    block
                })
            };
            canvas(make, |_, block, window, cx| block.into_iter().for_each(|mut b| b.paint(window, cx))).flex_none().w(px(w)).h(px(h))
        };
        div().flex().flex_col().w(px(w)).text_size(tx(TEXT)).text_color(c(FG)).children((0..self.blocks.len()).map(block)).into_any_element()
    }

    /// The paths of the places in files it tells.
    pub fn paths(&self) -> impl Iterator<Item = &String> {
        self.blocks.iter().flat_map(Block::flows).flat_map(|f| &f.places).map(|p| &p.path)
    }

    /// The commits it may name, and what is between two.
    pub fn revisions(&self) -> impl Iterator<Item = &str> {
        self.blocks.iter().flat_map(Block::flows).flat_map(|f| f.revisions.iter().map(|r| &f.text[r.clone()]))
    }

    /// Its first line.
    pub fn title(&self) -> String {
        let first = &self.blocks[..self.blocks.len().min(1)];
        let text = match first.first().map(|b| &b.what) {
            Some(What::Text(f)) => f.text.clone(),
            Some(What::Code { text, .. }) => text.clone(),
            _ => line_of(first).0,
        };
        text.lines().next().unwrap_or_default().to_owned()
    }

    /// It on one line, with where there is code in it.
    pub fn line(&self) -> (String, Vec<Range<usize>>) {
        line_of(&self.blocks)
    }
}

fn line_of(blocks: &[Block]) -> (String, Vec<Range<usize>>) {
    let (mut out, mut code) = (String::new(), Vec::new());
    let mut flow = |out: &mut String, f: &Flow| {
        code.extend(f.code().into_iter().map(|r| r.start + out.len()..r.end + out.len()));
        out.push_str(&f.text.replace('\n', " "));
    };
    for b in blocks {
        if !out.is_empty() {
            out.push(' ');
        }
        for (_, marker) in &b.markers {
            match marker {
                Marker::Number(n) => out.push_str(&format!("{n} ")),
                Marker::Task(done) => out.push_str(if *done { "☑ " } else { "☐ " }),
                Marker::Bullet => out.push_str("• "),
            }
        }
        match &b.what {
            What::Text(f) => flow(&mut out, f),
            What::Code { text, .. } => flow(&mut out, &Flow { text: text.clone(), parts: vec![(text.len(), Ink { code: true, ..Ink::default() })], ..Flow::default() }),
            What::Table { rows, .. } => {
                for (i, cell) in rows.iter().flatten().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    flow(&mut out, cell);
                }
            }
            What::Rule => out.push('―'),
        }
    }
    (out, code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> String {
        read(text).line().0
    }

    /// Its blocks: how far in each is, its marker, and its text.
    fn blocks(text: &str) -> Vec<(f32, Option<Marker>, String)> {
        let text_of = |b: &Block| match &b.what {
            What::Text(f) => f.text.clone(),
            What::Code { text, .. } => format!("code:{text}"),
            What::Table { rows, .. } => format!("table:{}", rows.iter().map(|r| r.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join("/")),
            What::Rule => "rule".into(),
        };
        blocks_of(text).iter().map(|b| (b.x, b.markers.first().map(|m| m.1.clone()), text_of(b))).collect()
    }

    /// The parts drawn unlike plain text.
    fn inks(text: &str) -> Vec<(String, Ink)> {
        let What::Text(f) = blocks_of(text).remove(0).what else { panic!("not a text") };
        let mut at = 0;
        assert_eq!(f.parts.iter().map(|p| p.0).sum::<usize>(), f.text.len(), "runs cover the text");
        let part = |&(len, ink): &(usize, Ink)| {
            at += len;
            (f.text[at - len..at].to_owned(), ink)
        };
        f.parts.iter().map(part).filter(|p| p.1 != Ink::default()).collect()
    }

    #[test]
    fn a_message_is_read_as_blocks() {
        let text = "## Why\nTwo **reasons**:\n\n1. one\n   - inner\n2. two\n\n```rust\nlet a = 1;\n\n  b\n```\n- [x] done\n- [ ] not\n\n> said\n\n---\n| a | b |\n|---|--:|\n| 1 | `2` |";
        let number = |n: &str| Some(Marker::Number(n.into()));
        assert_eq!(
            blocks(text),
            [
                (0., None, "Why".into()),
                (0., None, "Two reasons:".into()),
                (20., number("1."), "one".into()),
                (36., Some(Marker::Bullet), "inner".into()),
                (20., number("2."), "two".into()),
                (0., None, "code:let a = 1;\n\n  b".into()),
                (21., Some(Marker::Task(true)), "done".into()),
                (21., Some(Marker::Task(false)), "not".into()),
                (13., None, "said".into()),
                (0., None, "rule".into()),
                (0., None, "table:a|b/1|2".into()),
            ]
        );
        assert_eq!(line(text), "Why Two reasons: 1. one • inner 2. two let a = 1;    b ☑ done ☐ not said ― a b 1 2");
    }

    #[test]
    fn parts_of_a_text_are_told_apart() {
        let (bold, code) = (Ink { bold: true, ..Ink::default() }, Ink { code: true, ..Ink::default() });
        assert_eq!(inks("a **b** `c` *d* ~~e~~"), [
            ("b".into(), bold),
            ("c".into(), code),
            ("d".into(), Ink { italic: true, ..Ink::default() }),
            ("e".into(), Ink { strike: true, ..Ink::default() }),
        ]);
        assert_eq!(inks("**a `b`**"), [("a ".into(), bold), ("b".into(), Ink { bold: true, ..code })]);
        assert_eq!(inks("# T `c`"), [("T ".into(), bold), ("c".into(), Ink { bold: true, ..code })]);
        assert_eq!(inks("see [it](https://a.b/c) or https://d.e"), [("it".into(), Ink { link: true, ..Ink::default() }), ("https://d.e".into(), Ink { link: true, ..Ink::default() })]);
    }

    /// What is written in passing isn't taken for signs, and what isn't drawn as such is told.
    #[test]
    fn nothing_that_was_written_is_left_out() {
        for same in [
            "one\ntwo",
            "a Vec<String> and <div class=\"x\">",
            "Option<std::time::Duration>, not vector<std::string>",
            "1. done\n3. not done",
            "2) second\n3) third",
            "takes ~5 ms or ~10 ms",
            "some_snake_case and a * b * c",
            "2 < 3 && x",
            "[note]: see this",
            "as [1] says",
            "done[^1]",
            "```\nnot closed",
            "<!-- why -->",
        ] {
            let shown = match same.strip_prefix("```\n") {
                Some(code) => code.to_owned(),
                None => same.to_owned(),
            };
            assert_eq!(line(same), shown.replace('\n', " "), "{same:?}");
        }
        assert_eq!(blocks("one\ntwo\nthree")[0].2, "one\ntwo\nthree", "a line break stays one");
        assert_eq!(blocks("over\n---\nunder").len(), 3, "a line, not a heading");
        assert_eq!(line("[utils.ts:9](src/utils.ts#L9)"), "utils.ts:9 (src/utils.ts#L9)");
        assert_eq!(line("![a chart](https://a.b/c.png)"), "a chart (https://a.b/c.png)", "not loaded");
        assert_eq!(line("[run](javascript:alert)"), "run (javascript:alert)");
        assert_eq!(line("see <https://a.b/c>"), "see https://a.b/c");
        assert_eq!(line("[](https://a.b/c)"), "https://a.b/c");
        assert_eq!(line("[the docs](https://a.b/c \"part two\")"), "the docs (part two)");
        assert_eq!(line("1. [x] parser\n2. [ ] tests"), "1. ☑ parser 2. ☐ tests");
        assert_eq!(line("1. a\n1. b\n1. c"), "1. a 2. b 3. c", "counted where all are the same");
        // Beside the language of a block, what else its first line says.
        assert_eq!(line("```ts src/utils.ts:12\nfoo()\n```"), "src/utils.ts:12 foo()");
        assert_eq!(line("```let x = 1;\nlet y = 2;\n```"), "let x = 1; let y = 2;");
        assert_eq!(line("```let x = 1;"), "let x = 1;");
        assert_eq!(line("```foo(bar)\nbaz()\n```"), "foo(bar) baz()");
        assert_eq!(line("```console\nls\n```"), "ls");
        assert_eq!(line("-"), "• ");
        for odd in ["", " ", "\n\n", "#", ">", "|a|\n|-|", "- - a", "```", "\u{0}", "1.\n2.", "\r\na\r\nb"] {
            blocks_of(odd);
        }
    }

    #[test]
    fn what_is_deep_in_others_stays_in_the_card() {
        for deep in [">".repeat(60) + " said", "- ".repeat(40) + "item", "> 1. ".repeat(30) + "both", ">".repeat(5000) + " x"] {
            let all = blocks_of(&deep);
            let last = all.last().unwrap();
            assert!(last.x <= 130. && last.quotes.len() <= 10, "{} in, {} bars", last.x, last.quotes.len());
            assert!(last.markers.iter().all(|m| m.0 < last.x), "a marker is beside its text: {:?}", last.markers);
        }
    }

    #[test]
    fn a_quote_is_apart_from_the_one_over_it() {
        let bars = |text: &str| blocks_of(text).iter().map(|b| b.quotes.iter().map(|q| q.1).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(bars("> a\n>\n> b"), [[false], [true]], "one quote");
        assert_eq!(bars("> a\n\n> b"), [[false], [false]]);
        assert_eq!(bars("> a\n\n> > b"), [vec![false], vec![false, false]]);
        assert_eq!(bars("> a\n>\n> > b"), [vec![false], vec![true, false]]);
    }

    #[test]
    fn code_is_highlighted_where_it_is() {
        let What::Code { text, spans } = blocks_of("```ts\n// é\n\tconst a = 1\n```").remove(0).what else { panic!("no code") };
        assert_eq!(text, "// é\n    const a = 1");
        let styled: Vec<(&str, Style)> = spans.iter().map(|(r, s)| (&text[r.clone()], *s)).collect();
        assert_eq!(&styled[..2], [("// é", Style::Comment), ("const", Style::Keyword)]);
        let What::Code { text, spans } = blocks_of("```ts a.ts\nconst a = 1\n```").remove(0).what else { panic!("no code") };
        assert_eq!(&text[spans[0].0.clone()], "const", "under what its first line says");
    }

    /// Short of room, a table's columns are as wide as their longest words, and only short of that
    /// the widest narrower.
    #[cfg(feature = "dev-tools")]
    #[gpui::test]
    fn a_table_cuts_no_word_while_there_is_room(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            let text = window.text_system();
            let What::Table { rows, .. } = blocks_of("|File|Lines|Why|\n|-|-|-|\n|`utils.ts`|1,204|the warnings are joined here and nowhere else|").remove(0).what else { panic!("no table") };
            let word = |i: usize, w: &str| rows.iter().flat_map(|r| r[i].words()).find(|f| f.text == w).unwrap().width(text);
            let words = [word(0, "utils.ts"), word(1, "1,204").max(word(1, "Lines")), word(2, "warnings")];
            let mut cut = Vec::new();
            for w in (60..700).rev().step_by(7) {
                let c = Columns::new(&rows, w as f32, text);
                let total = c.widths.iter().sum::<f32>() + 4.;
                assert!(total <= w as f32 && c.widths.iter().all(|&w| w >= 0.), "{:?} in {w}", c.widths);
                let fits = |i: usize| c.widths[i] - 2. * c.pad >= words[i];
                let room = w as f32 - 4. - 6. * ux(CLOSE_PAD) >= words.iter().sum();
                assert_eq!((0..3).all(fits), room, "{:?} in {w}, the words {words:?}", c.widths);
                cut.extend((!fits(1)).then_some(w));
            }
            let least = words.iter().sum::<f32>();
            assert!(cut.iter().all(|&w| (w as f32) < least), "the narrowest column keeps its words longest: {cut:?}");
        });
    }

    #[test]
    fn a_commit_before_a_place_is_the_link() {
        let of = |text: &str| (read(text).revisions().map(str::to_owned).collect::<Vec<_>>(), read(text).paths().cloned().collect::<Vec<_>>());
        assert_eq!(of("`6960e94:src/a.ts:12` and src/b.ts:3"), (vec!["6960e94".to_owned()], vec!["src/b.ts".to_owned()]));
        assert_eq!(of("commit:6960941"), (vec!["6960941".to_owned()], vec![]));
        assert_eq!(of("`a 6960e94 b.ts:3` [6960e94](https://a.b)"), (vec![], vec!["a 6960e94 b.ts".to_owned(), "b.ts".to_owned()]));
    }

    #[test]
    fn a_folded_comment_says_its_first_line() {
        assert_eq!(read("Use `cap` **here**\nand there").title(), "Use cap here");
        assert_eq!(read("- one\n- two").title(), "one");
        assert_eq!(read("```\nlet a;\nb\n```").title(), "let a;");
    }
}

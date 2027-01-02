//! Markdown files as documents, and what changed between two versions of one: block by block, and
//! within a block word by word.

use super::*;
use dv_core::worddiff::{differences, paired, pieces};

/// Between blocks, and between the items of a list without space between them.
pub(super) const GAP: f32 = 11.;
pub(super) const TIGHT: f32 = 3.;
pub(super) const PICTURE_H: f32 = 56.;
/// Between what was struck out and what is there instead: a thin space.
pub const APART: char = '\u{2009}';
/// Texts of which more than this share changed on both sides are shown one under another.
const MOSTLY: f32 = 0.6;

pub(super) fn over_heading(depth: u8) -> f32 {
    match depth {
        1 | 2 => 22.,
        3 => 18.,
        _ => 14.,
    }
}

/// What happened to a text, or a part of it, from one version to another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mark {
    #[default]
    None,
    Added,
    Removed,
    /// Removed, and shown among what is there now.
    Cut,
}

impl Mark {
    fn kind(self) -> dv_core::model::LineKind {
        match self {
            Mark::None => dv_core::model::LineKind::Context,
            Mark::Added => dv_core::model::LineKind::Added,
            Mark::Removed | Mark::Cut => dv_core::model::LineKind::Removed,
        }
    }

    /// Under the words.
    pub(super) fn color(self) -> gpui::Hsla {
        ca(line_colors(self.kind()).emphasis)
    }

    /// Under the whole of it.
    pub fn ground(self) -> gpui::Hsla {
        line_colors(self.kind()).bg.map_or(ca(CLEAR), ca)
    }
}

/// `text`, read as a document.
pub fn read(text: &str) -> Vec<Block> {
    let options = ParseOptions { constructs: Constructs { frontmatter: true, ..Constructs::gfm() }, gfm_strikethrough_single_tilde: false, ..ParseOptions::gfm() };
    let Ok(Node::Root(root)) = markdown::to_mdast(text, &options) else { return Vec::new() };
    let mut mode = Mode { document: true, links: HashMap::new(), source: text };
    fn definitions(nodes: &[Node], out: &mut HashMap<String, String>) {
        for node in nodes {
            match node {
                Node::Definition(d) => drop(out.entry(d.identifier.clone()).or_insert_with(|| d.url.clone())),
                other => definitions(other.children().map_or(&[], Vec::as_slice), out),
            }
        }
    }
    definitions(&root.children, &mut mode.links);
    let mut reader = Reader { source: text, out: Vec::new(), markers: Vec::new(), lines: (0, 0), mode, in_quote: false };
    reader.blocks(&root.children, &In::default(), GAP, GAP);
    reader.out
}

/// The line that the title `#to` leads to is in.
pub fn title_line(blocks: &[Block], to: &str) -> Option<u32> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let title = |b: &Block| match &b.what {
        What::Text(Flow { level: Level::Heading(_), text, .. }) => Some((slug(text), b.lines.0)),
        _ => None,
    };
    let to = to.to_lowercase();
    blocks.iter().filter_map(title).find_map(|(name, line)| {
        let n = seen.entry(name.clone()).or_default();
        let own = if *n == 0 { name } else { format!("{name}-{n}") };
        *n += 1;
        (own == to).then_some(line)
    })
}

/// A title in an address, as GitHub has it.
fn slug(title: &str) -> String {
    let kept = title.trim().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'));
    kept.map(|c| if c == ' ' { '-' } else { c }).collect::<String>().to_lowercase()
}

/// What isn't drawn as anything else: as it is in the source, from line `first` on.
pub(super) fn source(lang: &str, text: &str, first: u32) -> What {
    let mut spans = Vec::new();
    let mut start = 0;
    for (line, styled) in text.split('\n').zip(snippet(lang, text).unwrap_or_default()) {
        spans.extend(styled.into_iter().map(|Span { start: a, end: b, style }| (start + a as usize..start + b as usize, style)));
        start += line.len() + 1;
    }
    let from = (first..).map(|no| (no, 0)).take(text.split('\n').count()).collect();
    What::Code { text: text.to_owned(), spans, drawn: Lines { language: lang.to_owned(), document: true, from, ..Lines::default() } }
}

impl Flow {
    /// Its words and signs, each with how it is drawn and where it leads.
    pub(super) fn tokens(&self) -> Vec<Token<'_>> {
        let mut out = Vec::new();
        let mut at = 0;
        for &(len, ink) in &self.parts {
            let mut from = at;
            for text in pieces(&self.text[at..at + len]) {
                out.push(Token { text, ink, of: self, at: from, to: self.links.iter().find(|l| l.0.contains(&from)).map(|l| &l.1) });
                from += text.len();
            }
            at += len;
        }
        out
    }

    fn put_token(&mut self, t: &Token, mark: Mark, was: Option<&SharedString>) {
        let start = self.text.len();
        self.put(t.text, Ink { mark, relinked: was.is_some(), ..t.ink });
        t.of.origins_of(t.at..t.at + t.text.len()).for_each(|o| self.come_from(Origin { at: start + o.at - t.at, gone: mark == Mark::Cut, ..o }));
        let on = start..self.text.len();
        let grow = |of: &mut Vec<(Range<usize>, SharedString)>, says: &SharedString| match of.last_mut().filter(|l| l.0.end == start && l.1 == *says) {
            Some(last) => last.0.end = on.end,
            None => of.push((on.clone(), says.clone())),
        };
        if let Some(to) = t.to.filter(|_| mark != Mark::Cut) {
            grow(&mut self.links, to);
            if let Some(was) = was {
                grow(&mut self.moved, &format!("{was} → {to}").into());
            }
        }
    }
}

pub(super) struct Token<'a> {
    pub(super) text: &'a str,
    pub(super) ink: Ink,
    /// The text it is in, and where.
    of: &'a Flow,
    at: usize,
    pub(super) to: Option<&'a SharedString>,
}

/// Two versions of a text.
struct Woven {
    /// The one in the other: what was removed struck out before what came instead of it. None where
    /// too little is left of it for that to be read.
    one: Option<Flow>,
    /// Each with what differs marked.
    old: Flow,
    new: Flow,
    /// Whether any word differs, and whether a link leads elsewhere.
    words: bool,
    links: bool,
}

fn weave(old: &Flow, new: &Flow) -> Woven {
    let (a, b) = (old.tokens(), new.tokens());
    let key = |t: &Token| (t.text.to_owned(), t.ink.bold, t.ink.italic, t.ink.strike, t.ink.code, t.ink.link);
    let mut runs = differences(&a.iter().map(key).collect::<Vec<_>>(), &b.iter().map(key).collect::<Vec<_>>());
    // A space or a sign between two changes is part of one.
    runs = runs.into_iter().fold(Vec::new(), |mut out: Vec<(Range<usize>, Range<usize>)>, (o, n)| {
        match out.last_mut() {
            Some(last) if n.start - last.1.end <= 3 && b[last.1.end..n.start].iter().flat_map(|t| t.text.chars()).filter(|c| !c.is_whitespace()).count() <= 1 => {
                (last.0.end, last.1.end) = (o.end, n.end)
            }
            _ => out.push((o, n)),
        }
        out
    });
    let empty = |of: &Flow| Flow { level: of.level, ..Flow::default() };
    let (mut one, mut was, mut now, mut links) = (empty(new), empty(old), empty(new), false);
    let (mut i, mut j) = (0, 0);
    for (o, n) in runs.iter().cloned().chain([(a.len()..a.len(), b.len()..b.len())]) {
        for (x, y) in a[i..o.start].iter().zip(&b[j..n.start]) {
            let elsewhere = x.to.filter(|x| y.to.is_some_and(|y| y != *x));
            links |= elsewhere.is_some();
            one.put_token(y, Mark::None, elsewhere);
            was.put_token(x, Mark::None, None);
            now.put_token(y, Mark::None, elsewhere);
        }
        for t in &a[o.clone()] {
            one.put_token(t, Mark::Cut, None);
            was.put_token(t, Mark::Removed, None);
        }
        if !o.is_empty() && !n.is_empty() {
            one.put(APART.encode_utf8(&mut [0; 4]), Ink::default());
        }
        for t in &b[n.clone()] {
            one.put_token(t, Mark::Added, None);
            now.put_token(t, Mark::Added, None);
        }
        (i, j) = (o.end, n.end);
    }
    let size = |of: &[Token], r: &Range<usize>| of[r.clone()].iter().map(|t| t.text.len()).sum::<usize>() as f32;
    let (gone, come) = (runs.iter().map(|r| size(&a, &r.0)).sum::<f32>(), runs.iter().map(|r| size(&b, &r.1)).sum::<f32>());
    let mostly = gone > MOSTLY * old.text.len() as f32 && come > MOSTLY * new.text.len() as f32;
    Woven { one: (!mostly).then_some(one), old: was, new: now, words: !runs.is_empty(), links }
}

/// A part of a document, in one version or in both.
pub struct Passage {
    /// The lines it is on each side (0, 0: none).
    pub old: (u32, u32),
    pub new: (u32, u32),
    pub shown: Shown,
    /// The same, though its number in a list is another.
    pub renumbered: bool,
    /// Which of the groups it is in that Git's unchanged lines keep level. Only within one are
    /// blocks beside each other that aren't versions of one.
    pub group: u32,
}

type Matches = Vec<(usize, usize)>;

pub enum Shown {
    Same {
        old: Option<Box<Block>>,
        new: Block,
    },
    Added(Block),
    Removed(Block),
    /// Both, each with what differs marked, and the one in the other where that can be read.
    Changed {
        one: Option<Box<Block>>,
        old: Box<Block>,
        new: Block,
        rows: Matches,
    },
}

impl Passage {
    pub fn is_change(&self) -> bool {
        !matches!(self.shown, Shown::Same { .. })
    }

    /// The title it is, and how deep.
    pub fn title(&self) -> Option<(u8, &str)> {
        let (Shown::Same { new: b, .. } | Shown::Added(b) | Shown::Removed(b) | Shown::Changed { new: b, .. }) = &self.shown;
        match &b.what {
            What::Text(Flow { level: Level::Heading(n), text, .. }) => Some((*n, text)),
            _ => None,
        }
    }
}

/// What a block is besides its text: only those alike are versions of one.
#[derive(Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Form {
    kind: u8,
    level: u8,
    containers: Vec<Container>,
    markers: Vec<u8>,
    alignment: Vec<u8>,
    language: String,
}

pub(super) fn form(b: &Block) -> Form {
    let (kind, level) = match &b.what {
        What::Text(Flow { level: Level::Heading(n), .. }) => (0, *n),
        What::Text(_) => (0, 0),
        What::Code { .. } => (1, 0),
        What::Table { .. } => (2, 0),
        What::Rule => (3, 0),
        What::Picture { .. } => (4, 0),
    };
    let marker = |m: &(f32, Marker)| match &m.1 {
        Marker::Bullet => 0,
        Marker::Number { .. } => 1,
        Marker::Task(done) => 2 + u8::from(*done),
    };
    let alignment = match &b.what {
        What::Table { align, .. } => align
            .iter()
            .map(|a| match a {
                AlignKind::Left => 1,
                AlignKind::Right => 2,
                AlignKind::Center => 3,
                _ => 0,
            })
            .collect(),
        _ => Vec::new(),
    };
    let language = match &b.what {
        What::Code { drawn, .. } => drawn.language.clone(),
        _ => String::new(),
    };
    Form { kind, level, containers: b.containers.clone(), markers: b.markers.iter().map(marker).collect(), alignment, language }
}

pub(super) fn texts(b: &Block) -> String {
    match &b.what {
        What::Text(f) => f.text.clone(),
        What::Code { text, .. } => text.clone(),
        What::Table { rows, .. } => rows.iter().map(|r| row_text(r) + "\n").collect(),
        What::Picture { says, at, w, image } => format!("{says} {at} {w:?} {:?}", image.as_ref().map(Picture::hash)),
        What::Rule => "―".to_owned(),
    }
}

fn row_text(row: &[Flow]) -> String {
    row.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" | ")
}

/// How the parts of a block's text are drawn, for two with the same words to be told apart.
pub(super) fn inks(b: &Block) -> Vec<(usize, u8)> {
    let bits = |i: &Ink| u8::from(i.bold) | u8::from(i.italic) << 1 | u8::from(i.strike) << 2 | u8::from(i.code) << 3 | u8::from(i.link) << 4;
    b.flows().iter().flat_map(|f| f.parts.iter().map(|p| (p.0, bits(&p.1)))).collect()
}

/// Whether the list that both blocks begin has another number to begin with.
fn begins_otherwise(old: &Block, new: &Block) -> bool {
    let first = |m: &Marker| if let Marker::Number { says, first: true } = m { Some(says.clone()) } else { None };
    old.markers.iter().zip(&new.markers).any(|(a, b)| first(&a.1).zip(first(&b.1)).is_some_and(|(a, b)| a != b))
}

/// Two versions of a block: what is shown of them, if anything differs.
pub(super) fn versions(old: &Block, new: &Block) -> Option<Shown> {
    let with = |of: &Block, what: What| Block { what, ..of.clone() };
    let changed = |one: Option<What>, a: What, b: What, rows| {
        Some(Shown::Changed { rows, one: one.map(|w| Box::new(with(new, w))), old: Box::new(with(old, a)), new: with(new, b) })
    };
    let alike = form(old) == form(new) && !begins_otherwise(old, new);
    if !alike && !matches!(old.what, What::Text(_)) {
        return changed(None, old.what.clone(), new.what.clone(), Vec::new());
    }
    match (&old.what, &new.what) {
        (What::Text(a), What::Text(b)) => {
            let w = weave(a, b);
            // A title of another depth, an item ticked or a list's other first number is shown both ways.
            let one = w.one.filter(|_| alike);
            (w.words || w.links || !alike).then(|| changed(one.map(What::Text), What::Text(w.old), What::Text(w.new), Vec::new()))?
        }
        (What::Table { rows: a, align: aa, .. }, What::Table { rows: b, align: ab, .. }) => {
            let t = weave_rows(a, b)?;
            let table = |(rows, marks): (Vec<Vec<Flow>>, Vec<Mark>), align: &Vec<AlignKind>| What::Table { rows, align: align.clone(), marks };
            changed(t.0.map(|t| table(t, ab)), table(t.1, aa), table(t.2, ab), t.3)
        }
        (What::Code { text: a, spans: sa, drawn: da }, What::Code { text: b, spans: sb, drawn: db }) => {
            if a == b {
                return None;
            }
            let ([one, a, b], rows) = weave_code((a, sa, da), (b, sb, db));
            changed(Some(one), a, b, rows)
        }
        (a, b) if a != b => changed(None, a.clone(), b.clone(), Vec::new()),
        _ => None,
    }
}

type Rows = (Vec<Vec<Flow>>, Vec<Mark>);

/// Two versions of a table: the one in the other, where they have the same columns, and each.
fn weave_rows(a: &[Vec<Flow>], b: &[Vec<Flow>]) -> Option<(Option<Rows>, Rows, Rows, Matches)> {
    let (ta, tb) = (a.iter().map(|r| row_text(r)).collect::<Vec<_>>(), b.iter().map(|r| row_text(r)).collect::<Vec<_>>());
    let names = comparison::unique_names(b);
    let old_names = comparison::unique_names(a);
    // A repeated first cell can dominate the similarity score. Keep exact
    // anchors, but compare the other cells in a gap for such rows.
    let values = |rows: &[Vec<Flow>], names: &HashMap<&str, usize>| {
        rows.iter()
            .map(|r| match r.first() {
                Some(c) if r.len() > 1 && !names.contains_key(c.text.as_str()) => row_text(&r[1..]).to_lowercase(),
                _ => row_text(r).to_lowercase(),
            })
            .collect::<Vec<_>>()
    };
    let (va, vb) = (values(a, &old_names), values(b, &names));
    let steps = same_name(steps(&ta, &tb, &va, &vb), |i, j| {
        a[i].first().is_some_and(|x| old_names.get(x.text.as_str()) == Some(&i) && names.get(x.text.as_str()) == Some(&j))
    });
    let (mut one, mut old, mut new): (Rows, Rows, Rows) = Default::default();
    let put = |to: &mut Rows, row: Vec<Flow>, mark: Mark| {
        to.0.push(row);
        to.1.push(mark);
    };
    let columns = a.first().map(Vec::len) == b.first().map(Vec::len);
    let (mut differs, mut readable) = (false, columns);
    let matches = steps.iter().filter_map(|&(i, j)| i.zip(j)).collect();
    for step in steps {
        match step {
            (Some(i), Some(j)) => {
                let cells: Vec<Woven> = a[i].iter().zip(&b[j]).map(|(x, y)| weave(x, y)).collect();
                differs |= !columns || cells.iter().any(|c| c.words || c.links);
                let of = |f: fn(&Woven) -> Flow| cells.iter().map(f).collect::<Vec<_>>();
                // A cell with nothing left of what it said has both one after another.
                let joined = |c: &Woven| c.one.clone().unwrap_or_else(|| both(&c.old, &c.new));
                put(&mut one, of(joined), Mark::None);
                let same = columns && cells.iter().all(|c| !c.words && !c.links);
                put(&mut old, if columns { of(|c| c.old.clone()) } else { a[i].clone() }, if same { Mark::None } else { Mark::Removed });
                put(&mut new, if columns { of(|c| c.new.clone()) } else { b[j].clone() }, if same { Mark::None } else { Mark::Added });
            }
            (Some(i), None) => {
                (differs, readable) = (true, readable && i > 0);
                let mut gone = a[i].clone();
                for f in &mut gone {
                    f.origins.iter_mut().for_each(|o| o.gone = true);
                }
                put(&mut one, gone, Mark::Removed);
                put(&mut old, a[i].clone(), Mark::Removed);
            }
            (None, Some(j)) => {
                (differs, readable) = (true, readable && j > 0);
                put(&mut one, b[j].clone(), Mark::Added);
                put(&mut new, b[j].clone(), Mark::Added);
            }
            (None, None) => {}
        }
    }
    differs.then_some((readable.then_some(one), old, new, matches))
}

/// Rows removed and added next to each other that `are` one, by what is in their first column, are
/// versions of it, however little else they share.
fn same_name(steps: Vec<(Option<usize>, Option<usize>)>, are: impl Fn(usize, usize) -> bool) -> Vec<(Option<usize>, Option<usize>)> {
    let mut out: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    for step in steps {
        if let (None, Some(j)) = step {
            // Only over those removed since the last row that both have: the order stays.
            let run = out.len() - out.iter().rev().take_while(|s| s.1.is_none()).count();
            if let Some(k) = (run..out.len()).find(|&k| out[k].0.is_some_and(|i| are(i, j))) {
                out[k].1 = Some(j);
                continue;
            }
        }
        out.push(step);
    }
    out
}

/// What was struck out, then what is there now.
fn both(old: &Flow, new: &Flow) -> Flow {
    let mut out = Flow { level: new.level, ..Flow::default() };
    old.tokens().iter().for_each(|t| out.put_token(t, Mark::Cut, None));
    if !old.text.is_empty() && !new.text.is_empty() {
        out.put(APART.encode_utf8(&mut [0; 4]), Ink::default());
    }
    new.tokens().iter().for_each(|t| out.put_token(t, Mark::Added, None));
    out
}

type Spans = Vec<(Range<usize>, Style)>;

/// Two versions of code: the removed lines over those that came instead, and each.
fn weave_code((a, sa, da): (&str, &Spans, &Lines), (b, sb, db): (&str, &Spans, &Lines)) -> ([What; 3], Matches) {
    #[derive(Default)]
    struct Out {
        text: String,
        spans: Spans,
        drawn: Lines,
    }
    impl Out {
        /// Adds line `i` of those of a version.
        fn line(&mut self, lines: &[(&str, usize)], i: usize, (spans, of): (&Spans, &Lines), mark: Mark, words: &[[u32; 2]]) {
            let (text, at) = lines[i];
            if !self.drawn.marks.is_empty() {
                self.text.push('\n');
            }
            let to = self.text.len();
            let from = spans.partition_point(|s| s.0.end <= at);
            let own = spans[from..].iter().take_while(|s| s.0.start < at + text.len());
            self.spans.extend(own.map(|(r, s)| (r.start.max(at) - at + to..r.end.min(at + text.len()) - at + to, *s)));
            self.drawn.words.extend(words.iter().map(|w| (to + w[0] as usize..to + w[1] as usize, mark)));
            self.drawn.from.push(of.from.get(i).copied().unwrap_or_default());
            let from = of.tabs.partition_point(|t| t.start < at);
            let own = of.tabs[from..].iter().take_while(|t| t.start < at + text.len());
            self.drawn.tabs.extend(own.map(|t| t.start - at + to..t.end - at + to));
            self.drawn.marks.push(mark);
            self.text.push_str(text);
        }
        fn done(self, both: bool) -> What {
            What::Code { text: self.text, spans: self.spans, drawn: Lines { document: true, both, ..self.drawn } }
        }
    }
    fn lines(text: &str) -> Vec<(&str, usize)> {
        text.split('\n').scan(0, |at, l| { let s = *at; *at += l.len() + 1; Some((l, s)) }).collect()
    }
    let (la, lb) = (lines(a), lines(b));
    let own = |of: &[(&str, usize)]| of.iter().map(|l| l.0.to_owned()).collect::<Vec<_>>();
    let (ta, tb) = (own(&la), own(&lb));
    let steps = steps(&ta, &tb, &ta, &tb);
    let (mut one, mut old, mut new) = (Out::default(), Out::default(), Out::default());
    // Lines added wait for the removed ones next to them.
    let mut waiting: Vec<(usize, Vec<[u32; 2]>)> = Vec::new();
    let matches = steps.iter().filter_map(|&(i, j)| i.zip(j)).collect();
    for step in steps {
        let same = matches!(step, (Some(i), Some(j)) if la[i].0 == lb[j].0);
        if same {
            waiting.drain(..).for_each(|(j, w)| one.line(&lb, j, (sb, db), Mark::Added, &w));
        }
        let (was, now) = match step {
            (Some(i), Some(j)) => dv_core::worddiff::changed_ranges(la[i].0, lb[j].0).unwrap_or_default(),
            _ => Default::default(),
        };
        if let Some(i) = step.0 {
            let mark = if same { Mark::None } else { Mark::Removed };
            old.line(&la, i, (sa, da), mark, &was);
            if !same {
                one.line(&la, i, (sa, da), mark, &was);
            }
        }
        if let Some(j) = step.1 {
            let mark = if same { Mark::None } else { Mark::Added };
            new.line(&lb, j, (sb, db), mark, &now);
            if same { one.line(&lb, j, (sb, db), mark, &now) } else { waiting.push((j, now)) }
        }
    }
    waiting.drain(..).for_each(|(j, w)| one.line(&lb, j, (sb, db), Mark::Added, &w));
    ([one.done(true), old.done(false), new.done(false)], matches)
}

/// How one list of texts became another: which became which, or was removed or added, in order.
fn steps(a: &[String], b: &[String], left: &[String], right: &[String]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (o, n) in differences(a, b).into_iter().chain([(a.len()..a.len(), b.len()..b.len())]) {
        out.extend((i..o.start).zip(j..n.start).map(|(i, j)| (Some(i), Some(j))));
        within(&left[o.clone()], &right[n.clone()], (o.start, n.start), &mut out);
        (i, j) = (o.end, n.end);
    }
    out
}

fn within(a: &[String], b: &[String], at: (usize, usize), out: &mut Vec<(Option<usize>, Option<usize>)>) {
    let pairs = paired(&a.iter().map(String::as_str).collect::<Vec<_>>(), &b.iter().map(String::as_str).collect::<Vec<_>>());
    between(pairs, at.0..at.0 + a.len(), at.1..at.1 + b.len(), out);
}

pub(super) fn between(pairs: Vec<(usize, usize)>, old: Range<usize>, new: Range<usize>, out: &mut Vec<(Option<usize>, Option<usize>)>) {
    let (mut i, mut j) = (old.start, new.start);
    for (x, y) in pairs {
        let (x, y) = (x + old.start, y + new.start);
        out.extend((i..x).map(|i| (Some(i), None)));
        out.extend((j..y).map(|j| (None, Some(j))));
        out.push((Some(x), Some(y)));
        (i, j) = (x + 1, y + 1);
    }
    out.extend((i..old.end).map(|i| (Some(i), None)));
    out.extend((j..new.end).map(|j| (None, Some(j))));
}

/// A document there is nothing to compare with: all of it the same, added or removed.
pub fn alone(blocks: Vec<Block>, shown: fn(Block) -> Shown, base: bool) -> Vec<Passage> {
    let passage = |b: Block| {
        let (old, new) = if base { (b.lines, (0, 0)) } else { ((0, 0), b.lines) };
        Passage { old, new, shown: shown(b), renumbered: false, group: 0 }
    };
    blocks.into_iter().map(passage).collect()
}

/// The lines of code, each with how it is drawn.
pub(super) fn code_lines<'a>(code: &'a str, spans: &[(Range<usize>, Style)]) -> Vec<(&'a str, Vec<TextRun>)> {
    let mut at = 0;
    let mut from = 0;
    code.split('\n')
        .map(|line| {
            while spans.get(from).is_some_and(|s| s.0.end <= at) {
                from += 1;
            }
            let own: Spans = spans[from..].iter().take_while(|s| s.0.start < at + line.len()).map(|(r, s)| (r.start.max(at) - at..r.end.min(at + line.len()) - at, *s)).collect();
            at += line.len() + 1;
            (line, code_runs(line, &own))
        })
        .collect()
}

pub(super) fn code_view(code: &str, spans: &[(Range<usize>, Style)], drawn: &Lines, lit: &[Lit], w: f32, laid: &Laid) -> gpui::Div {
    let (size, row) = code_size(true);
    let mut at = 0;
    let lines = code_lines(code, spans).into_iter().enumerate().flat_map(|(i, (line, mut runs))| {
        let mark = drawn.marks.get(i).copied().unwrap_or_default();
        let from = drawn.words.partition_point(|(r, _)| r.end <= at);
        for (r, m) in drawn.words[from..].iter().take_while(|(r, _)| r.start < at + line.len()) {
            runs = spots::restyled(runs, &(r.start.max(at) - at..r.end.min(at + line.len()) - at), |r| r.background_color = Some(m.color()));
        }
        let lit = spots::within(lit, at, line.len());
        runs = lit.iter().fold(spots::recolored(runs, &lit), |runs, l| spots::restyled(runs, &l.at, |r| r.background_color = Some(l.bg)));
        at += line.len() + 1;
        let line = div()
            .px(px(ux(CODE_PAD.0)))
            .min_h(px(row))
            .when(mark != Mark::None, |d| d.bg(mark.ground()))
            .child(StyledText::new(line.to_owned()).with_runs(runs));
        alignment::without(laid.before(i)).into_iter().chain([line])
    });
    div().w(px(w)).py(px(ux(CODE_PAD.1))).rounded(px(crate::ui::TAG_RADIUS)).overflow_hidden().bg(ca(CODE_SPAN_BG)).text_size(size).line_height(px(row)).children(lines.collect::<Vec<_>>())
}

/// `[!NOTE]` on the first line of a quote, as GitHub reads it: what the quote is.
pub(super) fn note(nodes: &[Node]) -> Option<(&'static str, usize)> {
    let Some(Node::Text(t)) = nodes.first() else { return None };
    let says = [("[!NOTE]", "Note"), ("[!TIP]", "Tip"), ("[!IMPORTANT]", "Important"), ("[!WARNING]", "Warning"), ("[!CAUTION]", "Caution")];
    let (sign, says) = says.into_iter().find(|s| t.value.starts_with(s.0))?;
    let rest = &t.value[sign.len()..];
    (rest.is_empty() || rest.starts_with('\n')).then(|| (says, sign.len() + usize::from(!rest.is_empty())))
}

impl Block {
    /// What tells it from others.
    pub fn key(&self) -> String {
        format!("{:?} {:?} {} {:?} {:?}", form(self), inks(self), texts(self), self.markers, self.flows().iter().map(|f| &f.links).collect::<Vec<_>>())
    }

    /// Whether it says itself which of its rows changed.
    pub fn tells_rows(&self) -> bool {
        match &self.what {
            What::Table { marks, .. } => !marks.is_empty(),
            What::Code { drawn, .. } => !drawn.marks.is_empty(),
            _ => false,
        }
    }

    /// How far in it begins.
    pub fn indent(&self) -> f32 {
        self.x
    }

    /// The space over it, and how high it is with that.
    pub fn over(&self) -> f32 {
        ux(self.gap)
    }

    /// The height of its first row, for what stands beside that.
    pub fn first_row(&self) -> f32 {
        match &self.what {
            What::Text(f) => f.level.row(),
            What::Code { .. } => code_size(true).1 + 2. * ux(CODE_PAD.1),
            What::Table { rows, .. } => rows.first().and_then(|r| r.first()).map_or(0., |c| c.level.row()) + 2. * ux(CELL_PAD.1),
            What::Picture { .. } => ux(PICTURE_H),
            What::Rule => ux(RULE_H),
        }
    }
}

impl Laid {
    pub fn height(&self) -> f32 {
        self.h
    }

    /// Whether it is the same laid out in `w`.
    pub fn is_same_in(&self, w: f32) -> bool {
        self.from.is_some_and(|from| w >= from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the rows removed; a cell can have several lines.
    #[test]
    fn a_table_is_copied_with_all_of_what_its_cells_say() {
        let table = |rest: &str| format!("|Key|Value|\n|-|-|\n|keep|a<br>b|\n{rest}");
        for (old, new) in [(table("|drop|old|\n"), table("")), (table("|drop|o<br>ld|\n|z|1|\n"), table("|z|1|\n"))] {
            let p = comparison::compare(&read(&old), &read(&new), &comparison::kept_in(&old, &new));
            let Shown::Changed { one: Some(one), .. } = &p[0].shown else { panic!("one table") };
            let said = one.said_in(true);
            let mut text = said.text.to_string();
            said.gone.iter().rev().for_each(|r| text.replace_range(r.start as usize..r.end as usize, ""));
            let rest = if new.contains("|z|") { "\nz\t1" } else { "" };
            assert_eq!(text, format!("Key\tValue\nkeep\ta\nb{rest}"));
        }
    }

    /// Each passage: how it is shown, with what was removed in [- -] and added in {+ +}.
    fn read_through(old: &str, new: &str) -> Vec<String> {
        let flow = |f: &Flow| {
            let mut at = 0;
            f.parts.iter().map(|&(len, ink)| {
                at += len;
                let t = &f.text[at - len..at];
                match ink.mark {
                    Mark::None if ink.relinked => format!("({t})"),
                    Mark::None => t.to_owned(),
                    Mark::Added => format!("{{+{t}+}}"),
                    Mark::Removed | Mark::Cut => format!("[-{t}-]"),
                }
            }).collect::<String>()
        };
        let text = |b: &Block| match &b.what {
            What::Text(f) => flow(f),
            What::Table { rows, marks, .. } => rows.iter().enumerate().map(|(i, r)| {
                let sign = match marks.get(i) { Some(Mark::Added) => "+", Some(Mark::Removed) => "-", _ => "" };
                sign.to_owned() + &r.iter().map(flow).collect::<Vec<_>>().join("|")
            }).collect::<Vec<_>>().join(" / "),
            What::Code { text, drawn, .. } => text.split('\n').enumerate().map(|(i, l)| match drawn.marks.get(i) {
                Some(Mark::Added) => format!("+{l}"),
                Some(Mark::Removed) => format!("-{l}"),
                _ => l.to_owned(),
            }).collect::<Vec<_>>().join(" / "),
            _ => texts(b),
        };
        comparison::compare(&read(old), &read(new), &comparison::kept_in(old, new)).iter().map(|p| match &p.shown {
            Shown::Same { new: b, .. } => text(b),
            Shown::Added(b) => format!("+ {}", text(b)),
            Shown::Removed(b) => format!("- {}", text(b)),
            Shown::Changed { one: Some(b), .. } => format!("~ {}", text(b)),
            Shown::Changed { old, new, .. } => format!("- {} + {}", text(old), text(new)),
        }).collect()
    }

    #[test]
    fn a_paragraph_wrapped_elsewhere_is_the_same() {
        assert_eq!(read_through("one two\nthree four\n", "one\ntwo three\nfour\n"), ["one two three four"]);
        assert_eq!(read_through("# T\n\na b c d e f g h\n", "# T\n\na b c x e f\ng h\n"), ["T", "~ a b c [-d-]\u{2009}{+x+} e f g h"]);
    }

    #[test]
    fn what_came_and_went_is_told_block_by_block() {
        assert_eq!(read_through("- one item\n- two item\n", "- one item\n- new thing\n- two item\n"), ["one item", "+ new thing", "two item"]);
        assert_eq!(read_through("1. first\n2. second\n", "1. zeroth\n2. first\n3. second\n"), ["+ zeroth", "first", "second"], "numbered anew, they are the same");
        assert_eq!(read_through("- [ ] ship it\n", "- [x] ship it\n"), ["- ship it + ship it"]);
        assert_eq!(read_through("## Title here\n", "### Title here\n"), ["- Title here + Title here"]);
    }

    #[test]
    fn a_link_that_leads_elsewhere_is_told() {
        assert_eq!(read_through("see [the docs](a.md) now\n", "see [the docs](b.md) now\n"), ["~ see (the docs) now"]);
        assert_eq!(read_through("see [the docs][d] now\n\n[d]: a.md\n", "see [the docs][d] now\n\n[d]: b.md\n"), ["~ see (the docs) now"]);
    }

    #[test]
    fn tables_and_code_go_by_rows_and_lines() {
        let table = |rows: &str| format!("|Name|Default|\n|-|-|\n{rows}");
        assert_eq!(
            read_through(&table("|retries|3|\n|timeout|30 s|\n"), &table("|retries|5|\n|backoff|2 s|\n|timeout|30 s|\n")),
            ["~ Name|Default / retries|[-3-]\u{2009}{+5+} / +backoff|2 s / timeout|30 s"]
        );
        assert_eq!(read_through("```sh\na b\nc d e f\n```\n", "```sh\na b\nc d e g\nh\n```\n"), ["~ a b / -c d e f / +c d e g / +h"]);
    }

    #[test]
    fn a_row_of_a_table_is_told_by_its_name() {
        let table = |rows: &str| format!("|Name|Default|Why|\n|-|-|-|\n{rows}");
        let (old, new) = (table("|delay|30 s|between all the attempts|\n|end|-|-|\n"), table("|delay|2 s|before the first retry|\n|most|10 min|longest|\n|end|-|-|\n"));
        let read = read_through(&old, &new).remove(0);
        assert!(read.contains(" / delay|[-30 s-]") || read.contains(" / delay|[-30-]"), "{read}");
        assert!(read.contains(" / +most|10 min|longest / end|-|-"), "{read}");
    }

    /// Over the Markdown of a real repository's history (`DV_MARKDOWN_REPO`, its last
    /// `DV_MARKDOWN_COMMITS`): what is shown of each change is all of both versions, in order.
    #[test]
    #[ignore = "needs a repository"]
    fn nothing_of_real_changes_is_lost() {
        let repo = std::env::var("DV_MARKDOWN_REPO").expect("a repository");
        let n = std::env::var("DV_MARKDOWN_COMMITS").unwrap_or("300".into());
        let git = |args: &[&str]| String::from_utf8_lossy(&std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().stdout).into_owned();
        let log = git(&["log", "--no-merges", "--diff-filter=M", "--format=@%H", "--name-only", "-n", &n, "--", "*.md", ":!*CHANGELOG*"]);
        let mut sha = "";
        let mut changes = Vec::new();
        for l in log.lines().filter(|l| !l.is_empty()) {
            match l.strip_prefix('@') {
                Some(s) => sha = s,
                None => changes.push((sha, l)),
            }
        }
        let without = |b: &Block, gone: Mark| {
            let flow = |f: &Flow| {
                let mut at = 0;
                let part = |&(len, ink): &(usize, Ink)| { at += len; (ink.mark != gone).then(|| &f.text[at - len..at]) };
                f.parts.iter().filter_map(part).collect::<String>().replace(APART, "")
            };
            match &b.what { What::Text(f) => Some(flow(f)), _ => None }
        };
        let check = |&(sha, path): &(&str, &str)| {
            let (old, new) = (git(&["show", &format!("{sha}^:{path}")]), git(&["show", &format!("{sha}:{path}")]));
            let diff = dv_core::parse::parse(git(&["diff", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", &format!("{sha}^"), sha, "--", path]).as_bytes()).unwrap();
            let kept = dv_core::doc::kept_lines(&diff, 0);
            let passages = comparison::compare(&read(&old), &read(&new), &kept);
            // What begins with the same unchanged line on both sides is level.
            let group = |base: bool, no: u32| passages.iter().find(|p| (if base { p.old } else { p.new }).0 == no).map(|p| p.group);
            for (o, n) in kept.iter().flat_map(|k| (0..k.len.min(10_000)).map(|i| (k.old + i, k.new + i))) {
                if let (Some(a), Some(b)) = (group(true, o), group(false, n)) {
                    assert_eq!(a, b, "{sha} {path}: {o} and {n}");
                }
            }
            for (text, base) in [(&old, true), (&new, false)] {
                let lines: Vec<_> = read(text).iter().map(|b| b.lines).collect();
                let shown: Vec<_> = passages.iter().map(|p| if base { p.old } else { p.new }).filter(|l| l.0 > 0).collect();
                assert_eq!(shown, lines, "{sha} {path}, base: {base}");
            }
            for p in &passages {
                if let Shown::Changed { one: Some(one), old, new, .. } = &p.shown {
                    let plain = |b: &Block| if let What::Text(f) = &b.what { Some(f.text.replace(APART, "")) } else { None };
                    // A space or a sign that both have can be told of either.
                    assert_eq!(without(one, Mark::Cut), plain(new), "{sha} {path}");
                    assert_eq!(without(one, Mark::Added), plain(old), "{sha} {path}");
                }
            }
        };
        std::thread::scope(|s| changes.chunks(changes.len().div_ceil(8).max(1)).for_each(|part| drop(s.spawn(move || part.iter().for_each(check)))));
        eprintln!("{} changes", changes.len());
    }

    #[test]
    fn words_made_bold_are_a_change() {
        assert_eq!(read_through("this is very important here\n", "this is **very important** here\n"), ["~ this is [-very important-]\u{2009}{+very important+} here"]);
    }
}

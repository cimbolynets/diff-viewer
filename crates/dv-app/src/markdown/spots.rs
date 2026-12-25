//! Where the text of a document's block is: in the source it was read from, and on screen once it is
//! laid out. For what is selected in it, and what is found.

use super::*;
use dv_core::Said;
use gpui::Hsla;

/// A stretch of a text as it is in the source, byte for byte: `len` bytes from `at` on, in line `line`
/// from byte `col` on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Origin {
    pub at: usize,
    pub len: usize,
    pub line: u32,
    pub col: u32,
    /// It is struck out: in the source of the version before.
    pub gone: bool,
}

/// A part of a text on a ground of its own: selected, or found.
#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub at: Range<usize>,
    pub bg: Hsla,
    pub fg: Option<Hsla>,
}

/// What is found in the source: at bytes `at` of line `no`, which reads `line`; of the version before
/// if it is `gone`.
pub struct Hit<'a> {
    pub no: u32,
    pub gone: bool,
    pub line: &'a str,
    pub at: Range<usize>,
}

/// What of `lit` is in the `len` bytes from `start` on, from there.
pub(super) fn within(lit: &[Lit], start: usize, len: usize) -> Vec<Lit> {
    let part = |l: &Lit| {
        let at = l.at.start.max(start)..l.at.end.min(start + len);
        (at.start < at.end).then(|| Lit { at: at.start - start..at.end - start, ..l.clone() })
    };
    lit.iter().filter_map(part).collect()
}

/// `runs` with what is `on` them drawn otherwise.
pub(super) fn restyled(runs: Vec<TextRun>, on: &Range<usize>, style: impl Fn(&mut TextRun)) -> Vec<TextRun> {
    let mut at = 0;
    let mut out = Vec::with_capacity(runs.len() + 2);
    for run in runs {
        let (a, b) = (on.start.clamp(at, at + run.len), on.end.clamp(at, at + run.len));
        let mut inner = TextRun { len: b - a, ..run.clone() };
        style(&mut inner);
        let end = at + run.len;
        out.extend([TextRun { len: a - at, ..run.clone() }, inner, TextRun { len: end - b, ..run }].into_iter().filter(|r| r.len > 0));
        at = end;
    }
    out
}

/// `runs` in the colours that `lit` asks for.
pub(super) fn recolored(runs: Vec<TextRun>, lit: &[Lit]) -> Vec<TextRun> {
    lit.iter().filter_map(|l| Some((&l.at, l.fg?))).fold(runs, |runs, (at, fg)| restyled(runs, at, |r| r.color = fg))
}

/// Of the `n` lines drawn of `code`, the last ones of which are its own: which of the source each is, and
/// how far in it begins there.
pub(super) fn code_lines(source: &str, code: &markdown::mdast::Code, n: usize) -> Vec<(u32, u32)> {
    let Some(at) = &code.position else { return vec![(0, 0); n] };
    let start = source[..at.start.offset].rfind('\n').map_or(0, |i| i + 1);
    let fenced = source[at.start.offset..].starts_with(['`', '~']);
    let written = source[start..at.end.offset].split('\n').map(|l| l.trim_end_matches('\r')).skip(usize::from(fenced));
    let first = at.start.line as u32 + u32::from(fenced);
    let own = code.value.split('\n').map(|l| l.trim_end_matches('\r')).zip(written).zip(first..);
    let own: Vec<(u32, u32)> = own.map(|((line, written), no)| if written.ends_with(line) { (no, (written.len() - line.len()) as u32) } else { (0, 0) }).collect();
    let mut out = vec![(0, 0); n.saturating_sub(own.len())];
    out.extend(own.into_iter().take(n));
    out
}

/// How long the entity at the start of `text` (`&lt;`) is.
fn entity(text: &str) -> Option<usize> {
    let end = text.bytes().take(34).position(|b| b == b';')?;
    let name = &text[1..end];
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#')).then_some(end + 1)
}

impl Flow {
    /// Adds `value`, its lines run on, which is what the source says from byte `offset`, in line `line`,
    /// up to `end`: there with signs that aren't in it (`\*`, or the `>` of a quote).
    pub(super) fn put_from(&mut self, value: &str, (offset, mut line): (usize, u32), end: usize, ink: Ink, source: &str) {
        let (mut at, end) = (offset, end.min(source.len()));
        let mut begins = source[..at].rfind('\n').map_or(0, |i| i + 1);
        let mut text = String::with_capacity(value.len());
        let start = self.text.len();
        for ch in value.chars().filter(|c| *c != '\r') {
            let ch = if ch == '\n' { ' ' } else { ch };
            while let Some(there) = source.get(at..end).and_then(|s| s.chars().next()) {
                let next = at + there.len_utf8();
                if there == ch {
                    self.come_from(Origin { at: start + text.len(), len: ch.len_utf8(), line, col: (at - begins) as u32, gone: false });
                    at = next;
                    break;
                }
                if there == '\n' {
                    (at, begins, line) = (next, next, line + 1);
                    if ch == ' ' {
                        break;
                    }
                } else if there == '&' && let Some(len) = entity(&source[at..end]) {
                    at += len;
                    break;
                } else {
                    at = next;
                }
            }
            text.push(ch);
        }
        self.put(&text, ink);
    }

    pub(super) fn come_from(&mut self, o: Origin) {
        match self.origins.last_mut() {
            Some(l) if l.at + l.len == o.at && l.line == o.line && l.col as usize + l.len == o.col as usize && l.gone == o.gone => l.len += o.len,
            _ => self.origins.push(o),
        }
    }

    /// Where its text at `at` is from.
    pub(super) fn origins_of(&self, at: Range<usize>) -> impl Iterator<Item = Origin> + '_ {
        let from = self.origins.partition_point(|o| o.at + o.len <= at.start);
        self.origins[from..].iter().take_while(move |o| o.at < at.end).map(move |o| {
            let (a, b) = (o.at.max(at.start), (o.at + o.len).min(at.end));
            Origin { at: a, len: b - a, col: o.col + (a - o.at) as u32, ..*o }
        })
    }

    fn found(&self, hit: &Hit) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for o in self.origins.iter().filter(|o| o.line == hit.no && o.gone == hit.gone) {
            let (from, col) = (o.at, o.col as usize);
            let (a, b) = (hit.at.start.max(col), hit.at.end.min(col + o.len));
            if a < b {
                let r = from + a - col..from + b - col;
                match out.last_mut().filter(|l| l.end == r.start) {
                    Some(last) => last.end = r.end,
                    None => out.push(r),
                }
            }
        }
        out
    }
}

/// A text of a block, where it is drawn.
struct Spot<'a> {
    /// Where it is in what the block says.
    at: usize,
    text: &'a str,
    runs: Vec<TextRun>,
    size: Pixels,
    row: f32,
    x: f32,
    y: f32,
    w: f32,
}

impl Spot<'_> {
    fn lines(&self, text: &WindowTextSystem) -> Vec<gpui::WrappedLine> {
        text.shape_text(self.text.to_owned().into(), self.size, &self.runs, Some(px(self.w.max(1.))), None).map(|l| l.into_vec()).unwrap_or_default()
    }
}

impl Block {
    /// The cells of a table, each with where it is in what the block says.
    pub(super) fn cells(&self) -> Vec<(usize, &Flow)> {
        let What::Table { rows, .. } = &self.what else { return Vec::new() };
        let mut at = 0;
        let mut one = |cell| {
            let from = at;
            at += 1 + Flow::len(cell);
            (from, cell)
        };
        rows.iter().flatten().map(&mut one).collect()
    }

    /// What it says, as it is copied: the cells of a table with tabs between them.
    pub fn said(&self) -> Said {
        self.said_in(false)
    }

    pub fn said_in(&self, unified: bool) -> Said {
        let (mut text, mut gone, mut tabs) = (String::new(), Vec::new(), Vec::new());
        let u = |r: Range<usize>| r.start as u32..r.end as u32;
        let mut cut = |at: usize, f: &Flow| gone.extend(f.marks().into_iter().filter(|m| m.1 == Mark::Cut).map(|m| u(at + m.0.start..at + m.0.end)));
        match &self.what {
            What::Text(f) => {
                cut(0, f);
                text = f.text.clone();
            }
            What::Table { rows, .. } => {
                self.cells().into_iter().for_each(|(at, f)| cut(at, f));
                let row = |r: &Vec<Flow>| r.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\t");
                text = rows.iter().map(row).collect::<Vec<_>>().join("\n");
            }
            What::Code { text: code, drawn, .. } => {
                text = code.clone();
                tabs = drawn.tabs.iter().map(|t| u(t.clone())).collect();
            }
            What::Picture { says, .. } => text = says.clone(),
            What::Rule => {}
        }
        // Whole removed rows in a unified block include one separator per
        // row. At the end take the preceding separator instead.
        // A cell can have several lines.
        let (marks, lens): (&[Mark], Vec<usize>) = match &self.what {
            What::Table { marks, rows, .. } if unified => (marks, rows.iter().map(|r| r.iter().map(|c| c.text.len() + 1).sum::<usize>().saturating_sub(1)).collect()),
            What::Code { drawn, .. } if drawn.both => (&drawn.marks, text.split('\n').map(str::len).collect()),
            _ => (&[], Vec::new()),
        };
        if !marks.is_empty() {
            let mut start = 0;
            let mut cut_from = None;
            for (len, mark) in lens.into_iter().zip(marks) {
                if *mark == Mark::Removed {
                    cut_from.get_or_insert(start);
                } else if let Some(from) = cut_from.take() {
                    gone.push(u(from..start));
                }
                start += len + 1;
            }
            if let Some(from) = cut_from {
                gone.push(u(from.saturating_sub(1)..text.len()));
            }
            gone.sort_unstable_by_key(|r| r.start);
        }
        Said { text: text.into(), gone: gone.into(), tabs: tabs.into() }
    }

    /// The narrowest recoverable source lines. Prefer current text when
    /// the selection covers both versions, as for a selection across blocks.
    pub fn source_lines(&self, range: Range<usize>) -> Option<(bool, (u32, u32))> {
        let mut spans = [(u32::MAX, 0u32); 2];
        let mut include = |gone: bool, no: u32, at: Range<usize>| {
            if no > 0 && at.start < range.end && range.start < at.end {
                let (lo, hi) = &mut spans[usize::from(gone)];
                *lo = (*lo).min(no);
                *hi = (*hi).max(no);
            }
        };
        match &self.what {
            What::Code { text, drawn, .. } => {
                let mut start = 0;
                for (i, (line, &(no, _))) in text.split('\n').zip(&drawn.from).enumerate() {
                    let end = start + line.len();
                    include(drawn.both && drawn.marks.get(i) == Some(&Mark::Removed), no, start..end + 1);
                    start = end + 1;
                }
            }
            What::Text(_) | What::Table { .. } => {
                let cells = if let What::Text(f) = &self.what { vec![(0, f)] } else { self.cells() };
                for (at, f) in cells {
                    for o in &f.origins {
                        include(o.gone, o.line, at + o.at..at + o.at + o.len);
                    }
                }
            }
            _ => {}
        }
        spans.into_iter().enumerate().find(|(_, s)| s.1 > 0).map(|(i, s)| (i == 1, s))
    }

    /// Where what is found is in what it says: nowhere, if it is something that isn't shown (where a
    /// link leads).
    pub fn found(&self, hit: &Hit) -> Vec<Range<usize>> {
        match &self.what {
            What::Text(f) => f.found(hit),
            What::Table { .. } => self.cells().into_iter().flat_map(|(at, f)| f.found(hit).into_iter().map(move |r| at + r.start..at + r.end)).collect(),
            What::Code { text, drawn, .. } => {
                let mut at = 0;
                let mut out = Vec::new();
                for (i, line) in text.split('\n').enumerate() {
                    let from = drawn.from.get(i).copied().unwrap_or_default();
                    // Both versions of its lines are there where those removed are looked for.
                    let gone = drawn.both && drawn.marks.get(i) == Some(&Mark::Removed);
                    if from.0 == hit.no && gone == hit.gone && let Some(written) = hit.line.get(from.1 as usize..) {
                        let (_, map) = crate::diff_pane::expand_tabs(written);
                        let to = |o: usize| crate::diff_pane::expanded_offset(written, map.as_deref(), o.saturating_sub(from.1 as usize).min(written.len())).min(line.len());
                        let r = at + to(hit.at.start)..at + to(hit.at.end);
                        out.extend((!r.is_empty()).then_some(r));
                    }
                    at += line.len() + 1;
                }
                out
            }
            _ => Vec::new(),
        }
    }

    /// Its texts, from its top left corner, laid out in `w`.
    fn spots(&self, w: f32, laid: &Laid, text: &WindowTextSystem) -> Vec<Spot<'_>> {
        let (x, y) = (ux(self.x), ux(self.gap));
        let inner = w - x;
        let of = |at: usize, f: &'_ Flow| (at, f.runs(FG, None), f.level.size(), f.level.row());
        match &self.what {
            What::Text(f) => {
                let (at, runs, size, row) = of(0, f);
                vec![Spot { at, text: &f.text, runs, size, row, x, y, w: inner }]
            }
            What::Table { rows, align, .. } => {
                let Some(c) = &laid.columns else { return Vec::new() };
                let n = rows.first().map_or(0, Vec::len);
                let left: Vec<f32> = c.widths.iter().scan(x + 1., |x, w| Some(std::mem::replace(x, *x + w + 1.))).collect();
                let top: Vec<f32> = c
                    .heights
                    .iter()
                    .enumerate()
                    .scan(y + 1., |y, (i, h)| {
                        *y += laid.before(i);
                        Some(std::mem::replace(y, *y + h + 1.))
                    })
                    .collect();
                let spot = |(k, (at, f)): (usize, (usize, &'_ Flow))| {
                    let (r, i) = (k / n, k % n);
                    let room = c.widths[i] - 2. * c.pad;
                    let w = c.cells[r][i].min(room);
                    let aside = match align.get(i) {
                        Some(AlignKind::Right) => room - w,
                        Some(AlignKind::Center) => (room - w) / 2.,
                        _ => 0.,
                    };
                    let (at, runs, size, row) = of(at, f);
                    (at, runs, size, row, left[i] + c.pad + aside, top[r] + ux(CELL_PAD.1), w, r * n + i)
                };
                let flat: Vec<&Flow> = rows.iter().flatten().collect();
                self.cells().into_iter().enumerate().map(spot).map(|(at, runs, size, row, x, y, w, k)| Spot { at, text: &flat[k].text, runs, size, row, x, y, w }).collect()
            }
            What::Code { text: code, spans, .. } => {
                let ((size, row), pad) = (code_size(true), (ux(CODE_PAD.0), ux(CODE_PAD.1)));
                let (mut at, mut y) = (0, y + pad.1);
                let mut out = Vec::new();
                for (i, (line, runs)) in document::code_lines(code, spans).into_iter().enumerate() {
                    y += laid.before(i);
                    let w = inner - 2. * pad.0;
                    let high = rows(line, &runs, w, size, text) as f32 * row;
                    out.push(Spot { at, text: line, runs, size, row, x: x + pad.0, y, w });
                    at += line.len() + 1;
                    y += high;
                }
                out
            }
            What::Picture { .. } | What::Rule => Vec::new(),
        }
    }

    /// The place in what it says that is nearest to (`x`, `y`) in it, laid out in `w`.
    pub fn offset_at(&self, (x, y): (f32, f32), w: f32, laid: &Laid, text: &WindowTextSystem) -> usize {
        let off = |at: f32, from: f32, len: f32| (from - at).max(at - from - len).max(0.);
        let spots = self.spots(w, laid, text).into_iter().map(|s| {
            let lines = s.lines(text);
            let h = lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum::<usize>() as f32 * s.row;
            (off(y, s.y, h), off(x, s.x, s.w), h, lines, s)
        });
        let nearest = spots.min_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(std::cmp::Ordering::Equal));
        let Some((_, _, h, lines, spot)) = nearest else {
            // A picture is before its middle, or after it.
            return if x > ux(self.x) + 80. { self.said().text.len() } else { 0 };
        };
        let (x, mut y) = ((x - spot.x).max(0.), (y - spot.y).clamp(0., (h - 0.5).max(0.)));
        let mut at = spot.at;
        for line in &lines {
            let high = (line.wrap_boundaries().len() + 1) as f32 * spot.row;
            if y < high {
                let there = line.closest_index_for_position(point(px(x), px(y)), px(spot.row)).unwrap_or_else(|i| i);
                return at + there.min(line.len());
            }
            y -= high;
            at += line.len() + 1;
        }
        spot.at + spot.text.len()
    }

    /// Where what it says at `range` is drawn, from its top left corner: a box for each row.
    pub fn boxes(&self, range: &Range<usize>, w: f32, laid: &Laid, text: &WindowTextSystem) -> Vec<Bounds<Pixels>> {
        let one = |s: Spot| {
            let (a, b) = (range.start.max(s.at), range.end.min(s.at + s.text.len()));
            let lines = if a < b { s.lines(text) } else { Vec::new() };
            let found = if a < b { boxes(lines.iter().map(|l| &***l), &(a - s.at..b - s.at), px(s.row)) } else { Vec::new() };
            found.into_iter().map(move |b| Bounds::new(b.origin + point(px(s.x), px(s.y)), b.size)).collect::<Vec<_>>()
        };
        self.spots(w, laid, text).into_iter().flat_map(one).collect()
    }
}

impl Flow {
    fn len(&self) -> usize {
        self.text.len()
    }
}

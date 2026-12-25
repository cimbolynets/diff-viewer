//! The HTML that Markdown documents have for what Markdown has no signs for: what stands in the middle,
//! what folds, pictures of a size. Other HTML is shown as it is written.

use super::document::{GAP, over_heading};
use super::*;

pub(super) enum Tag {
    /// With its attributes; one that ends at once too.
    Open(String, Vec<(String, String)>),
    Close(String),
    Comment,
}

/// A tag, or the text between two: with where in its HTML it is, and in which line.
enum Part<'a> {
    Tag(Tag),
    Text(&'a str, usize),
}

/// Those that begin a block, or end one.
const BLOCKS: [&str; 24] = [
    "p", "div", "center", "section", "article", "header", "footer", "main", "details", "summary", "blockquote", "ul", "ol", "li", "hr", "h1", "h2", "h3", "h4", "h5", "h6", "dl", "dt", "dd",
];
/// Those in a text that nothing is drawn for, but for what is in them.
const PLAIN: [&str; 17] = ["a", "span", "sub", "sup", "small", "big", "font", "u", "ins", "mark", "abbr", "cite", "q", "picture", "source", "br", "wbr"];

/// How a text in the tag `name` is drawn, which is drawn as `ink` around it.
fn inked(name: &str, ink: Ink) -> Option<Ink> {
    Some(match name {
        "b" | "strong" | "summary" | "dt" => Ink { bold: true, ..ink },
        "i" | "em" | "var" => Ink { italic: true, ..ink },
        "code" | "kbd" | "samp" | "tt" => Ink { code: true, ..ink },
        "s" | "del" | "strike" => Ink { strike: true, ..ink },
        "a" => Ink { link: true, ..ink },
        _ => return None,
    })
}

/// The tag that `text` starts with, and how long it is.
fn tag_at(text: &str) -> Option<(Tag, usize)> {
    if text.starts_with("<!--") {
        return Some((Tag::Comment, text.find("-->").map_or(text.len(), |i| i + 3)));
    }
    let (closes, inner) = match text.strip_prefix("</") {
        Some(inner) => (true, inner),
        None => (false, text.strip_prefix('<')?),
    };
    let n = inner.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'-').count();
    if n == 0 || !inner.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    // Components (`<Badge/>`) aren't HTML's.
    let name = inner[..n].to_owned();
    let mut attributes = Vec::new();
    let mut rest = &inner[n..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if let Some(after) = rest.strip_prefix('>') {
            let len = text.len() - after.len();
            return Some((if closes { Tag::Close(name) } else { Tag::Open(name, attributes) }, len));
        }
        let key = rest.find(|c: char| c.is_whitespace() || "=>/".contains(c))?;
        if key == 0 {
            return None;
        }
        let (name, after) = rest.split_at(key);
        rest = after.trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            (value, rest) = match after.chars().next()? {
                quote @ ('"' | '\'') => after[1..].split_once(quote)?,
                _ => after.split_at(after.find(|c: char| c.is_whitespace() || c == '>')?),
            };
        }
        attributes.push((name.to_ascii_lowercase(), unescaped(value)));
    }
}

/// The tag that `text` is, among other text.
pub(super) fn tag(text: &str) -> Option<Tag> {
    tag_at(text).filter(|t| t.1 == text.len()).map(|t| t.0)
}

/// The attributes of the tag that `text` starts with.
pub(super) fn attributes_of(text: &str) -> Option<Vec<(String, String)>> {
    if let Tag::Open(_, attributes) = tag_at(text)?.0 { Some(attributes) } else { None }
}

fn attribute<'a>(of: &'a [(String, String)], name: &str) -> Option<&'a str> {
    of.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
}

/// What an `img` says, where it is, and how wide it is to be.
pub(super) fn image(attributes: &[(String, String)]) -> (String, String, Option<f32>) {
    let of = |name| attribute(attributes, name).unwrap_or_default().to_owned();
    let w = attribute(attributes, "width").and_then(|w| w.trim_end_matches("px").parse().ok()).filter(|w| *w > 0.);
    (of("alt"), of("src"), w)
}

/// `&lt;` and the like, as what they stand for.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let stands = end.and_then(|end| match &rest[1..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "copy" => Some('©'),
            "middot" => Some('·'),
            "bull" => Some('•'),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            "rarr" => Some('→'),
            "larr" => Some('←'),
            n => {
                let n = n.strip_prefix('#')?;
                let code = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                code.and_then(char::from_u32)
            }
        });
        match stands.zip(end) {
            Some((ch, end)) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The parts of `html`; none if it has something that isn't drawn.
fn parts(html: &str) -> Option<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < html.len() {
        let rest = &html[at..];
        if let Some((tag, len)) = rest.starts_with('<').then(|| tag_at(rest)).flatten() {
            if let Tag::Open(name, _) | Tag::Close(name) = &tag {
                let known = |of: &[&str]| of.contains(&name.as_str());
                if !(known(&BLOCKS) || known(&PLAIN) || name == "img" || inked(name, Ink::default()).is_some()) {
                    return None;
                }
            }
            out.push(Part::Tag(tag));
            at += len;
            continue;
        }
        let len = rest.char_indices().skip(1).find(|c| c.1 == '<').map_or(rest.len(), |c| c.0);
        out.push(Part::Text(&rest[..len], at));
        at += len;
    }
    Some(out)
}

impl Flow {
    /// Adds the nodes of a document, which has them otherwise than a message: its lines are broken where
    /// the page ends, and its tags are drawn.
    pub(super) fn add_of_document(&mut self, nodes: &[Node], ink: Ink, mode: &Mode) {
        let mut open = Tags::default();
        for node in nodes {
            let ink = open.ink(ink);
            match node {
                Node::Text(t) => match &t.position {
                    Some(at) => self.put_from(&t.value, (at.start.offset, at.start.line as u32), at.end.offset, ink, mode.source),
                    None => self.put(&t.value.replace('\n', " "), ink),
                },
                Node::InlineCode(code) => {
                    let ink = Ink { code: true, ..ink };
                    let Some(at) = &code.position else { return self.put(&code.value, ink) };
                    let signs = mode.source[at.start.offset..].bytes().take_while(|b| *b == b'`').count();
                    self.put_from(&code.value, (at.start.offset + signs, at.start.line as u32), at.end.offset - signs, ink, mode.source);
                }
                Node::Link(link) => self.lead(&link.children, &link.url, ink, mode),
                Node::LinkReference(link) => match mode.links.get(&link.identifier) {
                    Some(url) => self.lead(&link.children, &url.clone(), ink, mode),
                    None => self.add(&link.children, ink, mode),
                },
                Node::Image(image) => self.name_picture(&image.alt, &image.url, ink),
                Node::ImageReference(image) => self.name_picture(&image.alt, mode.links.get(&image.identifier).map_or("", String::as_str), ink),
                Node::FootnoteReference(note) => self.put(&format!("[{}]", note.identifier), Ink { raw: true, ..ink }),
                Node::Html(written) => match tag(&written.value) {
                    Some(tag) if self.put_tag(&tag, ink, &mut open) => {}
                    _ => self.put(&written.value, Ink { raw: true, ..ink }),
                },
                other => self.add_node(other, ink, mode),
            }
        }
        open.end(0, self);
    }

    fn lead(&mut self, says: &[Node], url: &str, ink: Ink, mode: &Mode) {
        let start = self.text.len();
        self.add(says, Ink { link: true, ..ink }, mode);
        if self.text.len() == start {
            self.put(url, Ink { link: true, ..ink });
        }
        self.links.push((start..self.text.len(), url.to_owned().into()));
    }

    /// A picture in a text is told by what it says.
    fn name_picture(&mut self, says: &str, at: &str, ink: Ink) {
        self.put(&format!("[{}]", if says.is_empty() { at } else { says }), Ink { raw: true, ..ink });
    }

    /// Draws a tag that is in a text; `false`: it isn't one of those.
    fn put_tag(&mut self, tag: &Tag, ink: Ink, open: &mut Tags) -> bool {
        match tag {
            Tag::Comment => {}
            Tag::Open(name, _) if name == "br" => self.put("\n", ink),
            Tag::Open(name, attributes) if name == "img" => {
                let (says, at, _) = image(attributes);
                self.name_picture(&says, &at, ink);
            }
            Tag::Open(name, attributes) => match inked(name, ink) {
                Some(inner) => {
                    let to = attribute(attributes, "href").filter(|_| name == "a");
                    // An anchor leads nowhere.
                    let inner = if name == "a" && to.is_none() { ink } else { inner };
                    open.0.push((name.clone(), inner, to.map(|to| (self.text.len(), to.to_owned()))));
                }
                None => return PLAIN.contains(&name.as_str()),
            },
            Tag::Close(name) if inked(name, ink).is_some() => open.close(name, self),
            Tag::Close(name) => return PLAIN.contains(&name.as_str()),
        }
        true
    }
}

/// The tags begun in a text: how what is in each is drawn, and where a link began and leads.
#[derive(Default)]
struct Tags(Vec<Open>);

/// One of them: its name, how what is in it is drawn, and for a link, where in the text it began and
/// where it leads.
type Open = (String, Ink, Option<(usize, String)>);

impl Tags {
    fn ink(&self, around: Ink) -> Ink {
        self.0.last().map_or(around, |t| t.1)
    }

    fn close(&mut self, name: &str, flow: &mut Flow) {
        if let Some(at) = self.0.iter().rposition(|t| t.0 == name) {
            self.end(at, flow);
        }
    }

    /// Ends those from `at` on.
    fn end(&mut self, at: usize, flow: &mut Flow) {
        for (_, _, link) in self.0.drain(at..) {
            if let Some((start, to)) = link.filter(|l| l.0 < flow.text.len()) {
                flow.links.push((start..flow.text.len(), to.into()));
            }
        }
    }
}

impl Reader<'_> {
    /// Draws a block of HTML, which the source has from `offset` on; `false`: there is something in it
    /// that isn't drawn.
    pub(super) fn html(&mut self, html: &str, offset: usize, at: &In, gap: f32) -> bool {
        let Some(parts) = parts(html) else { return false };
        let source = self.source;
        // In a list or a quote, its lines begin further in than they do there.
        let as_written = source.get(offset..offset + html.len()) == Some(html);
        let mut line = self.lines.0;
        let mut seen = 0;
        let (mut flow, mut open) = (Flow { level: Level::Body, ..Flow::default() }, Tags::default());
        let mut own = (line, line);
        let mut first = true;
        // The lists it is in: the number of the last item, of one with numbers.
        let mut lists: Vec<Option<usize>> = Vec::new();
        let mut push = |this: &mut Self, what: What, lines: (u32, u32), over: f32| {
            this.lines = lines;
            this.push(what, at, if std::mem::take(&mut first) { gap } else { over });
        };
        for part in parts {
            match part {
                Part::Text(text, from) => {
                    line += html[seen..from].bytes().filter(|b| *b == b'\n').count() as u32;
                    seen = from;
                    let mut begins = from;
                    for (no, written) in (line..).zip(text.split('\n')) {
                        let words = written.trim();
                        let apart = no > line || written.starts_with(char::is_whitespace);
                        if apart && !flow.text.is_empty() && !flow.text.ends_with([' ', '\n']) {
                            flow.put(" ", open.ink(Ink::default()));
                        }
                        if !words.is_empty() {
                            if flow.text.trim().is_empty() {
                                own.0 = no;
                            }
                            own.1 = no;
                            let start = offset + begins + (written.len() - written.trim_start().len());
                            let ink = open.ink(Ink { bold: matches!(flow.level, Level::Heading(_)), ..Ink::default() });
                            match as_written {
                                true => flow.put_from(&unescaped(words), (start, no), start + words.len(), ink, source),
                                false => flow.put(&unescaped(words), ink),
                            }
                            if written.ends_with(char::is_whitespace) {
                                flow.put(" ", ink);
                            }
                        }
                        begins += written.len() + 1;
                    }
                }
                Part::Tag(tag) => {
                    let (name, opens) = match &tag {
                        Tag::Open(name, _) => (name.as_str(), true),
                        Tag::Close(name) => (name.as_str(), false),
                        Tag::Comment => continue,
                    };
                    let picture = match &tag {
                        Tag::Open(_, attributes) if name == "img" => Some(image(attributes)).filter(|i| !is_page(&i.1)),
                        _ => None,
                    };
                    let block = BLOCKS.contains(&name);
                    if !block && picture.is_none() {
                        flow.put_tag(&tag, open.ink(Ink::default()), &mut open);
                        continue;
                    }
                    // What was said so far is a block of its own.
                    let level = flow.level;
                    open.end(0, &mut flow);
                    let mut said = std::mem::replace(&mut flow, Flow { level: Level::Body, ..Flow::default() });
                    said.trim_end();
                    if !said.text.is_empty() {
                        let over = if let Level::Heading(n) = level { over_heading(n) } else { GAP };
                        push(self, What::Text(said), own, over);
                    }
                    if let Some((says, at, w)) = picture {
                        push(self, What::Picture { says, at, w, image: None }, (own.1.max(line), own.1.max(line)), GAP);
                        continue;
                    }
                    match name {
                        "hr" => push(self, What::Rule, (own.1.max(line), own.1.max(line)), GAP),
                        "ul" | "ol" if opens => lists.push((name == "ol").then_some(0)),
                        "ul" | "ol" => drop(lists.pop()),
                        "li" if opens => {
                            let marker = match lists.last_mut() {
                                Some(Some(n)) => {
                                    *n += 1;
                                    Marker::Number { says: format!("{n}."), first: false }
                                }
                                _ => Marker::Bullet,
                            };
                            self.markers = vec![(at.x, marker)];
                        }
                        _ if opens => {
                            if let Some(depth) = name.strip_prefix('h').and_then(|n| n.parse().ok()) {
                                flow.level = Level::Heading(depth);
                            } else if let Some(ink) = inked(name, Ink::default()) {
                                open.0.push((name.to_owned(), ink, None));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        open.end(0, &mut flow);
        flow.trim_end();
        if !flow.text.is_empty() {
            push(self, What::Text(flow), own, GAP);
        }
        self.markers.clear();
        true
    }
}

impl Flow {
    /// Without the space at its end.
    fn trim_end(&mut self) {
        let len = self.text.trim_end().len();
        while self.text.len() > len {
            let Some(last) = self.parts.last_mut() else { break };
            let more = last.0.min(self.text.len() - len);
            last.0 -= more;
            self.text.truncate(self.text.len() - more);
            if last.0 == 0 {
                self.parts.pop();
            }
        }
        self.origins.retain_mut(|o| {
            o.len = o.len.min(len.saturating_sub(o.at));
            o.len > 0
        });
        self.links.iter_mut().for_each(|l| l.0.end = l.0.end.min(len));
    }
}

#[cfg(test)]
mod tests {
    use super::super::document::read;
    use super::super::spots::Hit;
    use super::*;

    fn says(text: &str) -> Vec<String> {
        let one = |b: &Block| match &b.what {
            What::Text(Flow { level: Level::Heading(n), text, .. }) => format!("h{n} {text}"),
            What::Text(f) => f.text.clone(),
            What::Picture { says, at, w, .. } => format!("picture {says} {at} {w:?}"),
            What::Rule => "rule".to_owned(),
            What::Code { text, .. } => format!("code {text}"),
            What::Table { .. } => "table".to_owned(),
        };
        read(text).iter().map(one).collect()
    }

    #[test]
    fn what_documents_use_html_for_is_drawn() {
        assert_eq!(
            says("<p align=\"center\">\n  <img src=\"logo.svg\" alt=\"Logo\" width=\"120px\">\n</p>\n\n<h2>The <b>title</b></h2>\n"),
            ["picture Logo logo.svg Some(120.0)", "h2 The title"]
        );
        assert_eq!(says("<details>\n<summary>More &amp; more</summary>\n\nInside *it*.\n\n</details>\n"), ["More & more", "Inside it."]);
        assert_eq!(says("<!-- a remark -->\n\ntext\n"), ["text"]);
        assert_eq!(says("a<br>b with <kbd>Ctrl</kbd> and <sub>low</sub>\n"), ["a\nb with Ctrl and low"]);
        assert_eq!(says("<ul>\n<li>one</li>\n<li>two</li>\n</ul>\n"), ["one", "two"]);
    }

    #[test]
    fn other_html_is_as_it_is_written() {
        assert_eq!(says("<table><tr><td>1</td></tr></table>\n"), ["code <table><tr><td>1</td></tr></table>"]);
        assert_eq!(says("<Badge type=\"tip\" />\n"), ["code <Badge type=\"tip\" />"]);
        assert_eq!(says("see <Badge/> there\n"), ["see <Badge/> there"]);
    }

    /// Each time `word` is found in the source, what is lit of the text.
    fn lit(text: &str, word: &str) -> Vec<String> {
        let blocks = read(text);
        let mut out = Vec::new();
        for (no, line) in (1..).zip(text.split('\n')) {
            for (at, _) in line.match_indices(word) {
                for b in &blocks {
                    let said = b.said().text;
                    out.extend(b.found(&Hit { no, gone: false, line, at: at..at + word.len() }).into_iter().map(|r| said[r].to_owned()));
                }
            }
        }
        out
    }

    #[test]
    fn what_is_in_the_source_is_found_in_the_text() {
        assert_eq!(lit("# A word\n\nthe **word** and `word`\nword again\n", "word"), ["word"; 4]);
        assert_eq!(lit("> quoted word\n> more word\n\n- item word\n  next word\n", "word"), ["word"; 4]);
        assert_eq!(lit("|a|word|\n|-|-|\n|word|b|\n", "word"), ["word"; 2]);
        assert_eq!(lit("```ts\n\tlet word = 1;\n```\n", "word"), ["word"]);
        assert_eq!(lit("1 \\* 2 &lt; word \\_ word\n", "word"), ["word"; 2], "past signs that aren't shown");
        assert_eq!(lit("<p>\n  a <b>word</b>\n</p>\n", "word"), ["word"]);
        assert_eq!(lit("ščť word ľ word\n", "word"), ["word"; 2]);
        assert_eq!(lit("see [it](word.md)\n", "word"), Vec::<String>::new(), "where a link leads isn't shown");
        assert_eq!(lit("a**b**c abc\n", "b**c"), ["bc"], "over signs in it");
    }

    #[test]
    fn a_title_is_found_by_its_address() {
        let blocks = read("# One two\n\n## What's `new`?\n\n## One two\n");
        let line = |to| super::super::document::title_line(&blocks, to);
        assert_eq!([line("one-two"), line("whats-new"), line("one-two-1"), line("none")], [Some(1), Some(3), Some(5), None]);
    }
}

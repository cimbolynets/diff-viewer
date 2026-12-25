//! Places in files as compilers, tests and agents write them (`src/a.ts:73`): in the palette, and
//! in messages, where one that names a single file leads there. So does a commit (`6960e94`), or
//! what is between two (`6960e94..a1b2c3d`), to its diff.

use crate::commits_view::Selection;
use crate::review::{Review, ReviewEvent};
use crate::file_tab::FileRef;
use dv_core::DiffSpec;
use dv_core::commits::Named as Commit;
use gpui::{Context, SharedString};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

/// How much of a hash a comparison is called by, where a message has more of it.
const SHORT: usize = 10;

/// The line `rest`, which follows a path, begins with, and how long what tells it is: `:73`,
/// `:73:5`, `:73-80`, `#L73`, `#L73-L80`.
fn line_at(rest: &str) -> Option<(u32, usize)> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let start = if rest.starts_with("#L") { 2 } else { usize::from(rest.starts_with(':')) };
    let n = digits(&rest[start..]);
    let line = rest[start..start + n].parse().ok().filter(|&line| start > 0 && line > 0)?;
    let mut end = start + n;
    // A column, or the last line.
    while let Some(sign) = [":", "-L", "-", "–"].into_iter().find(|&s| rest[end..].strip_prefix(s).is_some_and(|r| digits(r) > 0)) {
        end += sign.len();
        end += digits(&rest[end..]);
    }
    Some((line, end))
}

/// The first line told in `text`, after some path: where, which, and up to where.
fn first_line(text: &str) -> Option<(usize, u32, usize)> {
    text.char_indices().skip(1).filter(|&(_, ch)| matches!(ch, ':' | '#')).find_map(|(i, _)| line_at(&text[i..]).map(|(line, n)| (i, line, i + n)))
}

/// The path in `text`, and the line told after it; a line only begun (`a.ts:`) isn't of the path.
pub fn split(text: &str) -> (&str, Option<u32>) {
    match first_line(text) {
        Some((path, line, end)) if text[end..].chars().all(|ch| ":-–L".contains(ch)) => (&text[..path], Some(line)),
        _ => (text.strip_suffix(':').unwrap_or(text), None),
    }
}

/// `path` as it is from `root`, a worktree it may have been written with.
pub fn inside<'a>(path: &'a str, root: Option<&Path>) -> &'a str {
    let from_root = root.and_then(Path::to_str).and_then(|r| path.strip_prefix(r)?.strip_prefix('/'));
    from_root.or_else(|| path.strip_prefix("./")).unwrap_or(path)
}

/// A place in a file, in a text.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub at: Range<usize>,
    pub path: String,
    pub line: u32,
}

/// The places `text` may tell, each with a line: a name alone is mostly just that. Each of the
/// ranges `code` is code: that is one place, if a file's name has spaces, else what is in it.
pub fn find(text: &str, code: &[Range<usize>]) -> Vec<Mention> {
    let mut out = Vec::new();
    let mut from = 0;
    for span in code {
        find_in(text, from..span.start, &mut out);
        let whole = &text[span.clone()];
        if let (path, Some(line)) = split(whole) && path.contains(char::is_whitespace) {
            out.push(Mention { at: span.clone(), path: path.to_owned(), line });
        }
        find_in(text, span.clone(), &mut out);
        from = span.end;
    }
    find_in(text, from..text.len(), &mut out);
    out
}

fn find_in(all: &str, part: Range<usize>, out: &mut Vec<Mention>) {
    let text = &all[part];
    for token in text.split_whitespace() {
        let mut at = token.as_ptr() as usize - all.as_ptr() as usize;
        let mut rest = token;
        while let Some((mut path, line, end)) = first_line(rest).map(|(i, line, end)| (&rest[..i], line, end)) {
            let ends = !rest[end..].starts_with(|ch: char| ch.is_alphanumeric() || ch == '_');
            // Signs around it, but for a folder's own: `(group)/page.ts`.
            while let Some(ch) = path.chars().next().filter(|ch| "([{<\"'`,;|*".contains(*ch)) {
                let closed = [('(', ')'), ('[', ']'), ('{', '}')].iter().any(|&(open, close)| open == ch && path.contains(close));
                if closed {
                    break;
                }
                path = &path[ch.len_utf8()..];
            }
            if ends && !path.is_empty() {
                let start = at + (path.as_ptr() as usize - rest.as_ptr() as usize);
                out.push(Mention { at: start..at + end, path: path.to_owned(), line });
            }
            at += end;
            rest = &rest[end..];
        }
    }
}

/// How long the hash `text` begins with is, with what comes after it (`6960e94~2`): none if that
/// goes on as a word, a name or a path.
fn hash_at(text: &str) -> Option<usize> {
    let mut end = text.bytes().take_while(u8::is_ascii_hexdigit).count();
    if !(7..=64).contains(&end) {
        return None;
    }
    // `6960e94^!` and `6960e94^-` are what that commit changed.
    while text[end..].starts_with(['^', '~']) && !text[end..].starts_with("^!") && !text[end..].starts_with("^-") {
        end += 1;
        end += text[end..].bytes().take_while(u8::is_ascii_digit).count();
    }
    let mut after = text[end..].chars();
    let goes_on = match after.next() {
        Some('-' | '.' | '/') => after.next().is_some_and(|ch| ch.is_alphanumeric() || ch == '_'),
        Some(ch) => ch.is_alphanumeric() || "_@{".contains(ch),
        None => false,
    };
    (!goes_on).then_some(end)
}

/// The commits `text` may name, by their hashes, and what is between two of them.
pub fn revisions(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut before = None;
    let mut from = 0;
    for (at, ch) in text.char_indices() {
        let begins = !before.replace(ch).is_some_and(|b: char| b.is_alphanumeric() || "_-./@#~^".contains(b));
        if at < from || !begins || !ch.is_ascii_hexdigit() {
            continue;
        }
        let rest = &text[at..];
        // Dots go on to another one, or it isn't known what they go on to.
        let word = rest.split(char::is_whitespace).next().unwrap_or_default();
        let len = match word.split_once("..") {
            Some((a, b)) if hash_at(a) == Some(a.len()) => {
                let b = b.strip_prefix('.').unwrap_or(b);
                match hash_at(b) {
                    Some(n) => Some(word.len() - b.len() + n),
                    None if b.starts_with(|ch: char| ch.is_alphanumeric()) => None,
                    None => Some(a.len()),
                }
            }
            _ => hash_at(rest),
        };
        if let Some(len) = len {
            out.push(at..at + len);
            from = at + len;
        }
    }
    out
}

/// The two ends of what is between commits, and whether from where they parted; none: one commit.
fn ends(name: &str) -> Option<(&str, &str, bool)> {
    let (a, b) = name.split_once("..")?;
    Some(b.strip_prefix('.').map_or((a, b, false), |b| (a, b, true)))
}

/// The only one of `files` that `path` is the end of.
fn named<'a>(path: &str, files: impl Iterator<Item = &'a str>) -> Named<'a> {
    let mut found = Named::None;
    for f in files {
        match f.strip_suffix(path) {
            Some(dir) if dir.ends_with('/') => found = if matches!(found, Named::None) { Named::One(f) } else { Named::Many },
            _ => {}
        }
    }
    found
}

#[derive(Debug, PartialEq)]
enum Named<'a> {
    None,
    One(&'a str),
    Many,
}

impl<'a> Named<'a> {
    fn one(self) -> Option<&'a str> {
        if let Named::One(f) = self { Some(f) } else { None }
    }
}

/// What the places in messages lead to, for the diff shown.
#[derive(Default)]
pub struct Leads {
    /// What they were looked up in ([`ShownDiff::source_serial`](crate::shown::ShownDiff::source_serial)).
    source: u64,
    /// The comments looked through for places ([`crate::comments::Comments::list_serial`]).
    comments: Option<u64>,
    /// All files of the version it shows, once one was named that isn't just a changed one's path.
    files: Option<Rc<Vec<String>>>,
    asked: bool,
    found: RefCell<HashMap<String, Option<String>>>,
}

/// The commits that messages name.
#[derive(Default)]
pub struct Commits {
    /// What was looked through for them, as [`Leads::comments`], and for which diff: after a fetch, say,
    /// there may be more.
    looked: Option<(u64, u64)>,
    /// Those found, by what they are called.
    known: HashMap<String, Commit>,
}

impl Review {
    /// What a commit that a message names, or two, lead to: what they say in short. None if git
    /// has no such commit.
    pub fn revision_named(&self, name: &str) -> Option<SharedString> {
        let subject = |name: &str| self.named.known.get(name).map(|c| c.subject.as_str());
        Some(match ends(name) {
            Some((a, b, _)) => format!("{} → {}", subject(a)?, subject(b)?).into(),
            None => {
                let commit = self.named.known.get(name)?;
                // The first one of a repository has nothing it is compared with, but in the list.
                if commit.parent.is_none() && self.listed_commit(&commit.sha).is_none() {
                    return None;
                }
                commit.subject.clone().into()
            }
        })
    }

    fn listed_commit(&self, sha: &str) -> Option<Selection> {
        let commit = Selection::Commit(sha.into());
        self.is_listed(&commit).then_some(commit)
    }

    /// Goes to the diff of the commit that `name` is, or of what is between two: to the commit in the
    /// list if it is one of those compared, else to a comparison of its own; Back returns. In a tab
    /// of its own if asked to.
    pub fn go_to_revision(&mut self, name: &str, own_tab: bool, cx: &mut Context<Self>) {
        // As it is written, unless that is all of it.
        let short = |name: &str, c: &Commit| if name.len() > SHORT { c.sha[..SHORT].to_owned() } else { name.to_owned() };
        let known = |name: &str| self.named.known.get(name).map(|c| (short(name, c), c));
        let (spec, listed) = match ends(name) {
            Some((a, b, parted)) => {
                let (Some((a, _)), Some((b, _))) = (known(a), known(b)) else { return };
                (Some(if parted { DiffSpec::merge_base(&a, &b) } else { DiffSpec::direct(&a, &b) }), None)
            }
            None => {
                let Some((name, commit)) = known(name) else { return };
                (commit.parent.is_some().then(|| DiffSpec::direct(&format!("{name}^"), &name)), self.listed_commit(&commit.sha))
            }
        };
        match (listed, spec) {
            (_, Some(spec)) if own_tab => cx.emit(ReviewEvent::Compare(spec)),
            // There already.
            (Some(commit), _) if *self.part_shown() == commit && self.selection == commit => {}
            (None, Some(spec)) if self.explicit.as_ref() == Some(&spec) && *self.part_shown() == Selection::All && self.selection == Selection::All => {}
            (Some(commit), _) => {
                cx.emit(ReviewEvent::Jump(self.look()));
                self.select(commit, cx);
            }
            (None, Some(spec)) => {
                cx.emit(ReviewEvent::Jump(self.look()));
                self.compare_from_here(spec, cx);
            }
            (None, None) => {}
        }
    }

    /// Asks git for the commits that comments here name, and aren't known yet.
    fn follow_named(&mut self, cx: &mut Context<Self>) {
        let looked = Some((self.comments.list_serial(), self.shown.serial));
        if self.named.looked == looked {
            return;
        }
        self.named.looked = looked;
        let messages = || self.comments.shown.iter().flat_map(|s| &s.thread.messages);
        let mut names: Vec<String> = Vec::new();
        for m in messages() {
            for name in crate::markdown::read(&m.text).revisions() {
                match ends(name) {
                    Some((a, b, _)) => names.extend([a.to_owned(), b.to_owned()]),
                    None => names.push(name.to_owned()),
                }
            }
        }
        names.retain(|n| !self.named.known.contains_key(n));
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return;
        }
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { dv_core::commits::named(&repo, &names) }).await;
            crate::pause("named").await;
            this.update(cx, |this, cx| {
                // Looked for again since, or in another repository.
                if this.named.looked != looked {
                    return;
                }
                // Without them the names are just text.
                this.named.known.extend(found.unwrap_or_default());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The file a message means by `path`: the one that is its path, else the only changed one it
    /// is the end of, or the only other one of the version shown.
    pub fn mentioned(&self, path: &str) -> Option<String> {
        if self.leads.source != self.shown.source_serial {
            return None;
        }
        if let Some(found) = self.leads.found.borrow().get(path) {
            return found.clone();
        }
        let from_root = self.inside(path);
        let changed = || self.shown.doc.iter().flat_map(|d| d.diff.files.iter().map(|f| f.path()));
        let all = || self.leads.files.iter().flat_map(|f| f.iter().map(String::as_str));
        let found = if changed().chain(all()).any(|f| f == from_root) {
            Some(from_root)
        } else if self.leads.files.is_none() {
            // It can be the path of one not listed yet.
            return None;
        } else if Path::new(path).is_absolute() {
            None
        } else {
            match named(from_root, changed()) {
                Named::None => named(from_root, all()).one(),
                in_diff => in_diff.one(),
            }
        };
        let found = found.map(str::to_owned);
        self.leads.found.borrow_mut().insert(path.to_owned(), found.clone());
        found
    }

    fn inside<'a>(&self, path: &'a str) -> &'a str {
        inside(path, self.info.as_ref().map(|i| i.root.as_path()))
    }

    /// Lists the files of the version shown if a comment here names another than a changed one by
    /// its path.
    pub(crate) fn follow_mentions(&mut self, cx: &mut Context<Self>) {
        self.follow_named(cx);
        if self.leads.source != self.shown.source_serial {
            self.leads = Leads { source: self.shown.source_serial, ..Leads::default() };
        }
        let comments = Some(self.comments.list_serial());
        if self.leads.asked || self.leads.comments == comments {
            return;
        }
        let Some(version) = self.version(false) else { return };
        self.leads.comments = comments;
        let changed: HashSet<&str> = self.shown.doc.iter().flat_map(|d| d.diff.files.iter().map(|f| f.path())).collect();
        let elsewhere = |path: &String| !changed.contains(self.inside(path));
        if !self.comments.shown.iter().flat_map(|s| &s.thread.messages).any(|m| crate::markdown::read(&m.text).paths().any(elsewhere)) {
            return;
        }
        self.leads.asked = true;
        let (repo, rev, source) = (self.repo.clone(), self.read_rev(&version), self.shown.source_serial);
        cx.spawn(async move |this, cx| {
            let files = cx.background_executor().spawn(async move { repo.list_files(rev.as_deref()) }).await;
            crate::pause("mentions").await;
            this.update(cx, |this, cx| {
                if this.leads.source == source {
                    // Not listed, there are still the changed ones.
                    this.leads.files = Some(Rc::new(files.unwrap_or_default()));
                    this.leads.found.borrow_mut().clear();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes to `line` of the file at `path`: in the diff if it changed and `whole` isn't asked for,
    /// else in a tab of its own.
    pub fn go_to_mention(&mut self, path: &str, line: u32, whole: bool, cx: &mut Context<Self>) {
        match (self.changed_at(path), self.version(false)) {
            (Some(file), _) if whole => self.open_whole(file, Some(line), true, cx),
            (Some(_), _) => {
                cx.emit(ReviewEvent::Jump(self.look()));
                self.show_file(path.to_owned(), Some(line), cx);
            }
            (None, Some(version)) => cx.emit(ReviewEvent::OpenFile { file: FileRef { path: path.to_owned(), version }, line: Some(line), keep: whole, preview: None }),
            (None, None) => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_after_a_path_is_told_apart() {
        for (text, path, line) in [
            ("src/a.ts:73", "src/a.ts", Some(73)),
            ("a.ts:73:5", "a.ts", Some(73)),
            ("a.ts:73-80", "a.ts", Some(73)),
            ("a.ts:73–80", "a.ts", Some(73)),
            ("a.ts#L73", "a.ts", Some(73)),
            ("a.ts#L73-L80", "a.ts", Some(73)),
            // On the way there.
            ("a.ts:", "a.ts", None),
            ("a.ts:73:", "a.ts", Some(73)),
            ("a.ts:73-", "a.ts", Some(73)),
            ("a.ts", "a.ts", None),
            ("a:b.ts", "a:b.ts", None),
            ("a:1b.ts", "a:1b.ts", None),
            ("a.ts:0", "a.ts:0", None),
            ("a.ts:99999999999", "a.ts:99999999999", None),
        ] {
            assert_eq!(split(text), (path, line), "{text}");
        }
    }

    #[test]
    fn places_are_found_in_a_text() {
        let found = |text: &str| find(text, &[]).into_iter().map(|m| (text[m.at].to_owned(), m.path, m.line)).collect::<Vec<_>>();
        let one = |all: &str, path: &str, line| vec![(all.to_owned(), path.to_owned(), line)];
        assert_eq!(found("See src/a.ts:12, please"), one("src/a.ts:12", "src/a.ts", 12));
        assert_eq!(found("(a.ts:12)."), one("a.ts:12", "a.ts", 12));
        assert_eq!(found("\"a.ts:12-14\";"), one("a.ts:12-14", "a.ts", 12));
        assert_eq!(found("at app/(group)/[id]/page.tsx:3:"), one("app/(group)/[id]/page.tsx:3", "app/(group)/[id]/page.tsx", 3));
        assert_eq!(found("(group)/page.tsx:3"), one("(group)/page.tsx:3", "(group)/page.tsx", 3));
        assert_eq!(found("é — č.ts:3"), one("č.ts:3", "č.ts", 3));
        assert_eq!(found("a.ts:1,b.ts:2").len(), 2);
        assert_eq!(found("a.ts:1/b.ts:2").last().unwrap().2, 2);
        assert_eq!(found("Makefile:12"), one("Makefile:12", "Makefile", 12), "whether there is one is seen then");
        for none in ["a.ts", "a.ts:12px", "", ":12", "x: 5"] {
            assert_eq!(found(none), [], "{none}");
        }
        // In code: with spaces it can be one, and what joins two isn't of either.
        let text = "in docs/My notes.md:7: a.ts:1/b.ts:2";
        let in_code = |code: &[Range<usize>]| find(text, code).into_iter().map(|m| text[m.at].to_owned()).collect::<Vec<_>>();
        assert_eq!(in_code(&[3..21, 23..29, 30..36]), ["docs/My notes.md:7", "notes.md:7", "a.ts:1", "b.ts:2"]);
        assert_eq!(in_code(&[]), ["notes.md:7", "a.ts:1", "/b.ts:2"]);
    }

    #[test]
    fn commits_are_found_in_a_text() {
        let found = |text: &'static str| revisions(text).into_iter().map(|at| &text[at]).collect::<Vec<_>>();
        for (text, name) in [
            ("Fixed in 6960e94.", "6960e94"),
            ("(6960e94d)", "6960e94d"),
            ("fix(6960E94D): x", "6960E94D"),
            ("commit:6960e94, and", "6960e94"),
            ("6960e94...", "6960e94"),
            ("6960e94^ has it", "6960e94^"),
            ("see 6960e94~2^2.", "6960e94~2^2"),
            ("6960e94..a1b2c3d", "6960e94..a1b2c3d"),
            ("6960e94^...a1b2c3d, say", "6960e94^...a1b2c3d"),
            ("é 6960e94 é", "6960e94"),
            ("6960e94's", "6960e94"),
            ("6960e94 - done", "6960e94"),
            ("20251222", "20251222"),
            ("git diff 6960e94^!", "6960e94"),
            ("6960e94^- is it", "6960e94"),
            ("6960e94:src/a.ts:12", "6960e94"),
        ] {
            assert_eq!(found(text), [name], "{text}");
        }
        assert_eq!(found("6960e94, a1b2c3d and 6960e94/a1b2c3d"), ["6960e94", "a1b2c3d"], "a path isn't one");
        for none in [
            "6960e9", "6960e94x", "x6960e94", "v1.0-3-g6960e94", "3e91aae0-ef63-4f35-9c5e-fdb3345ea99d", "a1b2c3d.ts", "src/6960e94", "#6960e94", "6960e94..main", "main..6960e94",
            "6960e94^{tree}", "6960e94@x", "6960e94_1", "", "..", "é",
        ] {
            assert_eq!(found(none), [""; 0], "{none}");
        }
        assert_eq!(ends("a..b"), Some(("a", "b", false)));
        assert_eq!((ends("a^...b"), ends("a")), (Some(("a^", "b", true)), None));
    }

    #[test]
    fn a_path_names_a_file_by_its_end() {
        let files = ["src/a.ts", "src/lib/a.ts", "src/lib/b.ts", "a.ts", "docs/extra.ts"];
        let named = |path| named(path, files.into_iter());
        assert_eq!(named("b.ts"), Named::One("src/lib/b.ts"));
        assert_eq!(named("lib/a.ts"), Named::One("src/lib/a.ts"));
        assert_eq!(named("a.ts"), Named::Many, "its own path isn't its end");
        assert_eq!(named("tra.ts"), Named::None, "not part of a name");
        assert_eq!(super::named("a.ts", files[..2].iter().copied()), Named::Many);
        assert_eq!(inside("/w/repo/src/a.ts", Some(Path::new("/w/repo"))), "src/a.ts");
        assert_eq!(inside("/w/repo2/src/a.ts", Some(Path::new("/w/repo"))), "/w/repo2/src/a.ts");
        assert_eq!(inside("./src/a.ts", None), "src/a.ts");
    }
}

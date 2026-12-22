//! What the reviewer has been through, kept beside a repository's comments in the app's folder
//! (`dv` neither reads nor writes it): the files marked viewed in each comparison, and how far
//! the answers to each comment are seen.

use crate::comments::{Message, Thread};
use crate::model::{Diff, FileDiff, LineKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The file [`Viewed`] is kept in.
pub const VIEWED_FILE: &str = "viewed.json";
/// The file [`Seen`] is kept in.
pub const SEEN_FILE: &str = "seen.json";
/// How often a comparison shown is noted so ([`Viewed::shown`]): a day, in seconds.
pub const SHOWN_EVERY: i64 = 24 * 60 * 60;

/// A file's change as a viewed mark knows it: its paths, status and modes, and its hunks, each
/// with its heading (the code it is in), its length and its lines with their kinds and line
/// ends, but not where they are in the file, so that a rebase that leaves the change as it was
/// keeps the mark. A binary file is known by its blobs, or, one git gives none for (untracked),
/// by `stat`.
pub fn change_of(diff: &Diff, f: &FileDiff, stat: Option<&str>) -> String {
    let mut h = sha1_smol::Sha1::new();
    let mut put = |bytes: &[u8]| {
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    };
    for part in [&f.old_path, &f.new_path, &f.old_mode, &f.new_mode] {
        put(&[part.is_some() as u8]);
        put(part.as_deref().unwrap_or_default().as_bytes());
    }
    put(&[f.status.letter() as u8, f.binary as u8]);
    if f.binary {
        put(f.index.as_deref().or(stat).unwrap_or_default().as_bytes());
    }
    for hunk in &f.hunks {
        put(diff.str_at(&hunk.section).as_bytes());
        put(&[hunk.old_count.to_le_bytes(), hunk.new_count.to_le_bytes()].concat());
        for line in hunk.lines.clone().map(|i| &diff.lines[i as usize]) {
            let kind = match line.kind {
                LineKind::Context => b' ',
                LineKind::Added => b'+',
                LineKind::Removed => b'-',
                LineKind::NoNewline => b'\\',
            };
            put(&[kind, line.cr as u8]);
            put(diff.line_text(line).as_bytes());
        }
    }
    h.digest().to_string()[..16].to_owned()
}

/// Which file one is by its old and its new path: that of the old one, whatever its name is now, or a
/// new one. A mark is of the same file under another name too, and of one that is gone.
pub fn which<'a>(old: Option<&'a str>, new: Option<&'a str>) -> (bool, &'a str) {
    (old.is_some(), old.or(new).unwrap_or_default())
}

/// Files marked viewed, by comparison (named as the app names it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Viewed {
    pub comparisons: BTreeMap<String, Marks>,
}

/// The files marked viewed in a comparison, and when one last was, or it was last shown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Marks {
    /// Unix seconds.
    pub marked: i64,
    pub files: Vec<Mark>,
}

/// A file marked viewed, by its paths, with the change it had then ([`change_of`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub old: Option<String>,
    pub new: Option<String>,
    pub change: String,
    /// What it was, once that is kept.
    pub sides: Option<Sides>,
}

/// What a file marked viewed was ([`crate::since_viewed`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sides {
    /// The blob it was compared with: none if it was new.
    pub on: Option<String>,
    /// Its copy ([`crate::comments::Store::viewed`]).
    pub was: String,
    /// Its old and new mode, as the diff said.
    pub modes: [Option<String>; 2],
}

/// Whether a file is marked viewed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    No,
    Yes,
    /// It was, and has changed since.
    Changed,
}

impl Viewed {
    /// How each of `files` (old path, new path, change) is marked in comparison `key`.
    pub fn of<'a>(&self, key: &str, files: impl Iterator<Item = (Option<&'a str>, Option<&'a str>, &'a str)>) -> Vec<View> {
        let marks = self.marks(key);
        files
            .map(|(old, new, change)| match marks.get(&which(old, new)) {
                None => View::No,
                Some(m) if m.change == change => View::Yes,
                Some(_) => View::Changed,
            })
            .collect()
    }

    /// Marks files viewed in comparison `key`, at `now`: each of an old and a new path with its
    /// change, or (none) not.
    pub fn set(&mut self, key: &str, files: &[(Option<&str>, Option<&str>, Option<&str>)], now: i64) {
        let marks = self.comparisons.entry(key.to_owned()).or_default();
        let set: HashSet<_> = files.iter().map(|&(old, new, _)| which(old, new)).collect();
        marks.files.retain(|m| !set.contains(&which(m.old.as_deref(), m.new.as_deref())));
        marks.files.extend(files.iter().filter_map(|&(old, new, change)| {
            Some(Mark { old: old.map(str::to_owned), new: new.map(str::to_owned), change: change?.to_owned(), sides: None })
        }));
        marks.marked = now;
        if marks.files.is_empty() {
            self.comparisons.remove(key);
        }
    }

    /// The marks of comparison `key`, by the file they are of ([`which`]).
    pub fn marks(&self, key: &str) -> HashMap<(bool, &str), &Mark> {
        self.comparisons.get(key).into_iter().flat_map(|m| &m.files).map(|f| (which(f.old.as_deref(), f.new.as_deref()), f)).collect()
    }

    /// Notes what files marked viewed in comparison `key` were: of those not marked otherwise since.
    pub fn keep_sides(&mut self, key: &str, of: Vec<Mark>) {
        let mut of: HashMap<_, _> = of.into_iter().map(|m| ((m.old, m.new, m.change), m.sides)).collect();
        for m in self.comparisons.get_mut(key).into_iter().flat_map(|m| &mut m.files) {
            if let Some(sides) = of.remove(&(m.old.clone(), m.new.clone(), m.change.clone())) {
                m.sides = sides;
            }
        }
    }

    /// The copies that marks are of ([`Sides::was`]).
    pub fn copies(&self) -> HashSet<&str> {
        self.comparisons.values().flat_map(|m| &m.files).filter_map(|m| Some(m.sides.as_ref()?.was.as_str())).collect()
    }

    /// Notes that comparison `key` is shown at `now`: its marks are kept as long as if one was
    /// made then. Once every [`SHOWN_EVERY`], not to write them each time: whether it was noted.
    pub fn shown(&mut self, key: &str, now: i64) -> bool {
        match self.comparisons.get_mut(key) {
            Some(m) if m.marked < now - SHOWN_EVERY => {
                m.marked = now;
                true
            }
            _ => false,
        }
    }

    /// Forgets the comparisons neither marked in nor shown since `before` (Unix seconds).
    pub fn forget_before(&mut self, before: i64) {
        self.comparisons.retain(|_, m| m.marked >= before);
    }
}

/// How far the answers to each comment are seen: by comment, the last message seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub comments: BTreeMap<u32, u32>,
}

impl Seen {
    /// The last message of `t` seen: as far as it was marked, and at least the user's own last
    /// one (answering sees what came before).
    pub fn seen_to(&self, t: &Thread) -> u32 {
        let own = t.messages.iter().rev().find(|m| m.agent.is_none()).map_or(0, |m| m.id);
        self.comments.get(&t.id).copied().unwrap_or(0).max(own)
    }

    /// The messages of `t` not seen yet: an agent's, after [`Seen::seen_to`].
    pub fn unseen<'a>(&self, t: &'a Thread) -> impl Iterator<Item = &'a Message> + 'a {
        let to = self.seen_to(t);
        t.messages.iter().filter(move |m| m.agent.is_some() && m.id > to)
    }

    /// Sees comment `id` up to message `to`; whether that is further than it was.
    pub fn see(&mut self, id: u32, to: u32) -> bool {
        let at = self.comments.entry(id).or_default();
        let further = to > *at;
        *at = (*at).max(to);
        further
    }

    /// Forgets the comments gone from `ids`, all there were at some moment: those numbered
    /// after them can be newer.
    pub fn keep_only(&mut self, ids: &HashSet<u32>) {
        let last = ids.iter().max().copied().unwrap_or(0);
        self.comments.retain(|id, _| *id > last || ids.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn changes(patch: &str) -> Vec<String> {
        let d = parse(patch.as_bytes()).unwrap();
        d.files.iter().map(|f| change_of(&d, f, None)).collect()
    }

    const HEAD: &str = "diff --git a/a.rs b/a.rs\nindex 111..222 100644\n--- a/a.rs\n+++ b/a.rs\n";

    /// Where a change is doesn't matter, nor which blobs hold it; what its lines are does,
    /// those around it too.
    #[test]
    fn a_change_is_its_lines_wherever_they_are() {
        let at = |start: u32, index: &str, added: &str, after: &str| {
            let head = HEAD.replace("111..222", index);
            changes(&format!("{head}@@ -{start},2 +{start},3 @@ fn f() {{\n before\n+{added}\n {after}\n"))[0].clone()
        };
        let mark = at(10, "111..222", "new();", "after();");
        assert_eq!(at(40, "333..444", "new();", "after();"), mark, "moved by a rebase");
        assert_ne!(at(10, "111..222", "newer();", "after();"), mark, "its line edited");
        assert_ne!(at(10, "111..222", "new();", "other();"), mark, "the code around it changed");
        let crlf = changes(&format!("{HEAD}@@ -10,2 +10,3 @@\n before\n+new();\r\n after();\n"))[0].clone();
        assert_ne!(crlf, changes(&format!("{HEAD}@@ -10,2 +10,3 @@\n before\n+new();\n after();\n"))[0], "its line end");
        let last = |patch: &str| changes(&format!("{HEAD}@@ -1 +1 @@\n-a\n+b\n{patch}"))[0].clone();
        assert_ne!(last("\\ No newline at end of file\n"), last(""), "the end of the file");
        // Where it is in the code does.
        let under = |heading: &str| changes(&format!("{HEAD}@@ -10,2 +10,3 @@ {heading}\n before\n+new();\n after();\n"))[0].clone();
        assert_ne!(under("fn f() {"), under("fn g() {"), "the same lines in another function");
        let together = changes(&format!("{HEAD}@@ -1,2 +1,4 @@\n a\n+x\n b\n+y\n"))[0].clone();
        let apart = changes(&format!("{HEAD}@@ -1 +1,2 @@\n a\n+x\n@@ -10 +11,2 @@\n b\n+y\n"))[0].clone();
        assert_ne!(together, apart, "lines that were together, apart");
    }

    /// A binary file is told by its blobs; one only renamed, or with only its mode changed, by
    /// its paths and modes.
    #[test]
    fn a_change_without_lines_is_its_blobs_paths_and_modes() {
        let binary = |index: &str| changes(&format!("diff --git a/i.png b/i.png\nindex {index} 100644\nBinary files a/i.png and b/i.png differ\n"))[0].clone();
        assert_ne!(binary("1..2"), binary("1..3"));
        let untracked = |stat: &str| {
            let d = parse(b"diff --git a/n.png b/n.png\nnew file mode 100644\nBinary files /dev/null and b/n.png differ\n").unwrap();
            change_of(&d, &d.files[0], Some(stat))
        };
        assert_ne!(untracked("4 1.2 3"), untracked("5 1.4 3"), "one git gives no blob for, by its stat");
        let mode = |m: &str| changes(&format!("diff --git a/r.sh b/r.sh\nold mode 100644\nnew mode {m}\n"))[0].clone();
        assert_ne!(mode("100755"), mode("120000"));
        let renamed = |to: &str| changes(&format!("diff --git a/a.rs b/{to}\nsimilarity index 100%\nrename from a.rs\nrename to {to}\n"))[0].clone();
        assert_ne!(renamed("b.rs"), renamed("c.rs"));
    }

    #[test]
    fn a_mark_is_of_a_files_change_in_its_comparison() {
        let mut v = Viewed::default();
        let files = |change: &'static str| [(Some("a.rs"), Some("a.rs"), change), (None, Some("a.rs"), "x"), (Some("b.rs"), None, "y")].into_iter();
        v.set("main...f", &[(Some("a.rs"), Some("a.rs"), Some("1"))], 100);
        assert_eq!(v.of("main...f", files("1")), [View::Yes, View::No, View::No]);
        assert_eq!(v.of("main...f", files("2")), [View::Changed, View::No, View::No]);
        assert_eq!(v.of("main..f", files("1")), [View::No; 3], "another comparison");
        // Renamed or gone, it is the same file; one that is new isn't.
        let one = |old: Option<&'static str>, new: Option<&'static str>| v.of("main...f", [(old, new, "3")].into_iter())[0];
        assert_eq!([one(Some("a.rs"), Some("z.rs")), one(Some("a.rs"), None), one(Some("z.rs"), Some("a.rs"))], [View::Changed, View::Changed, View::No]);
        // Marked again, it is of the change it has now; unmarked, it is no more.
        v.set("main...f", &[(Some("a.rs"), Some("a.rs"), Some("2"))], 200);
        assert_eq!(v.of("main...f", files("2"))[0], View::Yes);
        v.set("main...f", &[(Some("a.rs"), Some("a.rs"), None)], 300);
        assert_eq!(v, Viewed::default(), "a comparison without marks goes");
        // Those nothing was marked in for long go.
        v.set("old", &[(None, Some("a.rs"), Some("1"))], 100);
        v.set("new", &[(None, Some("a.rs"), Some("1"))], 500);
        v.forget_before(200);
        assert_eq!(v.comparisons.keys().collect::<Vec<_>>(), ["new"]);
    }

    /// A comparison shown is kept as long as one marked in: its time is of the day it was last shown.
    #[test]
    fn a_comparison_shown_is_kept_as_long_as_one_marked_in() {
        const DAY: i64 = 24 * 60 * 60;
        let mut v = Viewed::default();
        v.set("shown", &[(None, Some("a.rs"), Some("1"))], 100);
        assert!(!v.shown("shown", 100 + DAY / 2), "the same day");
        assert!(v.shown("shown", 100 + 2 * DAY));
        assert!(!v.shown("other", 100 + 2 * DAY), "nothing marked in it");
        v.forget_before(100 + DAY);
        assert!(v.comparisons.contains_key("shown"));
    }

    fn thread(messages: &[(u32, Option<&str>)]) -> Thread {
        let message = |&(id, agent): &(u32, Option<&str>)| Message { id, agent: agent.map(str::to_owned), text: format!("m{id}"), time: id as i64, edited: None, reviewed: None };
        Thread {
            id: 7,
            branch: "f".into(),
            commit: "c".into(),
            uncommitted: false,
            path: "a.rs".into(),
            side: crate::comments::Side::New,
            start: 1,
            end: 1,
            saved: "s".into(),
            resolved: None,
            last_message: messages.last().map_or(0, |m| m.0),
            messages: messages.iter().map(message).collect(),
        }
    }

    #[test]
    fn answers_after_the_users_last_word_are_unseen_until_seen() {
        let mut seen = Seen::default();
        let unseen = |seen: &Seen, t: &Thread| seen.unseen(t).map(|m| m.id).collect::<Vec<_>>();
        let asked = thread(&[(1, None)]);
        assert_eq!(unseen(&seen, &asked), Vec::<u32>::new());
        let answered = thread(&[(1, None), (2, Some("claude")), (3, Some("claude"))]);
        assert_eq!(unseen(&seen, &answered), [2, 3]);
        assert!(seen.see(7, 2));
        assert_eq!(unseen(&seen, &answered), [3]);
        assert!(!seen.see(7, 1), "seeing less sees nothing more");
        // Answering sees all before it.
        let replied = thread(&[(1, None), (2, Some("claude")), (3, Some("claude")), (5, None), (6, Some("codex"))]);
        assert_eq!(unseen(&seen, &replied), [6]);
        // Of a list of all there were then: those made since stay.
        seen.see(9, 1);
        seen.keep_only(&HashSet::from([3, 8]));
        assert_eq!(seen.comments.keys().copied().collect::<Vec<_>>(), [9]);
    }
}

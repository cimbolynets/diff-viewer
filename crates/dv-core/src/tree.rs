//! Folder trees: of changed files, with per-folder totals, and of all the files of a version.

use crate::model::Diff;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

#[derive(Debug, Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<usize>,
    additions: u64,
    deletions: u64,
    file_count: u64,
}

pub struct FileTree {
    root: Dir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeRowKind {
    /// `path` is the full folder path (the key for collapsing).
    Dir { path: String, open: bool },
    File { file: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub depth: u32,
    /// Folder label (single-child chains joined with `/`) or file name.
    pub label: String,
    pub kind: TreeRowKind,
    pub additions: u64,
    pub deletions: u64,
    pub file_count: u64,
    /// Where its files (or it) start among all of the tree's: a folder's are one after another.
    pub first: u64,
}

impl TreeRow {
    /// Its files' places among all of the tree's, in its order.
    pub fn files(&self) -> Range<usize> {
        self.first as usize..(self.first + self.file_count) as usize
    }
}

impl FileTree {
    pub fn build(diff: &Diff) -> FileTree {
        FileTree::build_with(diff, |_| true)
    }

    /// The tree of the files `keep` accepts (by index into `diff.files`).
    pub fn build_with(diff: &Diff, keep: impl Fn(usize) -> bool) -> FileTree {
        let mut root = Dir::default();
        for (i, f) in diff.files.iter().enumerate().filter(|&(i, _)| keep(i)) {
            let path = f.path();
            let parts: Vec<&str> = path.split('/').collect();
            let (a, d) = (f.counts().0 as u64, f.counts().1 as u64);
            let mut node = &mut root;
            node.additions += a;
            node.deletions += d;
            node.file_count += 1;
            for p in &parts[..parts.len() - 1] {
                node = node.dirs.entry((*p).to_owned()).or_default();
                node.additions += a;
                node.deletions += d;
                node.file_count += 1;
            }
            node.files.push(i);
        }
        FileTree { root }
    }

    /// Visible rows. Folders are open unless their path is in `collapsed`.
    pub fn rows(&self, diff: &Diff, collapsed: &HashSet<String>) -> Vec<TreeRow> {
        let mut out = Vec::new();
        walk(&self.root, "", (0, 0), diff, collapsed, &mut out);
        out
    }

    /// Files in tree order (folders first, then files, alphabetically).
    pub fn file_order(&self, diff: &Diff) -> Vec<usize> {
        let mut out = Vec::new();
        order(&self.root, diff, &mut out);
        out
    }

    /// The path of every folder there can be a row of, and its files ([`TreeRow::files`]).
    pub fn dirs(&self) -> Vec<(String, Range<usize>)> {
        let mut out = Vec::new();
        dirs(&self.root, "", 0, &mut out);
        out
    }
}

fn dirs(dir: &Dir, prefix: &str, mut first: usize, out: &mut Vec<(String, Range<usize>)>) {
    for (name, child) in &dir.dirs {
        let mut path = join(prefix, name);
        let mut node = child;
        while node.files.is_empty() && node.dirs.len() == 1 {
            let (n, c) = node.dirs.iter().next().unwrap();
            path = join(&path, n);
            node = c;
        }
        let files = first..first + node.file_count as usize;
        out.push((path.clone(), files.clone()));
        dirs(node, &path, first, out);
        first = files.end;
    }
}

/// The rows of `dir`, `depth` deep, whose files start at `first`.
fn walk(dir: &Dir, prefix: &str, (depth, mut first): (u32, u64), diff: &Diff, collapsed: &HashSet<String>, out: &mut Vec<TreeRow>) {
    for (name, child) in &dir.dirs {
        let mut label = name.clone();
        let mut path = join(prefix, name);
        let mut node = child;
        while node.files.is_empty() && node.dirs.len() == 1 {
            let (n, c) = node.dirs.iter().next().unwrap();
            label.push('/');
            label.push_str(n);
            path = join(&path, n);
            node = c;
        }
        let open = !collapsed.contains(&path);
        out.push(TreeRow {
            depth,
            label,
            kind: TreeRowKind::Dir { path: path.clone(), open },
            additions: node.additions,
            deletions: node.deletions,
            file_count: node.file_count,
            first,
        });
        if open {
            walk(node, &path, (depth + 1, first), diff, collapsed, out);
        }
        first += node.file_count;
    }
    for i in sorted_files(dir, diff) {
        let f = &diff.files[i];
        let name = f.path().rsplit('/').next().unwrap_or("").to_owned();
        out.push(TreeRow {
            depth,
            label: name,
            kind: TreeRowKind::File { file: i },
            additions: f.counts().0 as u64,
            deletions: f.counts().1 as u64,
            file_count: 1,
            first,
        });
        first += 1;
    }
}

fn sorted_files(dir: &Dir, diff: &Diff) -> Vec<usize> {
    let mut files = dir.files.clone();
    files.sort_by(|&a, &b| diff.files[a].path().cmp(diff.files[b].path()));
    files
}

fn order(dir: &Dir, diff: &Diff, out: &mut Vec<usize>) {
    for child in dir.dirs.values() {
        order(child, diff, out);
    }
    out.extend(sorted_files(dir, diff));
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() { b.to_owned() } else { format!("{a}/{b}") }
}

/// All the files of a version. Rows are made only of what the open folders show, so one with
/// many files costs no more than what is looked at.
#[derive(Debug, Default)]
pub struct PathTree {
    /// Sorted, so the files of a folder are next to each other.
    paths: Vec<String>,
}

impl PathTree {
    pub fn new(mut paths: Vec<String>) -> PathTree {
        paths.sort_unstable();
        paths.dedup();
        PathTree { paths }
    }

    /// The path of a row's file.
    pub fn path(&self, file: usize) -> &str {
        &self.paths[file]
    }

    /// How many files there are.
    pub fn files(&self) -> usize {
        self.paths.len()
    }

    /// Visible rows, as [`FileTree::rows`] has them. Folders are closed unless their path is in
    /// `open`.
    pub fn rows(&self, open: &HashSet<String>) -> Vec<TreeRow> {
        let mut out = Vec::new();
        self.walk(0..self.paths.len(), 0, 0, open, &mut out);
        out
    }

    /// The rows of the folder whose files are `files`, their paths being in it after `at` bytes.
    fn walk(&self, files: Range<usize>, at: usize, depth: u32, open: &HashSet<String>, out: &mut Vec<TreeRow>) {
        let row = |label: &str, kind, files: Range<usize>| TreeRow { depth, label: label.to_owned(), kind, additions: 0, deletions: 0, file_count: files.len() as u64, first: files.start as u64 };
        let (mut dirs, mut own) = (Vec::new(), Vec::new());
        let mut i = files.start;
        while i < files.end {
            match self.folder(i, at) {
                Some(name) => {
                    let end = i + self.paths[i..files.end].partition_point(|p| p[at..].starts_with(name));
                    dirs.push((name, i..end));
                    i = end;
                }
                None => {
                    own.push(i);
                    i += 1;
                }
            }
        }
        // By name: `a` before `a-b`, though `a-b/` sorts before `a/`.
        dirs.sort_by_key(|(name, _)| &name[..name.len() - 1]);
        for (name, files) in dirs {
            let mut to = at + name.len();
            // Alone in it, a folder is on the same row.
            while let Some(next) = self.folder(files.start, to).filter(|next| self.paths[files.end - 1][to..].starts_with(next)) {
                to += next.len();
            }
            let path = &self.paths[files.start][..to - 1];
            let is_open = open.contains(path);
            out.push(row(&path[at..], TreeRowKind::Dir { path: path.to_owned(), open: is_open }, files.clone()));
            if is_open {
                self.walk(files, to, depth + 1, open, out);
            }
        }
        out.extend(own.into_iter().map(|file| row(&self.paths[file][at..], TreeRowKind::File { file }, file..file + 1)));
    }

    /// The folder that file `i` is in under the one its path is in after `at` bytes, with its slash.
    fn folder(&self, i: usize, at: usize) -> Option<&str> {
        let rest = &self.paths[i][at..];
        rest.find('/').map(|n| &rest[..=n])
    }
}

/// The folders that `path` is in, from the outermost.
pub fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    #[test]
    fn compacts_single_child_folders_and_collapses() {
        let d = parse(b"diff --git a/src/a/b/x.ts b/src/a/b/x.ts\n--- a/src/a/b/x.ts\n+++ b/src/a/b/x.ts\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/src/c.ts b/src/c.ts\n--- a/src/c.ts\n+++ b/src/c.ts\n@@ -1 +1,2 @@\n-a\n+b\n+c\ndiff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-a\n+b\n").unwrap();
        let t = FileTree::build(&d);
        let rows = t.rows(&d, &HashSet::new());
        let view: Vec<_> = rows.iter().map(|r| (r.depth, r.label.as_str(), r.additions)).collect();
        assert_eq!(view, vec![(0, "src", 3), (1, "a/b", 1), (2, "x.ts", 1), (1, "c.ts", 2), (0, "README.md", 1)]);
        let collapsed: HashSet<String> = ["src/a/b".to_owned()].into();
        let rows = t.rows(&d, &collapsed);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1].kind, TreeRowKind::Dir { path: "src/a/b".into(), open: false });
        assert_eq!(t.file_order(&d), vec![0, 1, 2]);
        assert_eq!(t.dirs(), [("src".to_owned(), 0..2), ("src/a/b".to_owned(), 0..1)]);
    }

    #[test]
    fn a_tree_of_some_files_counts_only_those() {
        let d = parse(b"diff --git a/src/a/b/x.ts b/src/a/b/x.ts\n--- a/src/a/b/x.ts\n+++ b/src/a/b/x.ts\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/src/c.ts b/src/c.ts\n--- a/src/c.ts\n+++ b/src/c.ts\n@@ -1 +1,2 @@\n-a\n+b\n+c\ndiff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-a\n+b\n").unwrap();
        let t = FileTree::build_with(&d, |f| f != 0);
        let view: Vec<_> = t.rows(&d, &HashSet::new()).iter().map(|r| (r.depth, r.label.clone(), r.additions, r.file_count)).collect();
        assert_eq!(view, vec![(0, "src".to_owned(), 2, 1), (1, "c.ts".to_owned(), 2, 1), (0, "README.md".to_owned(), 1, 1)]);
        assert_eq!(t.file_order(&d), vec![1, 2]);
    }

    #[test]
    fn a_version_lists_what_its_open_folders_show() {
        let t = PathTree::new(["src/b.ts", "src/a/deep/x.ts", "README.md", "src/a-b/y.ts", "src/a/deep/w.ts", "lib/only/one.ts", "src/b.ts"].map(str::to_owned).to_vec());
        let view = |open: &[&str]| -> Vec<(u32, String, u64)> {
            t.rows(&open.iter().map(|o| (*o).to_owned()).collect()).into_iter().map(|r| (r.depth, r.label, r.file_count)).collect()
        };
        let row = |depth: u32, label: &str, n: u64| (depth, label.to_owned(), n);
        assert_eq!(view(&[]), [row(0, "lib/only", 1), row(0, "src", 4), row(0, "README.md", 1)]);
        assert_eq!(
            view(&["src", "src/a/deep"]),
            [row(0, "lib/only", 1), row(0, "src", 4), row(1, "a/deep", 2), row(2, "w.ts", 1), row(2, "x.ts", 1), row(1, "a-b", 1), row(1, "b.ts", 1), row(0, "README.md", 1)]
        );
        // Open, but in one that isn't.
        assert_eq!(view(&["src/a/deep"]).len(), 3);
        // What opens the way to a file.
        let open: HashSet<String> = folders_of("src/a/deep/x.ts").map(str::to_owned).collect();
        assert_eq!(open.len(), 3);
        let rows = t.rows(&open);
        let x = rows.iter().find(|r| r.label == "x.ts").unwrap();
        let TreeRowKind::File { file } = x.kind else { panic!("a file") };
        assert_eq!(t.path(file), "src/a/deep/x.ts");
        assert_eq!((PathTree::default().rows(&open).len(), folders_of("README.md").count()), (0, 0));
    }

    /// Whatever is collapsed, and of the files shown only.
    #[test]
    fn a_folder_knows_its_files() {
        let paths = ["a/b/c.ts", "a/b.ts", "a-1/x/y/z.ts", "a.ts", "B/q.ts", "a/b/d/e.ts", "z", "a/b/hidden.ts"];
        let patch: String = paths.map(|p| format!("diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -1 +1 @@\n-a\n+b\n")).concat();
        let d = parse(patch.as_bytes()).unwrap();
        let t = FileTree::build_with(&d, |f| f != 7);
        let order = t.file_order(&d);
        let of = |r: &TreeRow| order[r.files()].iter().map(|&f| paths[f]).collect::<Vec<_>>();
        for collapsed in [vec![], vec!["a/b"], vec!["a", "B"]] {
            for r in t.rows(&d, &collapsed.iter().map(|c| (*c).to_owned()).collect()) {
                match &r.kind {
                    TreeRowKind::File { file } => assert_eq!(of(&r), [paths[*file]]),
                    TreeRowKind::Dir { path, .. } => {
                        let mut under: Vec<_> = paths[..7].iter().copied().filter(|p| p.starts_with(&format!("{path}/"))).collect();
                        let mut has = of(&r);
                        under.sort_unstable();
                        has.sort_unstable();
                        assert_eq!(has, under, "{path}, {collapsed:?} collapsed");
                    }
                }
            }
        }
    }

    /// The same files, all open: the rows of both trees.
    #[test]
    fn both_trees_have_the_same_order() {
        let paths = ["a/b/c.ts", "a/b.ts", "a-1/x/y/z.ts", "a.ts", "B/q.ts", "a/b/d/e.ts", "z"];
        let patch: String = paths.map(|p| format!("diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -1 +1 @@\n-a\n+b\n")).concat();
        let d = parse(patch.as_bytes()).unwrap();
        let of_diff: Vec<_> = FileTree::build(&d).rows(&d, &HashSet::new()).into_iter().map(|r| (r.depth, r.label)).collect();
        let open = paths.iter().flat_map(|p| folders_of(p)).map(str::to_owned).collect();
        let of_paths: Vec<_> = PathTree::new(paths.map(str::to_owned).to_vec()).rows(&open).into_iter().map(|r| (r.depth, r.label)).collect();
        assert_eq!(of_paths, of_diff);
    }

    #[test]
    fn file_order_sorts_files_appended_out_of_order() {
        // Untracked files are appended after git's sorted output.
        let d = parse(b"diff --git a/src/b.ts b/src/b.ts\n--- a/src/b.ts\n+++ b/src/b.ts\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/z.md b/z.md\n--- a/z.md\n+++ b/z.md\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/src/a.ts b/src/a.ts\nnew file mode 100644\n--- /dev/null\n+++ b/src/a.ts\n@@ -0,0 +1 @@\n+x\n").unwrap();
        assert_eq!(FileTree::build(&d).file_order(&d), vec![2, 0, 1]);
    }
}

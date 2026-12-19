//! Folder tree of changed files with per-folder totals.

use crate::model::Diff;
use std::collections::{BTreeMap, HashSet};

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
            let (a, d) = (f.additions as u64, f.deletions as u64);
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
        walk(&self.root, "", 0, diff, collapsed, &mut out);
        out
    }

    /// Files in tree order (folders first, then files, alphabetically).
    pub fn file_order(&self, diff: &Diff) -> Vec<usize> {
        let mut out = Vec::new();
        order(&self.root, diff, &mut out);
        out
    }

    /// Paths of every folder row (for collapsing all folders).
    pub fn dir_paths(&self) -> Vec<String> {
        let mut out = Vec::new();
        dirs(&self.root, "", &mut out);
        out
    }
}

fn dirs(dir: &Dir, prefix: &str, out: &mut Vec<String>) {
    for (name, child) in &dir.dirs {
        let mut path = join(prefix, name);
        let mut node = child;
        while node.files.is_empty() && node.dirs.len() == 1 {
            let (n, c) = node.dirs.iter().next().unwrap();
            path = join(&path, n);
            node = c;
        }
        out.push(path.clone());
        dirs(node, &path, out);
    }
}

fn walk(dir: &Dir, prefix: &str, depth: u32, diff: &Diff, collapsed: &HashSet<String>, out: &mut Vec<TreeRow>) {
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
        });
        if open {
            walk(node, &path, depth + 1, diff, collapsed, out);
        }
    }
    for i in sorted_files(dir, diff) {
        let f = &diff.files[i];
        let name = f.path().rsplit('/').next().unwrap_or("").to_owned();
        out.push(TreeRow {
            depth,
            label: name,
            kind: TreeRowKind::File { file: i },
            additions: f.additions as u64,
            deletions: f.deletions as u64,
            file_count: 1,
        });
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
        assert_eq!(t.dir_paths(), vec!["src".to_owned(), "src/a/b".to_owned()]);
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
    fn file_order_sorts_files_appended_out_of_order() {
        // Untracked files are appended after git's sorted output.
        let d = parse(b"diff --git a/src/b.ts b/src/b.ts\n--- a/src/b.ts\n+++ b/src/b.ts\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/z.md b/z.md\n--- a/z.md\n+++ b/z.md\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/src/a.ts b/src/a.ts\nnew file mode 100644\n--- /dev/null\n+++ b/src/a.ts\n@@ -0,0 +1 @@\n+x\n").unwrap();
        assert_eq!(FileTree::build(&d).file_order(&d), vec![2, 0, 1]);
    }
}

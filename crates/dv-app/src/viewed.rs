//! Files marked viewed (V): a mark is of a file's change in the comparison shown
//! ([`dv_core::marks`]). A viewed file is folded, and unfolds once it is unmarked or changes.

use crate::commits_view::{CommitsState, Selection};
use crate::review::Review;
use dv_core::git::DiffSpec;
use dv_core::Target;
use dv_core::marks::View;
use gpui::{App, Context};
use std::path::Path;

/// Whether `name` is of what is checked out: it names another commit once that changes.
fn moves(name: &str) -> bool {
    name == "HEAD" || name.starts_with('@') || ["HEAD~", "HEAD^", "HEAD@"].iter().any(|p| name.starts_with(p))
}

impl Review {
    /// The comparison viewed marks are kept by: the one shown, by its names (a new commit or a
    /// rebase keeps its marks) but for those that move with the checkout, which are the commits
    /// they were; one of its commits; or the uncommitted changes of a worktree, on a commit.
    /// None in a file's own tab, and while what is shown isn't known.
    pub(crate) fn viewed_key(&self) -> Option<String> {
        if self.file.is_some() {
            return None;
        }
        let worktree = || self.info.as_ref().map(|i| i.root.display().to_string());
        match self.shown {
            Selection::All => {
                let spec = self.shown_spec.as_ref()?;
                let base = if moves(&spec.base) { self.old_side.clone()? } else { spec.base.clone() };
                Some(match &spec.target {
                    Target::Rev(t) => {
                        let target = if moves(t) { self.target_commit.clone()? } else { t.clone() };
                        DiffSpec { base, target: Target::Rev(target), ..spec.clone() }.range()
                    }
                    Target::WorkingTree => format!("{} in {}", DiffSpec { base, ..spec.clone() }.range(), worktree()?),
                })
            }
            Selection::Commit(i) => {
                let CommitsState::Ready(c) = &self.commits else { return None };
                Some(format!("commit {}", c.list.get(i)?.sha))
            }
            Selection::Wip => Some(format!("uncommitted on {} in {}", self.wip_side.as_ref()?, worktree()?)),
        }
    }

    fn common_dir(&self) -> Option<&Path> {
        self.info.as_ref().map(|i| i.common_dir.as_path())
    }

    /// Has the marks of the repository read, once it is known.
    pub(crate) fn want_marks(&self, cx: &mut App) {
        if let Some(common) = self.common_dir() {
            crate::marks::read(common, &self.repo, cx);
        }
    }

    /// How each file of the diff shown is marked: none while that isn't known.
    pub(crate) fn views_of(&self, cx: &App) -> Vec<View> {
        let (Some(doc), Some(key), Some(common)) = (self.doc.as_ref(), self.viewed_key(), self.common_dir()) else { return Vec::new() };
        let Some(kept) = crate::marks::of(common, cx) else { return Vec::new() };
        if doc.changes.len() != doc.diff.files.len() {
            return Vec::new();
        }
        kept.viewed.of(&key, doc.diff.files.iter().zip(&doc.changes).map(|(f, c)| (f.old_path.as_deref(), f.new_path.as_deref(), c.as_str())))
    }

    pub(crate) fn view(&self, file: usize) -> View {
        self.views.get(file).copied().unwrap_or_default()
    }

    /// Follows the marks: a file viewed since is folded, one that isn't any more unfolded.
    pub(crate) fn follow_views(&mut self, cx: &mut Context<Self>) {
        let views = self.views_of(cx);
        if views == self.views {
            return;
        }
        let was = std::mem::replace(&mut self.views, views);
        let Some(doc) = self.doc.as_ref() else { return };
        let viewed = |v: &[View], f: usize| v.get(f) == Some(&View::Yes);
        let turned: Vec<(usize, bool)> = (0..doc.diff.files.len())
            .filter(|&f| viewed(&was, f) != viewed(&self.views, f))
            .map(|f| (f, viewed(&self.views, f)))
            .filter(|&(f, fold)| doc.is_folded(f) != fold)
            .collect();
        match turned[..] {
            [] => {}
            // One, as F folds it: its header stays where it is.
            [(file, _)] => self.toggle_fold(file, cx),
            _ => {
                let at = self.current_file();
                let mut states: Vec<Option<(bool, bool)>> = vec![None; doc.diff.files.len()];
                for &(f, fold) in &turned {
                    states[f] = Some((fold, doc.is_card_open(f)));
                }
                if let Some(doc) = self.doc.as_mut() {
                    doc.set_displays(|f| states[f]);
                }
                self.rows_changed();
                if let Some(f) = at {
                    self.file_to_top(f, cx);
                }
            }
        }
        cx.notify();
    }

    /// Marks file `file` viewed, or not any more.
    pub fn toggle_viewed(&mut self, file: usize, cx: &mut Context<Self>) {
        let (Some(common), Some(key), Some(doc)) = (self.common_dir().map(Path::to_owned), self.viewed_key(), self.doc.as_ref()) else { return };
        let (Some(f), Some(change)) = (doc.diff.files.get(file), doc.changes.get(file)) else { return };
        let mark = (self.view(file) != View::Yes).then(|| change.clone());
        let (old, new) = (f.old_path.clone(), f.new_path.clone());
        crate::marks::change_viewed(&common, cx, |v| v.set(&key, old.as_deref(), new.as_deref(), mark.as_deref(), dv_core::comments::now()));
        // Folded now, not once the other tabs hear of it.
        self.follow_views(cx);
    }

    /// Unmarks every file of the comparison shown.
    pub fn clear_viewed(&mut self, cx: &mut Context<Self>) {
        let (Some(common), Some(key)) = (self.common_dir().map(Path::to_owned), self.viewed_key()) else { return };
        crate::marks::change_viewed(&common, cx, |v| {
            v.comparisons.remove(&key);
        });
        self.follow_views(cx);
    }

    /// V: marks the current file viewed, or not any more.
    pub fn toggle_viewed_current(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.current_file() {
            self.toggle_viewed(file, cx);
            self.went_to(file);
        }
    }

    /// ⇧V: goes to the next file not viewed, after the current one.
    pub fn next_unviewed(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else { return };
        let order = &doc.order;
        let from = self.current_file().and_then(|f| order.iter().position(|&o| o as usize == f)).map_or(0, |i| i + 1);
        let next = (0..order.len()).map(|i| order[(from + i) % order.len()] as usize).find(|&f| self.view(f) != View::Yes);
        match next {
            Some(file) => self.go_to_file(file, cx),
            None => self.say("All files viewed".into(), cx),
        }
    }

    /// How many of the files shown are viewed, where files are marked.
    pub(crate) fn viewed_shown(&self) -> Option<usize> {
        let doc = self.doc.as_ref().filter(|d| !d.changes.is_empty() && self.viewed_key().is_some())?;
        Some(doc.order.iter().filter(|&&f| self.view(f as usize) == View::Yes).count())
    }
}

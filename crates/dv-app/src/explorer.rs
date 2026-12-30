//! The side panel beside a file: the project's files as the file's version has them. Tabs of one
//! version share a tree, so going from file to file leaves it as it is.

use crate::diff_pane::eid;
use crate::file_tab::{FileRef, Version};
use crate::review::{MenuTarget, Review, ReviewEvent, app_icon};
use crate::side_panel::{TreeAt, dir_row, first_seen, tree_layout};
use crate::theme::*;
use crate::ui::{PANEL_HEAD_H, PANEL_INSET, PANEL_TEXT, ROW_END, RowExt, TipExt, heading, icon_button_if, list_line};
use crate::vlist::Layout;
use dv_core::Repo;
use dv_core::model::FileStatus;
use dv_core::tree::{PathTree, TreeRow, TreeRowKind, folders_of};
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, EntityId, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, point, prelude::FluentBuilder, px,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The files of one version, and which folders are open.
pub struct Explorer {
    repo: Repo,
    root: PathBuf,
    rev: Option<String>,
    /// What to list: a commit, or `None` for the working tree; unset until that is known.
    of: Option<Option<String>>,
    /// It isn't read yet, or may have changed since.
    stale: bool,
    reading: bool,
    files: Option<Rc<PathTree>>,
    failed: Option<SharedString>,
    /// The files are those of another version, until its own are listed.
    lent: bool,
    open: HashSet<String>,
    rows: Vec<TreeRow>,
    layout: Layout,
    laid_out_for: Option<Metrics>,
    /// Where it was scrolled to last, in whichever tab.
    y: gpui::Pixels,
}

/// Those that tabs show.
#[derive(Default)]
struct Shown(Vec<WeakEntity<Explorer>>);

impl Global for Shown {}

/// None is shown, as when the app starts.
#[cfg(all(test, feature = "dev-tools"))]
pub fn forget_shown(cx: &mut App) {
    cx.set_global(Shown::default());
}

/// The files of `version` in the worktree `root`: those another tab shows, if one does, else with the
/// folders `open`.
pub fn shared(root: &Path, version: &Version, open: &BTreeSet<String>, cx: &mut App) -> Entity<Explorer> {
    let shown = &mut cx.default_global::<Shown>().0;
    shown.retain(|e| e.upgrade().is_some());
    let shown = shown.clone();
    if let Some(e) = shown.iter().filter_map(WeakEntity::upgrade).find(|e| e.read(cx).root == root && e.read(cx).rev == version.rev) {
        return e;
    }
    let new = cx.new(|_| Explorer {
        repo: Repo::new(root),
        root: root.to_owned(),
        rev: version.rev.clone(),
        of: None,
        stale: false,
        reading: false,
        files: None,
        failed: None,
        lent: false,
        open: open.iter().cloned().collect(),
        rows: Vec::new(),
        layout: Layout::default(),
        laid_out_for: None,
        y: px(0.),
    });
    cx.global_mut::<Shown>().0.push(new.downgrade());
    new
}

impl Explorer {
    /// Lists `commit` (the working tree as it is now) from the next time it is drawn.
    pub fn list(&mut self, commit: Option<String>, cx: &mut Context<Self>) {
        // What a commit has doesn't change.
        if commit.is_none() || self.of.as_ref() != Some(&commit) {
            self.of = Some(commit);
            self.stale = true;
            cx.notify();
        }
    }

    fn read_files(&mut self, cx: &mut Context<Self>) {
        let Some(of) = self.of.clone().filter(|_| self.stale && !self.reading) else { return };
        (self.stale, self.reading) = (false, true);
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let files = cx.background_executor().spawn(async move { repo.list_files(of.as_deref()).map(PathTree::new) }).await;
            crate::pause("explorer").await;
            this.update(cx, |this, cx| {
                this.reading = false;
                match files {
                    Ok(files) => (this.files, this.failed, this.lent) = (Some(Rc::new(files)), None, false),
                    Err(e) => this.failed = Some(e.to_string().trim().to_owned().into()),
                }
                this.list_rows(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Reads its files if they are to be, and says whether they are there (or can't be).
    pub fn ready(&mut self, cx: &mut Context<Self>) -> bool {
        self.read_files(cx);
        self.files.is_some() || self.failed.is_some()
    }

    fn list_rows(&mut self, cx: &mut Context<Self>) {
        self.rows = self.files.as_ref().map(|f| f.rows(&self.open)).unwrap_or_default();
        self.laid_out_for = None;
        cx.notify();
    }

    fn lay_out(&mut self) {
        if self.laid_out_for != Some(metrics()) {
            self.laid_out_for = Some(metrics());
            self.layout = tree_layout(self.rows.len());
        }
    }

    pub fn open_dirs(&self) -> impl Iterator<Item = &String> {
        self.open.iter()
    }

    fn toggle(&mut self, dir: &str, cx: &mut Context<Self>) {
        if !self.open.remove(dir) {
            self.open.insert(dir.to_owned());
        }
        self.list_rows(cx);
    }

    /// Closes every folder.
    pub fn fold(&mut self, cx: &mut Context<Self>) {
        self.open.clear();
        self.list_rows(cx);
    }

    /// Takes the place of `was`, where the files of another version are: the same folders are open,
    /// at the same place.
    fn take_over(&mut self, was: &Entity<Explorer>, cx: &mut Context<Self>) {
        let was = was.read(cx);
        (self.open, self.y) = (was.open.clone(), was.y);
        if self.files.is_none() {
            (self.files, self.lent) = (was.files.clone(), true);
        }
        self.list_rows(cx);
    }

    fn row_of(&self, path: &str) -> Option<usize> {
        let files = self.files.as_ref()?;
        self.rows.iter().position(|r| matches!(r.kind, TreeRowKind::File { file } if files.path(file) == path))
    }

    /// The path of row `ix`, a folder's with a slash at its end.
    fn path_of(&self, ix: usize) -> Option<String> {
        Some(match &self.rows.get(ix)?.kind {
            TreeRowKind::Dir { path, .. } => format!("{path}/"),
            TreeRowKind::File { file } => self.files.as_ref()?.path(*file).to_owned(),
        })
    }

    /// Opens the folders `path` is in; its row.
    fn open_to(&mut self, path: &str, cx: &mut Context<Self>) -> Option<usize> {
        if folders_of(path).any(|dir| !self.open.contains(dir)) {
            self.open.extend(folders_of(path).map(str::to_owned));
            self.list_rows(cx);
        }
        self.row_of(path)
    }
}

/// How the files of a version changed: in the diff that the file was gone to from, or in the commit
/// that the version is.
#[derive(Default)]
pub struct Marks {
    of: Option<Marked>,
    status: HashMap<String, FileStatus>,
}

#[derive(Clone, PartialEq)]
enum Marked {
    /// The diff, its document, and which side of it.
    Side(EntityId, u64, bool),
    Commit(String),
}

/// What a file's tab keeps of the explorer beside it.
pub struct Beside {
    pub files: Entity<Explorer>,
    /// The file was shown in it. It is again after something else was in the panel.
    placed: bool,
    /// Another revision took the place of one: the tree stays as it is scrolled, and the file's row
    /// where it was, if that was in view.
    turned: Option<Option<f32>>,
    marks: Marks,
    _observed: gpui::Subscription,
}

impl Beside {
    /// The files that are marked, in order.
    #[cfg(test)]
    pub fn marked(&self) -> Vec<String> {
        let mut paths: Vec<String> = self.marks.status.keys().cloned().collect();
        paths.sort();
        paths
    }

    pub fn of(root: &Path, file: &FileRef, open: &BTreeSet<String>, cx: &mut Context<Review>) -> Beside {
        let files = shared(root, &file.version, open, cx);
        let _observed = cx.observe(&files, |_, _, cx| cx.notify());
        Beside { files, placed: false, turned: None, marks: Marks::default(), _observed }
    }
}

impl Review {
    /// The comparison this file was gone to from, over other files if need be.
    pub fn diff_of(&self, cx: &App) -> Option<Entity<Review>> {
        let mut at = self.opener.as_ref()?.upgrade()?;
        while at.read(cx).file.is_some() {
            let next = at.read(cx).opener.as_ref()?.upgrade()?;
            at = next;
        }
        Some(at)
    }

    /// The files of the version that `file` is of, where the tab's were until now.
    pub fn turn_explorer(&mut self, file: &FileRef, cx: &mut Context<Self>) {
        let (root, y) = (self.root(), -f32::from(self.side_scroll.offset().y));
        let view = f32::from(self.side_scroll.bounds().size.height);
        let Some(was) = self.explorer.take() else { return };
        let row = self.file.as_ref().filter(|_| was.placed).and_then(|f| was.files.read(cx).row_of(&f.path));
        let at = row.map(|row| row as f32 * tree_layout(1).total() - y).filter(|at| (0. ..view).contains(at));
        let mut now = Beside::of(&root, file, &BTreeSet::new(), cx);
        if now.files != was.files {
            now.files.update(cx, |e, cx| e.take_over(&was.files, cx));
        }
        // Not there yet, it is shown as ever.
        now.turned = was.placed.then_some(at).or(was.turned);
        self.explorer = Some(now);
    }

    /// Over the search field, as the tabs are beside a diff: which revision these are the files of.
    /// Beside another tab's file (`aside`) that isn't to be changed.
    pub fn render_explorer_head(&self, file: &FileRef, aside: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let head = div().debug_selector(|| "explorer-head".into()).h(px(PANEL_HEAD_H)).flex().items_center();
        if aside {
            let label = div().flex_1().min_w_0().overflow_hidden().text_ellipsis().font_family(mono_font()).text_size(tx(SECONDARY)).text_color(c(FG_MUTED));
            return head.px(px(PANEL_TEXT)).gap(px(8.)).whitespace_nowrap().child(heading("Files")).child(label.child(file.version.label.clone()));
        }
        // As far from the field below as that is from what is under it.
        head.pt(px(2.)).px(px(PANEL_INSET)).gap(px(4.)).children(self.render_revision(file, true, cx))
    }

    /// Beside the search field, as the filter is beside a diff's: closes the folders.
    pub fn render_fold_explorer(&self, cx: &Context<Self>) -> AnyElement {
        let lists = !self.showing_results();
        icon_button_if("explorer-fold", app_icon("list-chevrons-down-up"), lists)
            .debug_selector(|| "explorer-fold".into())
            .when(lists, |d| d.tip("Collapse folders").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fold_explorer(cx))))
            .into_any_element()
    }

    /// Over the tree, as the totals are over a diff's.
    pub fn render_explorer_line(&self, cx: &Context<Self>) -> AnyElement {
        let files = self.explorer.as_ref().and_then(|e| Some(e.files.read(cx).files.as_ref()?.files()));
        list_line()
            .debug_selector(|| "explorer-line".into())
            .children(files.map(|n| {
                let many = div().text_color(c(FG)).font_weight(FontWeight::SEMIBOLD).child(dv_core::doc::fmt_thousands(n as u64));
                div().flex().gap(px(4.)).child(many).child(if n == 1 { "file" } else { "files" })
            }))
            .into_any_element()
    }

    pub fn fold_explorer(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &self.explorer {
            e.files.update(cx, |e, cx| e.fold(cx));
            cx.emit(ReviewEvent::FoldersChanged);
            self.side_scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    /// Something else is in the panel: the file is shown in the explorer again after that.
    pub fn explorer_left(&mut self) {
        if let Some(e) = self.explorer.as_mut() {
            e.placed = false;
        }
    }

    /// Where the explorer is, if the file was shown in it.
    pub(crate) fn explorer_at(&self, cx: &App) -> Option<TreeAt> {
        let files = self.explorer.as_ref().filter(|e| e.placed)?.files.read(cx);
        let (ix, top) = first_seen(&self.side_scroll, &files.rows, &files.layout)?;
        Some(TreeAt { path: files.path_of(ix)?, top })
    }

    /// Scrolls to the file's row, if it is out of view where the explorer was left. In a tab opened
    /// again it is where it was.
    fn place_explorer(&mut self, path: &str, window: &Window, cx: &mut Context<Self>) {
        let Some(e) = self.explorer.as_mut().filter(|e| !e.placed) else { return };
        let files = e.files.clone();
        if files.read(cx).files.is_none() || files.read(cx).lent {
            return;
        }
        e.placed = true;
        let h = tree_layout(1).total();
        if let Some(at) = self.pending_tree.take() {
            let files = files.read(cx);
            if let Some(row) = (0..files.rows.len()).find(|&ix| files.path_of(ix).as_ref() == Some(&at.path)) {
                self.side_scroll.set_offset(point(px(0.), px((at.top - row as f32 * h).min(0.))));
                return;
            }
        }
        if let Some(at) = e.turned.take() {
            if let Some((row, at)) = files.read(cx).row_of(path).zip(at) {
                self.side_scroll.set_offset(point(px(0.), px((at - row as f32 * h).min(0.))));
            }
            return;
        }
        let (row, y) = files.update(cx, |f, cx| (f.open_to(path, cx), f.y));
        let mut y = f32::from(-y);
        if let Some(row) = row {
            let files = files.read(cx);
            // Not drawn yet: about what is left of the window.
            let view = match f32::from(self.side_scroll.bounds().size.height) {
                0. => f32::from(crate::ui::inside(window).size.height) - 250.,
                h => h,
            };
            // Its folders are pinned over the top.
            let (top, pinned) = (row as f32 * h, files.rows[row].depth as f32 * h);
            if top < y + pinned || top + h > y + view {
                y = (top - view * 0.4).max(0.);
            }
        }
        self.side_scroll.set_offset(point(px(0.), px(-y)));
    }

    fn mark_explorer(&mut self, version: &Version, cx: &Context<Self>) {
        let diff = self.diff_of(cx).and_then(|diff| {
            let base = diff.read(cx).side_of(version)?;
            Some((diff, base))
        });
        let placed = self.placed(cx);
        let commit = placed.as_ref().filter(|_| diff.is_none()).and_then(|p| p.line.commit(p.on()?));
        let of = match (&diff, commit) {
            (Some((diff, base)), _) => Some(Marked::Side(diff.entity_id(), diff.read(cx).shown.serial, *base)),
            (None, commit) => commit.map(|c| Marked::Commit(c.sha.to_string())),
        };
        let Some(e) = self.explorer.as_mut().filter(|e| e.marks.of != of) else { return };
        e.marks = Marks { of, status: HashMap::new() };
        if let Some(commit) = commit {
            e.marks.status = commit.files.iter().map(|f| (f.path.clone(), f.status)).collect();
        } else if let Some((diff, base)) = diff
            && let Some(doc) = &diff.read(cx).shown.doc
        {
            let on_side = doc.diff.files.iter().filter_map(|f| Some((if base { f.old_path.clone() } else { f.new_path.clone() }?, f.status)));
            e.marks.status = on_side.collect();
        }
    }

    pub fn render_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (Some(files), Some(file)) = (self.explorer.as_ref().map(|e| e.files.clone()), self.file.clone()) else { return div().into_any_element() };
        files.update(cx, |f, cx| f.read_files(cx));
        self.place_explorer(&file.path, window, cx);
        self.mark_explorer(&file.version, cx);
        let (placed, y) = (self.explorer.as_ref().is_some_and(|e| e.placed), self.side_scroll.offset().y);
        files.update(cx, |f, _| {
            f.lay_out();
            if placed {
                f.y = y;
            }
        });
        let Some(e) = &self.explorer else { return div().into_any_element() };
        let shown = files.read(cx);
        let Some(tree) = &shown.files else {
            let note = match &shown.failed {
                Some(why) => crate::ui::note(why.clone()),
                // They aren't listed for a version that can't be read.
                None if !shown.reading && matches!(self.state, crate::review::LoadState::Failed(_)) => crate::ui::note(""),
                None => crate::ui::busy_note("explorer-loading", "Loading files…"),
            };
            return note.flex_1().into_any_element();
        };
        let pinned = self.render_pinned_dirs(&shown.rows, &shown.layout, cx);
        let rows = |ix: usize| -> AnyElement {
            let r = &shown.rows[ix];
            let (row, target) = match &r.kind {
                TreeRowKind::Dir { path, open } => {
                    let (files, dir) = (files.clone(), path.clone());
                    let row = dir_row(eid("explorer", ix), r, *open, false, None)
                        .debug_selector(|| format!("explorer:{path}/"))
                        .list_row(false)
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            files.update(cx, |f, cx| f.toggle(&dir, cx));
                            cx.emit(ReviewEvent::FoldersChanged);
                        }));
                    (row, MenuTarget::Dir { path: path.clone() })
                }
                TreeRowKind::File { file: ix_of } => {
                    let path = tree.path(*ix_of);
                    let status = e.marks.status.get(path).copied();
                    let here = path == file.path;
                    let to = FileRef { path: path.to_owned(), version: file.version.clone() };
                    let name = match status {
                        Some(s) => crate::file_mark::name(r.label.clone(), s),
                        None => div().child(r.label.clone()),
                    };
                    let row = div()
                        .id(eid("explorer", ix))
                        .debug_selector(|| format!("explorer:{path}"))
                        .size_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(8. + r.depth as f32 * 14.))
                        .pr(px(ROW_END))
                        .list_row(here)
                        .text_size(tx(TEXT))
                        .text_color(c(FG))
                        .whitespace_nowrap()
                        .child(crate::file_mark::glyph(path))
                        .child(name.flex_1().min_w_0().overflow_hidden().text_ellipsis())
                        .children(status.map(crate::file_mark::letter))
                        .when(!here, |d| d.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ReviewEvent::OpenFile { file: to.clone(), line: None, keep: false, preview: None }))));
                    (row, MenuTarget::Listed { path: path.to_owned() })
                }
            };
            crate::menus::menu_row(row.into_any_element(), target, cx)
        };
        self.with_list_menu(self.side_list_with(&shown.layout, rows, pinned, window, cx), cx).into_any_element()
    }
}

//! A tab that shows one whole file, as a version of the repository has it: the diff's view
//! without a diff, so selecting, finding, wrapping and scrolling are the same.

use crate::commits_view::{CommitsState, Panel, Selection};
use crate::entrance::Arrival;
use crate::review::{LoadState, Review, ReviewEvent, app_icon};
use crate::theme::*;
use crate::ui::{TipExt, icon_button_if};
use dv_core::carried::Carried;
use dv_core::{DiffDocument, Target, repo};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use serde::{Deserialize, Serialize};

/// git looks this far for the NUL byte that makes a file binary.
const BINARY_PROBE: usize = 8000;
/// Lines coloured at most before a file is shown: more of them take too long to wait for.
const MOST_HIGHLIGHTED: u32 = 5000;

/// Which version of a repository: what git reads it by, and what to call it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// A branch, tag or commit; `None`: the working tree.
    pub rev: Option<String>,
    pub label: String,
    /// The old side of a comparison.
    pub base: bool,
    /// The commit that was reviewed, where `rev` is what the app made of it on a newer base
    /// ([`dv_core::since`]): kept for a month, and in no history.
    pub made_from: Option<String>,
}

impl Version {
    /// What is on disk.
    pub fn working_tree(base: bool) -> Version {
        Version { rev: None, label: "working tree".to_owned(), base, made_from: None }
    }

    /// A branch, tag or commit, called `label`: a commit by the start of its hash.
    pub fn of(rev: String, label: &str, base: bool) -> Version {
        let hash = label.len() == 40 && label.bytes().all(|b| b.is_ascii_hexdigit());
        Version { rev: Some(rev), label: if hash { dv_core::commits::short(label) } else { label }.to_owned(), base, made_from: None }
    }

    /// The revision it is to the user.
    pub fn known_as(&self) -> Option<&str> {
        self.made_from.as_deref().or(self.rev.as_deref())
    }
}

/// A file of a version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileRef {
    /// Relative to the repository's top level. Empty until a file is chosen.
    pub path: String,
    pub version: Version,
}

impl FileRef {
    /// The files of `version`, none of them chosen yet.
    pub fn none_of(version: Version) -> FileRef {
        FileRef { path: String::new(), version }
    }

    pub fn is_chosen(&self) -> bool {
        !self.path.is_empty()
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The directory it is in, without a slash.
    pub fn dir(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |d| d.0)
    }
}

/// The gray glyph of a file's tab: of its kind, or a tree's while none is chosen.
pub fn tab_glyph(path: &str) -> AnyElement {
    match path {
        "" => app_icon("folder-tree").size(px(14.)).flex_none().text_color(c(GLYPH)).into_any_element(),
        path => crate::file_mark::glyph(path).into_any_element(),
    }
}

/// [`Review::shown_before`]: of the doc with this serial.
#[derive(Clone)]
pub(crate) struct ShownBefore {
    serial: u64,
    sel: Selection,
    sides: [Option<Version>; 2],
    new_read: Option<Option<String>>,
    /// What its files are marked viewed in.
    pub(crate) viewed: Option<String>,
}

impl ShownBefore {
    pub(crate) fn new_read(&self) -> Option<Option<String>> {
        self.new_read.clone()
    }

    /// Which of the comparison it is: all of it, a commit, or the uncommitted changes.
    pub(crate) fn sel(&self) -> Selection {
        self.sel
    }
}

impl Review {
    /// The version on the new (or, `base`, the old) side of what is shown.
    pub fn version(&self, base: bool) -> Option<Version> {
        if let Some(f) = &self.file {
            // Of the text shown, while the next one is read.
            return Some(self.shown_file.as_ref().unwrap_or(f).version.clone());
        }
        match self.before() {
            Some(b) => b.sides[base as usize].clone(),
            None => self.version_of(self.shown, base),
        }
    }

    /// Keeps what the diff shown is, as another comparison is loaded in its place.
    pub(crate) fn hold_what_is_shown(&mut self) {
        if self.doc.is_some() && self.before().is_none() {
            let sides = [self.version_of(self.shown, false), self.version_of(self.shown, true)];
            let new_read = self.new_side_of_shown();
            let viewed = self.viewed_key();
            self.shown_before = Some(ShownBefore { serial: self.doc_serial, sel: self.shown, sides, new_read, viewed });
        }
    }

    /// Held for the diff still shown.
    pub(crate) fn before(&self) -> Option<&ShownBefore> {
        self.shown_before.as_ref().filter(|b| self.doc.is_some() && b.serial == self.doc_serial)
    }

    /// The version of what `sel` shows of the diff: of all changes, a commit, or the uncommitted ones.
    pub fn version_of(&self, sel: Selection, base: bool) -> Option<Version> {
        let named = |rev: String, label: &str| Version::of(rev, label, base);
        let working_tree = || Version::working_tree(base);
        Some(match sel {
            Selection::Commit(i) => {
                let CommitsState::Ready(c) = &self.commits else { return None };
                let sha = &c.list.get(i)?.sha;
                if base { named(format!("{sha}^"), &format!("{}^", dv_core::commits::short(sha))) } else { named(sha.clone(), sha) }
            }
            Selection::Wip if base => named(self.part(sel)?.old.clone(), "HEAD"),
            Selection::Wip => working_tree(),
            Selection::Since if base => {
                let part = self.part(sel)?;
                Version { made_from: Some(part.from.clone()).filter(|f| *f != part.old), ..named(part.old.clone(), &part.from) }
            }
            Selection::All | Selection::Since => {
                let spec = self.shown_spec.as_ref()?;
                match &spec.target {
                    _ if base => named(self.old_side.clone()?, &spec.base),
                    Target::Rev(t) => named(t.clone(), t),
                    Target::WorkingTree => working_tree(),
                }
            }
        })
    }

    /// What to read `version` from: the commit it was when it was read, if known.
    pub fn read_rev(&self, version: &Version) -> Option<String> {
        let side = match self.before().map_or(self.shown, |b| b.sel) {
            _ if self.file.is_some() => self.new_side.clone(),
            Selection::All => self.new_side.clone(),
            Selection::Since => self.part(Selection::Since).map(|p| p.new.clone()),
            _ => None,
        };
        match side {
            Some(side) if self.version(false).is_some_and(|v| v.rev == version.rev) => side,
            _ => version.rev.clone(),
        }
    }

    /// Opens `file` of the diff whole, in a tab of its own, at `line` (or where it is read now).
    /// A deleted one as it was.
    pub fn open_file(&mut self, file: usize, line: Option<u32>, cx: &mut Context<Self>) {
        self.open_whole(file, line, false, cx);
    }

    /// [`Review::open_file`]; with `keep`, in a tab that stays.
    pub fn open_whole(&mut self, file: usize, line: Option<u32>, keep: bool, cx: &mut Context<Self>) {
        let Some(f) = self.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let (path, deleted) = (f.path().to_owned(), f.new_path.is_none());
        let line = line.or_else(|| self.current_line(file)).filter(|&n| n > 0);
        let Some(version) = self.version(deleted) else { return };
        let preview = crate::previews::reads(&path).then(|| self.is_previewed(file));
        cx.emit(ReviewEvent::OpenFile { file: FileRef { path, version }, line, keep, preview });
    }

    /// ⇧⌘E: the files of what is shown, in a tab that has none of them open. Beside a file, where
    /// it is among them.
    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file.is_some() {
            self.explorer_left();
            return self.show_panel_of_file(Panel::Files, window, cx);
        }
        if let Some(version) = self.version(false) {
            self.browse(version, cx);
        }
    }

    pub fn browse(&mut self, version: Version, cx: &mut Context<Self>) {
        cx.emit(ReviewEvent::OpenFile { file: FileRef::none_of(version), line: None, keep: false, preview: None });
    }

    /// Shows `file`, which is what this tab's one is in another revision: where the reader is, with
    /// the tree beside it as it was.
    pub fn turn_to(&mut self, file: FileRef, cx: &mut Context<Self>) {
        if self.file.as_ref() == Some(&file) {
            return;
        }
        self.dismiss_beside(cx);
        self.point_away(cx);
        self.turn_explorer(&file, cx);
        // The commit the text shown was read from stays with it until the next text comes.
        self.file = Some(file);
        self.load_file(None, cx);
        cx.notify();
    }

    /// Reads the tab's file (again): one that changed replaces it where the reader is.
    pub fn load_file(&mut self, commit: Option<String>, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else { return };
        let read_as = file.clone();
        self.generation += 1;
        self.reading_file = true;
        // Its own files are listed as soon as it is known which: a branch can have moved on.
        let listed = commit.is_some() || file.version.rev.is_none();
        if listed {
            self.list_version(commit.clone(), cx);
        }
        let generation = self.generation;
        let repo = self.repo.clone();
        // The lines that will be in view, for them to be coloured when they are shown.
        let there = self.pending_target.as_ref().and_then(|t| t.1).or_else(|| self.pending_look.as_ref()?.line()).or_else(|| self.current_line(0)).unwrap_or(0);
        let seen = there + crate::review::FIRST_SCREEN_LINES;
        let previews = self.preview_reader(cx);
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let version = &file.version;
                    let rev = match commit.as_ref().or(version.rev.as_ref()) {
                        Some(r) => {
                            // What was made of a commit isn't kept for ever: then it is as it was.
                            let mut there = [Some(r), version.made_from.as_ref()].into_iter().flatten().filter_map(|r| repo::resolve(&repo, r).ok().flatten());
                            Some(there.next().ok_or_else(|| format!("No revision {}", version.known_as().unwrap_or(r)))?)
                        }
                        None => None,
                    };
                    if !file.is_chosen() {
                        return Ok((None, rev, Default::default()));
                    }
                    let Some(bytes) = repo.read_file(rev.as_deref(), &file.path).map_err(|e| e.to_string())? else {
                        return Ok((None, rev, Default::default()));
                    };
                    if bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
                        return Err("Binary file".to_owned());
                    }
                    let mut doc = DiffDocument::of_file(&file.path, &String::from_utf8_lossy(&bytes));
                    doc.highlight_head(if seen <= MOST_HIGHLIGHTED { seen } else { crate::review::FIRST_SCREEN_LINES });
                    let sides = crate::previews::Sides { old: None, new: rev.clone(), whole: true };
                    let previewed = previews.map(|p| p.read(&repo, &doc.diff, &sides)).unwrap_or_default();
                    Ok((Some(doc), rev, previewed))
                })
                .await;
            crate::pause("file").await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.reading_file = false;
                let again = this.shown_file.as_ref() == Some(&read_as);
                this.shown_file = Some(read_as);
                match loaded {
                    Ok((doc, rev, previewed)) => {
                        let as_it_was = rev.is_some() && this.shown_file.as_ref().is_some_and(|f| f.version.made_from == rev);
                        if !listed || as_it_was {
                            this.list_version(rev.clone(), cx);
                        }
                        if this.new_side.replace(rev).is_some() && again {
                            this.finder.refreshed();
                        }
                        match doc {
                            Some(doc) if this.doc.as_ref().is_none_or(|d| !d.same_patch(&doc)) => {
                                // Only a tab's first file fades in, not one of another revision.
                                let shown = matches!(this.state, LoadState::Ready);
                                let carried = this.doc.as_ref().map(|d| Carried::of(&d.diff, &doc.diff, vec![Some(0)])).unwrap_or_default();
                                this.previews.coming = previewed;
                                this.replace_doc(doc, &Default::default(), &carried, cx);
                                if shown {
                                    this.doc_came = Arrival::default();
                                }
                            }
                            Some(_) => this.update_previews(previewed),
                            // None is chosen, or there is no such file.
                            None => {
                                if matches!(this.state, LoadState::Loading) {
                                    this.doc_came = Arrival::now();
                                }
                                this.state = LoadState::Ready;
                                this.keep_for_palette();
                                this.doc = None;
                                this.nav.landed = None;
                            }
                        }
                        this.apply_pending_target(cx);
                    }
                    Err(e) => {
                        if !listed {
                            this.list_version(this.file.as_ref().and_then(|f| f.version.known_as().map(str::to_owned)), cx);
                        }
                        this.state = LoadState::Failed(e.into());
                        (this.doc, this.new_side) = (None, None);
                        this.nav.landed = None;
                    }
                }
                cx.emit(ReviewEvent::DiffLoaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Lists the files of `commit` beside the file.
    fn list_version(&self, commit: Option<String>, cx: &mut Context<Self>) {
        if let Some(e) = &self.explorer {
            e.files.update(cx, |e, cx| e.list(commit, cx));
        }
    }

    /// The head of a file's card, as a file in a comparison has: which file this is, of which
    /// version, and the way to it in the editor.
    pub fn render_file_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(file) = self.file.clone() else { return div().into_any_element() };
        // Its revision is said over the files beside it.
        let explorer = crate::ui::panels(cx).side_open && self.list_beside(cx).is_none();
        let revision = if explorer { Vec::new() } else { self.render_revision(&file, false, cx) };
        let editable = self.editor_path(0).is_some();
        let dir = file.dir();
        let dir: SharedString = if dir.is_empty() { "".into() } else { format!("{dir}/").into() };
        let name = if file.is_chosen() { file.name().to_owned().into() } else { self.project.clone() };
        // Glass, over the solid code.
        crate::glass::head(div()
            .debug_selector(|| "file-head".into())
            .h(px(metrics().file_h))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(12.))
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .rounded_t(px(crate::diff_pane::CARD_RADIUS - 1.))
            .text_size(tx(TEXT))
            .whitespace_nowrap()
            .child(tab_glyph(&file.path))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    // Too long for the head, its folders give way: the file's name stays.
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG_DIM)).child(dir))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child(name)),
            )
            .child(div().flex_1())
            .children(revision)
            .children(self.preview_switch("preview-whole", 0, cx))
            // There when it can't be used too, for what is beside it not to move.
            .child(
                icon_button_if("file-editor", app_icon("square-arrow-out-up-right"), editable)
                    .tip_keys("Open in editor", Some("⌘E"))
                    .when(editable, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let line = this.current_line(0);
                        this.open_in_editor(0, line, cx)
                    }))),
            ))
            .into_any_element()
    }
}

//! A tab that shows one whole file, as a version of the repository has it: the diff's view
//! without a diff, so selecting, finding, wrapping and scrolling are the same.

use crate::commits_view::{Panel, Selection};
use crate::entrance::Arrival;
use crate::review::{LoadState, Review, ReviewEvent, app_icon};
use crate::shown::{ShownDiff, Source};
use crate::theme::*;
use crate::ui::{SMALL_ICON, TipExt, icon_button_if};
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
        "" => app_icon("folder-tree").size(px(SMALL_ICON)).flex_none().text_color(c(GLYPH)).into_any_element(),
        path => crate::file_mark::glyph(path).into_any_element(),
    }
}

impl Review {
    /// The version on the new (or, `base`, the old) side of what is shown.
    pub fn version(&self, base: bool) -> Option<Version> {
        if let Some(f) = &self.file {
            // Of the text shown, while the next one is read.
            return Some(self.shown.source.as_ref().and_then(|s| s.file.as_ref()).unwrap_or(f).version.clone());
        }
        self.version_of(&self.shown.sel, base)
    }

    /// The version of what `sel` shows of the diff: of all changes, a commit, or the uncommitted ones. The
    /// old side is known of what is shown, and of all changes.
    pub fn version_of(&self, sel: &Selection, base: bool) -> Option<Version> {
        let named = |rev: &str, label: &str| Version::of(rev.to_owned(), label, base);
        let own = self.shown.source.as_ref().filter(|_| *sel == self.shown.sel);
        let whole = || self.whole()?.source.as_ref();
        Some(match sel {
            Selection::Commit(sha) if base => named(&format!("{sha}^"), &format!("{}^", dv_core::commits::short(sha))),
            Selection::Commit(sha) => named(sha, sha),
            Selection::Wip if base => named(own?.old.as_ref()?, "HEAD"),
            Selection::Wip => Version::working_tree(base),
            Selection::Since if base => {
                let (old, from) = (own?.old.as_ref()?, own?.from.as_ref()?);
                Version { made_from: Some(from.clone()).filter(|f| f != old), ..named(old, from) }
            }
            Selection::All | Selection::Since => {
                let source = own.or_else(whole)?;
                let spec = source.spec.as_ref()?;
                match &spec.target {
                    _ if base => named(source.old.as_ref()?, &spec.base),
                    Target::Rev(t) => named(t, t),
                    Target::WorkingTree => Version::working_tree(base),
                }
            }
        })
    }

    /// What to read `version` from: the commit it was when it was read, if known.
    pub fn read_rev(&self, version: &Version) -> Option<String> {
        let side = match self.shown.sel {
            Selection::All | Selection::Since => self.shown.source.as_ref().map(|s| s.new.clone()),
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
        let Some(f) = self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let (path, deleted) = (f.path().to_owned(), f.new_path.is_none());
        let line = line.or_else(|| self.current_line(file)).filter(|&n| n > 0);
        let Some(version) = self.version(deleted) else { return };
        let preview = crate::previews::has_preview(&path).then(|| self.is_previewed(file));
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
                    let binary = bytes[..bytes.len().min(BINARY_PROBE)].contains(&0);
                    let mut doc = if binary { DiffDocument::of_binary(&file.path) } else { DiffDocument::of_file(&file.path, &String::from_utf8_lossy(&bytes)) };
                    doc.highlight_head(if seen <= MOST_HIGHLIGHTED { seen } else { crate::review::FIRST_SCREEN_LINES });
                    let sides = crate::previews::Sides { old: None, new: rev.clone(), whole: true };
                    let previewed = previews.read(&repo, &doc.diff, &sides);
                    if binary && previewed.is_empty() {
                        return Err("Binary file".to_owned());
                    }
                    Ok((Some(doc), rev, previewed))
                })
                .await;
            crate::pause("file").await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.reading_file = false;
                let before = this.shown.source.as_ref().and_then(|s| s.file.clone());
                match loaded {
                    Ok((doc, rev, previewed)) => {
                        let as_it_was = rev.is_some() && read_as.version.made_from == rev;
                        if !listed || as_it_was {
                            this.list_version(rev.clone(), cx);
                        }
                        if before.as_ref() == Some(&read_as) {
                            this.finder.refreshed();
                        }
                        let source = Source { file: Some(read_as), new: rev, ..Source::default() };
                        match doc {
                            Some(doc) if this.shown.doc.as_ref().is_none_or(|d| !d.same_patch(&doc)) => {
                                // Only a tab's first file fades in, not one of another revision.
                                let shown = matches!(this.state, LoadState::Ready);
                                let carried = this.shown.doc.as_ref().map(|d| Carried::of(&d.diff, &doc.diff, vec![Some(0)])).unwrap_or_default();
                                this.shown.read_from(source);
                                this.replace_doc(doc, previewed, &Default::default(), &carried, cx);
                                if shown {
                                    this.doc_came = Arrival::default();
                                }
                            }
                            Some(_) => {
                                this.shown.read_from(source);
                                this.update_previews(previewed);
                            }
                            // None is chosen, or there is no such file.
                            None => {
                                if matches!(this.state, LoadState::Loading) {
                                    this.doc_came = Arrival::now(cx);
                                }
                                this.state = LoadState::Ready;
                                this.show(ShownDiff { source: Some(source), ..ShownDiff::default() }, cx);
                            }
                        }
                        this.apply_pending_target(cx);
                    }
                    Err(e) => {
                        if !listed {
                            this.list_version(this.file.as_ref().and_then(|f| f.version.known_as().map(str::to_owned)), cx);
                        }
                        this.state = LoadState::Failed(e.into());
                        this.show(ShownDiff::default(), cx);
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
            .rounded_t(radius(crate::diff_pane::CARD_RADIUS - 1.))
            .text_size(tx(TEXT))
            .whitespace_nowrap()
            .child(tab_glyph(&file.path))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    // Too long for the head, its folders give way: the file's name stays.
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG_MUTED)).child(dir))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child(name)),
            )
            .child(div().flex_1())
            .children(revision)
            .children(self.picture_head(cx))
            .children(self.preview_switch("preview-whole", 0, cx))
            // There when it can't be used too, for what is beside it not to move.
            .child(
                icon_button_if("file-editor", app_icon("square-arrow-out-up-right"), editable)
                    .tip_keys("Open in editor", Some("⌘E"))
                    .when(editable, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let line = this.current_line(0);
                        this.open_in_editor(0, line, cx)
                    }))),
            ), false)
            .into_any_element()
    }
}

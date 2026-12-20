//! A tab that shows one whole file, as a version of the repository has it: the diff's view
//! without a diff, so selecting, finding, wrapping and scrolling are the same.

use crate::commits_view::{CommitsState, Selection};
use crate::review::{LoadState, Review, ReviewEvent, app_icon};
use crate::glass::{self, Glass};
use crate::theme::*;
use crate::ui::TipExt;
use dv_core::{DiffDocument, Target, repo};
use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder, px,
};
use serde::{Deserialize, Serialize};

/// git looks this far for the NUL byte that makes a file binary.
const BINARY_PROBE: usize = 8000;

/// Which version of a repository: what git reads it by, and what to call it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// A branch, tag or commit; `None`: the working tree.
    pub rev: Option<String>,
    pub label: String,
    /// The old side of a comparison.
    #[serde(default)]
    pub base: bool,
}

/// A file of a version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileRef {
    /// Relative to the repository's top level.
    pub path: String,
    pub version: Version,
}

impl FileRef {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The directory it is in, without a slash.
    pub fn dir(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |d| d.0)
    }
}

impl Review {
    /// The version on the new (or, `base`, the old) side of what is shown.
    pub fn version(&self, base: bool) -> Option<Version> {
        if let Some(f) = &self.file {
            return Some(f.version.clone());
        }
        let named = |rev: String, label: &str| {
            let hash = label.len() == 40 && label.bytes().all(|b| b.is_ascii_hexdigit());
            Version { rev: Some(rev), label: if hash { label[..7].to_owned() } else { label.to_owned() }, base }
        };
        let working_tree = || Version { rev: None, label: "working tree".to_owned(), base };
        Some(match self.shown {
            Selection::Commit(i) => {
                let CommitsState::Ready(c) = &self.commits else { return None };
                let sha = &c.list.get(i)?.sha;
                if base { named(format!("{sha}^"), &format!("{}^", &sha[..sha.len().min(7)])) } else { named(sha.clone(), sha) }
            }
            Selection::Wip if base => named(self.wip_side.clone()?, "HEAD"),
            Selection::Wip => working_tree(),
            Selection::All => {
                let spec = self.loaded_spec.as_ref()?;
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
        match &self.new_side {
            Some(side) if self.version(false).is_some_and(|v| v.rev == version.rev) && (self.file.is_some() || self.shown == Selection::All) => side.clone(),
            _ => version.rev.clone(),
        }
    }

    /// Opens `file` of the diff whole, in a tab of its own, at `line` (or where it is read now).
    /// A deleted one as it was.
    pub fn open_file(&mut self, file: usize, line: Option<u32>, cx: &mut Context<Self>) {
        let Some(f) = self.doc.as_ref().and_then(|d| d.diff.files.get(file)) else { return };
        let (path, deleted) = (f.path().to_owned(), f.new_path.is_none());
        let line = line.or_else(|| self.current_line(file)).filter(|&n| n > 0);
        let Some(version) = self.version(deleted) else { return };
        cx.emit(ReviewEvent::OpenFile { file: FileRef { path, version }, line });
    }

    /// Reads the tab's file (again): one that changed replaces it where the reader is.
    pub fn load_file(&mut self, commit: Option<String>, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else { return };
        self.generation += 1;
        self.reading_file = true;
        let generation = self.generation;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let rev = match commit.as_ref().or(file.version.rev.as_ref()) {
                        Some(r) => Some(repo::resolve(&repo, r).ok().flatten().ok_or_else(|| format!("No revision {r}"))?),
                        None => None,
                    };
                    let bytes = repo.read_file(rev.as_deref(), &file.path).map_err(|e| e.to_string())?;
                    let bytes = bytes.ok_or_else(|| format!("Not in {}", file.version.label))?;
                    if bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
                        return Err("Binary file".to_owned());
                    }
                    let mut doc = DiffDocument::of_file(&file.path, &String::from_utf8_lossy(&bytes));
                    doc.highlight_head(crate::review::FIRST_SCREEN_LINES);
                    Ok((doc, rev))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.reading_file = false;
                match loaded {
                    Ok((doc, rev)) => {
                        this.new_side = Some(rev);
                        this.finder.refreshed();
                        if this.doc.as_ref().is_none_or(|d| !d.same_patch(&doc)) {
                            this.replace_doc(doc, &Default::default());
                        }
                        this.apply_pending_target(cx);
                    }
                    Err(e) => {
                        this.state = LoadState::Failed(e.into());
                        this.doc = None;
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

    /// The bar over the file, where a comparison has its own: the path, and which version this is.
    pub fn render_file_bar(&self, file: &FileRef, cx: &mut Context<Self>) -> impl IntoElement {
        let dir = file.dir();
        let dir: SharedString = if dir.is_empty() { "".into() } else { format!("{dir}/").into() };
        div()
            .h(px(COMPARE_BAR_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(16.))
            .whitespace_nowrap()
            .child(glass::capsule(
                div()
                    .h(px(30.))
                    .min_w_0()
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .child(crate::file_mark::glyph(&file.path))
                    .child(
                        div()
                            .ml(px(6.))
                            .min_w_0()
                            .flex()
                            .text_size(tx(13.))
                            .child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(c(FG_DIM)).child(dir))
                            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child(file.name().to_owned())),
                    ),
            ))
            .child(div().flex_1())
            .child(
                glass::capsule(div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(7.))
                    .h(px(30.))
                    .px(px(10.))
                    .glass_button()
                    .child(div().text_size(tx(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG_MUTED)).child(if file.version.base { "BASE" } else { "TARGET" }))
                    .child(div().font_family(MONO_FONT).text_size(tx(12.)).child(file.version.label.clone()))),
            )
            .when(self.editor_path(0).is_some(), |d| {
                d.child(
                    glass::capsule(div()
                        .id("file-editor")
                        .ml(px(6.))
                        .size(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_color(c(FG_MUTED))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(HOVER_STRONG)))
                        .child(app_icon("square-arrow-out-up-right").size(px(15.)))
                        .tip_keys("Open in editor", Some("⌘E"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            let line = this.current_line(0);
                            this.open_in_editor(0, line, cx)
                        }))),
                )
            })
    }
}

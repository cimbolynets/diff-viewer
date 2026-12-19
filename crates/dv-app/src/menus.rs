//! Context menus (the diff, the file tree, the commit list) and the copy commands they share
//! with the keyboard.

use crate::actions::*;
use crate::review::{MenuTarget, Review};
use gpui::{
    Action, AnyElement, App, ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder,
};
use gpui_component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};

/// What scripted runs copy: they keep it to themselves, so a test never replaces what the
/// user copied.
#[cfg(feature = "dev-tools")]
pub static SCRIPT_CLIPBOARD: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Puts `text` on the clipboard.
pub fn copy(text: String, cx: &mut App) {
    #[cfg(feature = "dev-tools")]
    if crate::BACKGROUND.load(std::sync::atomic::Ordering::Relaxed) {
        *SCRIPT_CLIPBOARD.lock().unwrap() = text;
        return;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

impl Review {
    /// `rel` (relative to the repository) as an absolute path.
    pub fn absolute_path(&self, rel: &str) -> String {
        match &self.info {
            Some(info) => info.root.join(rel).display().to_string(),
            None => rel.to_owned(),
        }
    }

    /// Copies the current file's path (⌥⌘C absolute, ⇧⌥⌘C relative).
    pub fn copy_path(&mut self, absolute: bool, cx: &mut Context<Self>) {
        let Some(file) = self.current_file() else { return };
        let Some(doc) = &self.doc else { return };
        let rel = doc.diff.files[file].path();
        copy(if absolute { self.absolute_path(rel) } else { rel.to_owned() }, cx);
    }

    /// A side list with the menu its rows set the target of (see [`menu_row`]).
    pub fn with_list_menu(&self, list: gpui::Div, cx: &Context<Self>) -> impl IntoElement {
        list.capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, _| {
            if ev.button == MouseButton::Right {
                this.menu_target = None;
            }
        }))
        .context_menu(menu(cx.entity().downgrade(), false))
    }
}

/// A list row that the context menu acts on when it is right-clicked.
pub fn menu_row(row: AnyElement, target: MenuTarget, cx: &Context<Review>) -> AnyElement {
    div()
        .size_full()
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, _: &MouseDownEvent, _, _| this.menu_target = Some(target.clone())))
        .child(row)
        .into_any_element()
}

/// The diff's menu: the selection, then the file under the pointer.
pub fn diff_menu(review: WeakEntity<Review>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    menu(review, true)
}

/// What a menu item does to the review.
type ItemFn = Box<dyn Fn(&mut Review, &mut Context<Review>)>;

fn menu(review: WeakEntity<Review>, in_diff: bool) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |menu, _, cx| {
        let Some(r) = review.upgrade() else { return menu };
        let r = r.read(cx);
        let Some(target) = r.menu_target.clone() else { return menu };
        // An item that runs `f` on the review; `action` shows its shortcut.
        let item = |label: &'static str, action: Option<Box<dyn Action>>, f: ItemFn| {
            let review = review.clone();
            PopupMenuItem::new(label)
                .when_some(action, |i, a| i.action(a))
                .on_click(move |_, _, cx| {
                    review.update(cx, |this, cx| f(this, cx)).ok();
                })
        };
        let path_items = |menu: PopupMenu, rel: String| {
            let abs = r.absolute_path(&rel);
            menu.item(item("Copy Path", Some(Box::new(CopyPath)), Box::new(move |_, cx| copy(abs.clone(), cx))))
                .item(item("Copy Relative Path", Some(Box::new(CopyRelativePath)), Box::new(move |_, cx| copy(rel.clone(), cx))))
        };
        match target {
            MenuTarget::File { path, file, line } => {
                let mut menu = menu;
                if in_diff {
                    let has_sel = r.text_sel.is_some_and(|s| !s.is_empty());
                    menu = menu
                        .item(item("Copy", Some(Box::new(CopySelection)), Box::new(|this, cx| this.copy_selection(cx))).disabled(!has_sel))
                        .item(item("Select All", Some(Box::new(SelectAllInFile)), Box::new(move |this, cx| this.select_file_at(file, cx))))
                        .separator();
                }
                if r.file.is_none() && r.doc.as_ref().is_some_and(|d| !d.diff.files[file].binary) {
                    menu = menu.item(item("Open in New Tab", None, Box::new(move |this, cx| this.open_file(file, line, cx)))).separator();
                }
                menu = path_items(menu, path);
                if r.editor_path(file).is_some() {
                    menu = menu
                        .separator()
                        .item(item("Open in Editor", Some(Box::new(OpenInEditor)), Box::new(move |this, cx| this.open_in_editor(file, line, cx))));
                }
                menu
            }
            MenuTarget::Dir { path } => path_items(menu, path),
            MenuTarget::Commit(i) => {
                let Some((sha, subject)) = r.commit_text(i) else { return menu };
                menu.item(item("Copy Hash", None, Box::new(move |_, cx| copy(sha.clone(), cx))))
                    .item(item("Copy Subject", None, Box::new(move |_, cx| copy(subject.clone(), cx))))
            }
        }
    }
}

//! Context menus (the diff, the file tree, the lists of commits and comments) and the copy commands
//! they share with the keyboard.

use crate::actions::*;
use crate::file_tab::Version;
use crate::review::{MenuTarget, Review};
use dv_core::comments::Side;
use dv_core::marks::View;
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
        let Some(doc) = &self.shown.doc else { return };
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
    menu_on(div().size_full(), target, cx).child(row).into_any_element()
}

/// `el`, in a list with a menu (see [`Review::with_list_menu`]), which acts on `target` when it is
/// right-clicked there: on the innermost one's.
pub fn menu_on<E: InteractiveElement>(el: E, target: MenuTarget, cx: &Context<Review>) -> E {
    el.on_mouse_down(MouseButton::Right, cx.listener(move |this, _: &MouseDownEvent, _, _| {
        this.menu_target.get_or_insert_with(|| target.clone());
    }))
}

/// The diff's menu: the selection, then the file under the pointer.
pub fn diff_menu(review: WeakEntity<Review>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    menu(review, true)
}

/// The lines a menu was opened on, and what they said.
struct Lines {
    side: Side,
    path: String,
    start: u32,
    end: u32,
    text: Vec<(u32, String)>,
}

/// The file a menu was opened on.
#[derive(Clone)]
struct OnFile {
    serial: u64,
    file: usize,
    /// Its old and new paths, if known when the menu opened.
    paths: Option<(Option<String>, Option<String>)>,
    path: String,
}

impl Review {
    /// Where the file a menu was opened on is in the diff: a menu can be open while that is read
    /// again. Found again by its paths, or, if they weren't known, by the one shown if no other
    /// file has it: one known by its paths is gone without them (not the other side of its path).
    fn file_now(&mut self, on: &OnFile, cx: &mut Context<Self>) -> Option<usize> {
        let files = &self.shown.doc.as_ref()?.diff.files;
        let at = if self.shown.serial == on.serial {
            Some(on.file).filter(|&f| f < files.len())
        } else {
            match &on.paths {
                Some((old, new)) => self.file_by_paths(old.as_deref(), new.as_deref()),
                None => crate::review::only((0..files.len()).filter(|&f| files[f].path() == on.path)),
            }
        };
        if at.is_none() {
            self.say(format!("Not in this diff any more: {}", on.path).into(), cx);
        }
        at
    }

    /// Lines `start..=end` of `file` as the diff shows them.
    fn lines_at(&self, file: usize, side: Side, start: u32, end: u32) -> Option<Lines> {
        let doc = self.shown.doc.as_ref()?;
        let f = doc.diff.files.get(file)?;
        let path = if side == Side::Old { f.old_path.clone() } else { f.new_path.clone() }?;
        let lines = doc.lines_of(file).map(|l| &doc.diff.lines[l as usize]);
        let numbered = lines.map(|l| (if side == Side::Old { l.old_no } else { l.new_no }, l));
        let text = numbered.filter(|(no, _)| (start..=end).contains(no)).map(|(no, l)| (no, doc.diff.line_text(l).to_owned())).collect();
        Some(Lines { side, path, start, end, text })
    }

    /// Comments on `lines`, if they are still that.
    fn comment_on_lines(&mut self, l: &Lines, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.shown.doc.as_ref().map(|d| &d.diff.files[..]).unwrap_or_default();
        let file = files.iter().position(|f| if l.side == Side::Old { f.old_path.as_ref() } else { f.new_path.as_ref() } == Some(&l.path));
        match file.filter(|&f| self.lines_at(f, l.side, l.start, l.end).is_some_and(|now| now.text == l.text)) {
            Some(f) => self.comment_on(f, l.side, l.start, l.end, window, cx),
            None => self.say(format!("Changed meanwhile: {}:{}", l.path, l.start).into(), cx),
        }
    }
}

fn says_mark(viewed: bool) -> &'static str {
    if viewed { "Mark Viewed" } else { "Mark Not Viewed" }
}

/// What a menu item does to the review.
type ItemFn = Box<dyn Fn(&mut Review, &mut Context<Review>)>;

fn menu(review: WeakEntity<Review>, in_diff: bool) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |menu, _, cx| {
        // Taken: what has no menu of its own doesn't get the one of what was right-clicked before.
        let Some(target) = review.update(cx, |r, _| r.menu_target.take()).ok().flatten() else { return menu };
        let Some(r) = review.upgrade() else { return menu };
        let r = r.read(cx);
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
            MenuTarget::File { path, file, line, serial } => {
                let mut menu = menu;
                // Files are found again when an item is picked: the diff may have been read again.
                let paths = r.shown.doc.as_ref().filter(|_| r.shown.serial == serial).and_then(|d| d.diff.files.get(file)).map(|f| (f.old_path.clone(), f.new_path.clone()));
                let on = OnFile { serial, file, paths, path: path.clone() };
                let on_file = |f: fn(&mut Review, usize, Option<u32>, &mut Context<Review>)| -> ItemFn {
                    let on = on.clone();
                    Box::new(move |this, cx| {
                        if let Some(file) = this.file_now(&on, cx) {
                            f(this, file, line, cx);
                        }
                    })
                };
                if in_diff {
                    let has_sel = r.shown.text_sel.is_some_and(|s| !s.is_empty());
                    menu = menu
                        .item(item("Copy", Some(Box::new(CopySelection)), Box::new(|this, cx| this.copy_selection(cx))).disabled(!has_sel))
                        .item(item("Select All", Some(Box::new(SelectAllInFile)), on_file(|this, file, _, cx| this.select_file_at(file, cx))))
                        .separator();
                    let name = r.menu_name.clone();
                    let text = r.selected_in_line().map(|s| s.text).or_else(|| name.as_ref().map(|n| n.symbol().to_owned()));
                    // An item that asks about the name, where its language is known.
                    let ask = |label: &'static str, action: Box<dyn Action>, f: fn(&mut Review, crate::navigation::Name, &mut Window, &mut Context<Review>)| {
                        let name = name.clone().filter(|n| r.knows(&n.spot.path, cx))?;
                        let review = review.clone();
                        Some(PopupMenuItem::new(label).action(action).on_click(move |_, window, cx| {
                            review.update(cx, |this, cx| f(this, name.clone(), window, cx)).ok();
                        }))
                    };
                    let mut items = vec![
                        ask("Go to Definition", Box::new(GoToDefinition), Review::go_to_definition),
                        ask("Find References", Box::new(FindReferences), |r, name, _, cx| r.find_references(name, cx)),
                    ];
                    items.push(text.map(|text| {
                        let review = review.clone();
                        PopupMenuItem::new("Search Repository").action(Box::new(SearchRepository)).on_click(move |_, window, cx| {
                            review.update(cx, |this, cx| this.search_repository_for(Some(text.clone()), window, cx)).ok();
                        })
                    }));
                    let mut any = false;
                    for item in items.into_iter().flatten() {
                        menu = menu.item(item);
                        any = true;
                    }
                    if any {
                        menu = menu.separator();
                    }
                    let lines = r.menu_row.and_then(|(row, side)| r.plus_lines(row, side));
                    if let Some(lines) = lines.and_then(|(file, side, start, end)| r.lines_at(file, side, start, end)) {
                        let review = review.clone();
                        menu = menu
                            .item(PopupMenuItem::new("Comment").action(Box::new(CommentOnLines)).on_click(move |_, window, cx| {
                                review.update(cx, |this, cx| this.comment_on_lines(&lines, window, cx)).ok();
                            }))
                            .separator();
                    }
                }
                if r.file.is_none() && r.shown.doc.as_ref().is_some_and(|d| !d.diff.files[file].binary) {
                    menu = menu.item(item("Open Whole File", None, on_file(|this, file, line, cx| this.open_file(file, line, cx))));
                    menu = if in_diff { menu.separator() } else { menu };
                }
                // In the diff its header has the box.
                if !in_diff && r.file.is_none() {
                    if r.views_known() {
                        let mark: fn(&mut Review, usize, Option<u32>, &mut Context<Review>) =
                            if r.view(file) == View::Yes { |this, file, _, cx| this.mark_viewed(&[file], false, cx) } else { |this, file, _, cx| this.mark_viewed(&[file], true, cx) };
                        menu = menu.item(match r.view(file) {
                            View::Yes => item(says_mark(false), None, on_file(mark)),
                            _ => item(says_mark(true), Some(Box::new(MarkViewed)), on_file(mark)),
                        });
                    }
                    menu = menu.separator();
                }
                menu = path_items(menu, path.clone());
                if r.editor_path(file).is_some() {
                    menu = menu
                        .separator()
                        .item(item("Open in Editor", Some(Box::new(OpenInEditor)), on_file(|this, file, line, cx| this.open_in_editor(file, line, cx))));
                }
                menu
            }
            MenuTarget::Dir { path } => {
                let files = r.files_in(&path);
                if files.is_empty() || !r.views_known() {
                    return path_items(menu, path);
                }
                let (dir, mark) = (path.clone(), files.iter().any(|&f| r.view(f) != View::Yes));
                let menu = menu.item(item(says_mark(mark), None, Box::new(move |this, cx| this.mark_viewed(&this.files_in(&dir), mark, cx)))).separator();
                path_items(menu, path)
            }
            MenuTarget::Listed { path } => path_items(menu, path),
            MenuTarget::Commit(sha) => {
                let Some(subject) = r.subject_of(&sha) else { return menu };
                let version = Version::of(sha.to_string(), &sha, false);
                menu.item(item("Browse Files", None, Box::new(move |this, cx| this.browse(version.clone(), cx))))
                    .separator()
                    .item(item("Copy Hash", None, Box::new(move |_, cx| copy(sha.to_string(), cx))))
                    .item(item("Copy Subject", None, Box::new(move |_, cx| copy(subject.clone(), cx))))
            }
            MenuTarget::Comment { id, message } => comment_menu(menu, &review, r, id, message, cx),
        }
    }
}

/// [`ItemFn`] of an item that needs the window.
type WindowItemFn = Box<dyn Fn(&mut Review, &mut Window, &mut Context<Review>)>;

/// The menu of comment `id` in the list, opened on its `message`, or beside them.
fn comment_menu(menu: PopupMenu, review: &WeakEntity<Review>, r: &Review, id: u32, message: Option<u32>, cx: &App) -> PopupMenu {
    let Some(t) = r.comments.thread(id).map(|s| &s.thread) else { return menu };
    let item = |label: &'static str, action: Option<Box<dyn Action>>, f: WindowItemFn| {
        let review = review.clone();
        PopupMenuItem::new(label).when_some(action, |i, a| i.action(a)).on_click(move |_, window, cx| {
            review.update(cx, |this, cx| f(this, window, cx)).ok();
        })
    };
    let (open, last) = (t.is_open(), t.messages.last().map_or(0, |m| m.id));
    let said = message.and_then(|m| t.messages.iter().find(|said| said.id == m)).unwrap_or(&t.messages[0]).text.clone();
    let toggle = item(if open { "Resolve" } else { "Reopen" }, Some(Box::new(ToggleResolved)), Box::new(move |this, window, cx| this.toggle_listed(id, open, last, window, cx)));
    menu.item(toggle.disabled(r.is_answering(id, cx)))
        .item(item("Reply", Some(Box::new(CommentOnLines)), Box::new(move |this, window, cx| this.reply_from_list(id, window, cx))))
        .when(r.unseen.contains_key(&id), |menu| menu.item(item("Mark Seen", None, Box::new(move |this, _, cx| this.see_comment(id, last, cx)))))
        .separator()
        .item(item("Copy Text", None, Box::new(move |_, _, cx| copy(said.clone(), cx))))
        .when(r.commented_line(id).is_some(), |menu| {
            menu.item(item("Open in Editor", Some(Box::new(OpenInEditor)), Box::new(move |this, _, cx| this.edit_commented(id, cx))))
        })
        .separator()
        .item(item("Delete Comment", None, Box::new(move |this, window, cx| this.ask_to_delete(id, window, cx))))
}

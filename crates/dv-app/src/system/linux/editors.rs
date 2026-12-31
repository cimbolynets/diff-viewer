//! The desktop's apps that edit code.

use super::System;
use super::entries::{Entry, Folders};
use crate::editor::Editor;
use crate::system::Editors;
use gpui::{Image, ImageFormat};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn editor(entry: Entry) -> Editor {
    Editor { id: entry.id, name: entry.name, path: entry.path }
}

impl Editors for System {
    fn default_command(&self) -> &'static str {
        "xdg-open {file}"
    }

    /// An entry of the desktop's, or a program.
    fn at(&self, path: PathBuf) -> Option<Editor> {
        Folders::of_the_desktop().at(&path).map(editor)
    }

    fn find(&self, id: &str) -> Option<Editor> {
        if Path::new(id).is_absolute() {
            return self.at(id.into());
        }
        Folders::of_the_desktop().entry(id).map(editor)
    }

    fn installed(&self) -> Vec<Editor> {
        Folders::of_the_desktop().editors().into_iter().map(editor).collect()
    }

    fn icon(&self, editor: &Editor) -> Option<Arc<Image>> {
        let path = Folders::of_the_desktop().icon(&Entry::at(&editor.path)?)?;
        let format = if path.extension()? == "svg" { ImageFormat::Svg } else { ImageFormat::Png };
        Some(Arc::new(Image::from_bytes(format, std::fs::read(path).ok()?)))
    }

    fn command(&self, editor: &Editor, file: &Path, line: u32) -> Vec<String> {
        // Gone since it was found: its name says in the error which it was.
        Entry::at(&editor.path).map_or_else(|| vec![editor.path.to_string_lossy().into_owned()], |entry| entry.command(file, line))
    }
}

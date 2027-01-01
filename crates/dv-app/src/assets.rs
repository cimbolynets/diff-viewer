//! Icons: GPUI Kit's defaults plus the few extra Lucide icons the app uses, and files' glyphs
//! (Seti's, VS Code's own: `icons/files/`, under the MIT license in `LICENSE-SETI` there).

use anyhow::Result;
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")) as &[u8])),*]
    };
}

const ICONS: &[(&str, &[u8])] = icons![
    "app-window",
    "book-open-text",
    "arrow-down-narrow-wide",
    "arrow-down-wide-narrow",
    "arrow-left-right",
    "arrow-up-down",
    "circle-check",
    "download",
    "folder-git-2",
    "folder-tree",
    "funnel",
    "cloud",
    "cloud-upload",
    "file-diff",
    "file-pen",
    "git-commit-horizontal",
    "git-compare",
    "git-merge",
    "git-pull-request",
    "laptop",
    "kind-code",
    "files/audio",
    "files/c",
    "files/c-sharp",
    "files/clojure",
    "files/config",
    "files/cpp",
    "files/css",
    "files/csv",
    "files/dart",
    "files/db",
    "files/default",
    "files/docker",
    "files/elixir",
    "files/elm",
    "files/font",
    "files/git_ignore",
    "files/go",
    "files/haskell",
    "files/html",
    "files/image",
    "files/java",
    "files/javascript",
    "files/json",
    "files/kotlin",
    "files/less",
    "files/license",
    "files/lock",
    "files/lua",
    "files/makefile",
    "files/markdown",
    "files/npm",
    "files/ocaml",
    "files/pdf",
    "files/perl",
    "files/php",
    "files/python",
    "files/r",
    "files/react",
    "files/ruby",
    "files/rust",
    "files/sass",
    "files/scala",
    "files/shell",
    "files/stylus",
    "files/svelte",
    "files/svg",
    "files/swift",
    "files/tsconfig",
    "files/typescript",
    "files/video",
    "files/vue",
    "files/xml",
    "files/yml",
    "files/zig",
    "files/zip",
    "tag",
    "git-branch",
    "layout-file",
    "layout-scroll",
    "list-chevrons-down-up",
    "list-chevrons-up-down",
    "message-square",
    "palette",
    "panel-left",
    "pencil",
    "regex",
    "rotate-cw",
    "route",
    "settings",
    "sliders-horizontal",
    "square-arrow-out-up-right",
    "square-terminal",
    "trash",
    "triangle-alert",
    "type",
    "unfold-vertical",
    "view-split",
    "view-unified",
];

/// Path of a bundled app icon, for `Icon::empty().path(..)`.
pub fn icon(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out = gpui_kit_assets::Assets.list(path)?;
        out.extend(ICONS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)));
        out.sort();
        out.dedup();
        Ok(out)
    }
}

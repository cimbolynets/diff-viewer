//! Icons: GPUI Kit's defaults plus the few extra Lucide icons the app uses.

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
    "arrow-left-right",
    "chevrons-down-up",
    "chevrons-up-down",
    "columns-2",
    "download",
    "file-stack",
    "folder-git-2",
    "funnel",
    "cloud",
    "file-diff",
    "git-commit-horizontal",
    "kind-code",
    "kind-config",
    "kind-data",
    "kind-docs",
    "kind-image",
    "kind-lock",
    "kind-markup",
    "kind-other",
    "kind-style",
    "kind-test",
    "tag",
    "git-branch",
    "git-compare",
    "layout-file",
    "layout-scroll",
    "list-chevrons-down-up",
    "list-chevrons-up-down",
    "panel-left",
    "regex",
    "rows-2",
    "settings",
    "sliders-horizontal",
    "square-arrow-out-up-right",
    "square-terminal",
    "text-search",
    "triangle-alert",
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

//! How a changed file is marked in lists and headers: its status (git's letter, a colored
//! edge bar and a tinted name, struck through when deleted) and a gray glyph for its kind.

use crate::review::app_icon;
use crate::theme::*;
use dv_core::model::FileStatus;
use gpui::{FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px};

/// What kind of file a path is, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Code,
    Test,
    Data,
    Config,
    Docs,
    Style,
    Markup,
    Image,
    Lock,
    Other,
}

pub fn kind(path: &str) -> Kind {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    const LOCKS: &[&str] = &["pnpm-lock.yaml", "package-lock.json", "yarn.lock", "bun.lockb", "go.sum", "npm-shrinkwrap.json"];
    if name.ends_with(".lock") || LOCKS.contains(&name) {
        return Kind::Lock;
    }
    // A dotfile (`.gitignore`) has no extension; `Makefile.am` has one nobody knows.
    let ext = match name.rsplit_once('.') {
        Some(("", _)) => return Kind::Config,
        Some((_, e)) => e,
        None => "",
    };
    let base = match ext {
        "rs" | "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "go" | "py" | "rb" | "java" | "kt" | "kts" | "swift" | "c"
        | "h" | "cc" | "cpp" | "hpp" | "cs" | "php" | "sh" | "bash" | "zsh" | "fish" | "lua" | "vue" | "svelte" | "astro" | "scala"
        | "ex" | "exs" | "dart" | "zig" | "sql" | "m" | "mm" | "pl" | "r" | "elm" | "hs" | "ml" | "clj" => Kind::Code,
        "json" | "jsonc" | "json5" | "ndjson" | "csv" | "tsv" => Kind::Data,
        "yml" | "yaml" | "toml" | "ini" | "cfg" | "conf" | "env" | "properties" | "plist" | "editorconfig" => Kind::Config,
        "md" | "mdx" | "markdown" | "txt" | "rst" | "adoc" => Kind::Docs,
        "css" | "scss" | "sass" | "less" | "styl" | "pcss" | "postcss" => Kind::Style,
        "html" | "htm" | "xhtml" | "xml" => Kind::Markup,
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "bmp" | "avif" | "tif" | "tiff" => Kind::Image,
        "" => match name {
            "dockerfile" | "makefile" | "justfile" | "procfile" | "gemfile" | "rakefile" => Kind::Config,
            "license" | "licence" | "readme" | "changelog" | "authors" | "contributing" | "notice" | "copying" => Kind::Docs,
            _ => Kind::Other,
        },
        _ => Kind::Other,
    };
    let test = name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || name.ends_with("_test.go")
        || name.ends_with("_test.rs")
        || name.ends_with("_test.py")
        || p.contains("__tests__/")
        || p.starts_with("tests/")
        || p.contains("/tests/");
    if base == Kind::Code && test { Kind::Test } else { base }
}

impl Kind {
    fn icon(self) -> &'static str {
        match self {
            Kind::Code => "kind-code",
            Kind::Test => "kind-test",
            Kind::Data => "kind-data",
            Kind::Config => "kind-config",
            Kind::Docs => "kind-docs",
            Kind::Style => "kind-style",
            Kind::Markup => "kind-markup",
            Kind::Image => "kind-image",
            Kind::Lock => "kind-lock",
            Kind::Other => "kind-other",
        }
    }
}

/// The gray glyph of `path`'s kind.
pub fn glyph(path: &str) -> impl IntoElement {
    app_icon(kind(path).icon()).size(px(14.)).flex_none().text_color(c(GLYPH))
}

/// Git's letter for the status, in its color.
pub fn letter(status: FileStatus) -> gpui::Div {
    div()
        .w(px(12.))
        .flex_none()
        .text_center()
        .font_family(MONO_FONT)
        .text_size(tx(10.5))
        .font_weight(FontWeight::BOLD)
        .text_color(c(status_color(status)))
        .child(status.letter().to_string())
}

/// A file name tinted with its status; struck through and faded when deleted.
pub fn name(text: impl Into<SharedString>, status: FileStatus) -> gpui::Div {
    div()
        .text_color(c(status_color(status)))
        .when(status == FileStatus::Deleted, |d| d.line_through().opacity(if is_light() { 0.92 } else { 0.62 }))
        .child(text.into())
}

/// The status bar on the left edge of a row (`inset` from its top and bottom) or header;
/// the row must be `relative`.
pub fn edge_bar(status: FileStatus, inset: f32, width: f32) -> gpui::Div {
    div()
        .absolute()
        .left_0()
        .top(px(inset))
        .bottom(px(inset))
        .w(px(width))
        .rounded(px(if inset > 0. { 2. } else { 0. }))
        .bg(c(status_color(status)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_names_and_extensions() {
        let cases = [
            ("packages/vite/src/node/server/hmr.ts", Kind::Code),
            ("playground/react/App.tsx", Kind::Code),
            ("src/main.rs", Kind::Code),
            ("packages/vite/src/node/server/__tests__/watcher.spec.ts", Kind::Test),
            ("src/a.test.js", Kind::Test),
            ("tests/cli.rs", Kind::Test),
            ("pkg/server_test.go", Kind::Test),
            ("packages/vite/src/node/__tests__/fixtures/data.json", Kind::Data),
            ("package.json", Kind::Data),
            ("renovate.json5", Kind::Data),
            (".github/workflows/ci.yml", Kind::Config),
            ("Cargo.toml", Kind::Config),
            (".gitignore", Kind::Config),
            ("Dockerfile", Kind::Config),
            ("docs/guide/api-environment.md", Kind::Docs),
            ("LICENSE", Kind::Docs),
            ("CHANGELOG.md", Kind::Docs),
            ("playground/css/style.module.css", Kind::Style),
            ("a/b.scss", Kind::Style),
            ("playground/css/index.html", Kind::Markup),
            ("playground/react/logo.png", Kind::Image),
            ("public/icon.SVG", Kind::Image),
            ("pnpm-lock.yaml", Kind::Lock),
            ("Cargo.lock", Kind::Lock),
            ("package-lock.json", Kind::Lock),
            ("bin/data.bin", Kind::Other),
            ("Makefile.am", Kind::Other),
        ];
        for (path, want) in cases {
            assert_eq!(kind(path), want, "{path}");
        }
    }
}

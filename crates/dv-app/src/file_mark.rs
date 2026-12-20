//! How a changed file is marked in lists and headers: its status (git's letter, a colored
//! edge bar and a tinted name, struck through when deleted) and a gray glyph for its kind.

use crate::review::app_icon;
use crate::theme::*;
use dv_core::model::FileStatus;
use serde::{Deserialize, Serialize};
use gpui::{FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px};

/// What kind of file a path is, by its name (and in `settings.json`, the kinds hidden).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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
    if base == Kind::Code && is_test(path) { Kind::Test } else { base }
}

/// Whether a path is a test's, by its name or a folder it is in: there, also what tests use.
fn is_test(path: &str) -> bool {
    const FOLDERS: &[&str] = &["test", "tests", "__tests__", "__mocks__", "__snapshots__", "e2e"];
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    if folders.split('/').any(|f| FOLDERS.iter().any(|t| f.eq_ignore_ascii_case(t))) {
        return true;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    // `CartTest.java`, but not `Latest.java`.
    let camel = matches!(ext, "java" | "kt" | "cs" | "swift" | "php" | "scala" | "groovy") && (stem.ends_with("Test") || stem.ends_with("Tests"));
    let (name, stem) = (name.to_ascii_lowercase(), stem.to_ascii_lowercase());
    camel
        || name.contains(".test.")
        || name.contains(".spec.")
        // `context.int-spec.ts`, `app.e2e-spec.ts`, `a.unit-test.js`.
        || name.contains("-spec.")
        || name.contains("-test.")
        || name.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || name.ends_with(".snap")
}

impl Kind {
    /// All of them, as the filter lists them.
    pub const ALL: [Kind; 10] = [
        Kind::Code,
        Kind::Test,
        Kind::Style,
        Kind::Markup,
        Kind::Data,
        Kind::Config,
        Kind::Docs,
        Kind::Image,
        Kind::Lock,
        Kind::Other,
    ];

    /// What the filter takes a path for: everything tests consist of is one kind.
    pub fn to_filter(path: &str) -> Kind {
        if is_test(path) { Kind::Test } else { kind(path) }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Code => "Code",
            Kind::Test => "Tests",
            Kind::Data => "Data",
            Kind::Config => "Config",
            Kind::Docs => "Docs",
            Kind::Style => "Styles",
            Kind::Markup => "Markup",
            Kind::Image => "Images",
            Kind::Lock => "Lock files",
            Kind::Other => "Other",
        }
    }

    /// Its gray glyph.
    pub fn glyph(self) -> impl IntoElement {
        app_icon(self.icon()).size(px(14.)).flex_none().text_color(c(GLYPH))
    }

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
    kind(path).glyph()
}

/// Git's letter for the status, in its color.
pub fn letter(status: FileStatus) -> gpui::Div {
    div()
        .w(px(12.))
        .flex_none()
        .text_center()
        .font_family(MONO_FONT)
        .text_size(tx(SMALL))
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

    #[test]
    fn tests_are_told_by_name_or_folder() {
        let tests = [
            "src/cart.test.ts",
            "src/order.spec.ts",
            "src/context.int-spec.ts",
            "test-app/app.e2e-spec.ts",
            "src/a.unit-test.js",
            "pkg/server_test.go",
            "tool/test_parse.py",
            "spec/models/cart_spec.rb",
            "src/test/java/CartTest.java",
            "Sources/CartTests.swift",
            "Shop/CartTests.cs",
            "e2e/checkout.ts",
            "crates/app/src/e2e/fits.rs",
            "web/__mocks__/api.ts",
            // What tests use, whatever it is.
            "tests/fixtures/orders.json",
            "src/__snapshots__/cart.snap",
            "src/__tests__/data.yml",
        ];
        for path in tests {
            assert_eq!(Kind::to_filter(path), Kind::Test, "{path}");
        }
        for (path, want) in [
            ("src/latest.ts", Kind::Code),
            ("src/Latest.java", Kind::Code),
            ("src/contest/entry.ts", Kind::Code),
            ("src/testing.ts", Kind::Code),
            ("docs/tests.md", Kind::Docs),
            ("spec/openapi.yaml", Kind::Config),
            ("Cargo.lock", Kind::Lock),
        ] {
            assert_eq!(Kind::to_filter(path), want, "{path}");
        }
    }
}

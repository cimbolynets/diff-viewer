//! How a changed file is marked in lists and headers: its status (git's letter, a colored
//! edge bar and a tinted name, struck through when deleted) and a glyph for its language or
//! for what else it is, VS Code's own (Seti's), in the color of its language (gray for what
//! isn't code).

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

/// A language code is written in (or styled, or marked up), which its glyph is tinted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Language {
    /// In OKLCH degrees.
    pub hue: f64,
    /// How colored, from 0 (gray) to 1.
    pub chroma: f64,
}

impl Language {
    /// As light as the others and a little colored, in the light or dark look.
    pub fn color(self) -> u32 {
        let (l, c) = if is_light() { (0.56, 0.13) } else { (0.75, 0.12) };
        oklch(l, c * self.chroma, self.hue)
    }
}

/// The language of `path`, by its extension. The colors are the ones people know them by,
/// apart where languages are often in one repository.
pub fn language(path: &str) -> Option<Language> {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let (hue, chroma) = match ext {
        "ts" | "tsx" | "mts" | "cts" => (255., 1.),
        // Yellow needs more of it not to look olive.
        "js" | "jsx" | "mjs" | "cjs" => (92., 1.15),
        "py" => (215., 1.),
        "go" => (190., 1.),
        "rs" => (58., 1.),
        "java" => (65., 1.),
        "kt" | "kts" => (290., 1.),
        "swift" => (40., 1.),
        "c" | "h" => (245., 0.5),
        "cc" | "cpp" | "hpp" => (350., 1.),
        "cs" => (145., 1.),
        "rb" => (15., 1.),
        "php" => (275., 1.),
        "sh" | "bash" | "zsh" | "fish" => (130., 1.),
        "lua" => (265., 1.),
        "vue" => (160., 1.),
        "svelte" | "html" | "htm" | "xhtml" => (32., 1.),
        "astro" => (45., 1.),
        "scala" => (20., 1.),
        "ex" | "exs" => (310., 1.),
        "dart" => (195., 1.),
        "zig" => (78., 1.),
        "sql" => (325., 1.),
        "m" | "mm" => (250., 1.),
        "pl" => (225., 1.),
        "r" => (240., 1.),
        "elm" => (200., 1.),
        "hs" => (300., 1.),
        "ml" => (55., 1.),
        "clj" => (140., 1.),
        "css" | "pcss" | "postcss" => (300., 1.),
        "scss" | "sass" => (340., 1.),
        "less" => (240., 1.),
        "styl" => (25., 1.),
        _ => return None,
    };
    Some(Language { hue, chroma })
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
}

/// The glyph of `path` (the name of an app icon): its language's, else that of what else it
/// is, by its name, its extension or its kind.
pub fn mark(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let kind = kind(path);
    if kind == Kind::Lock {
        return "files/lock";
    }
    match name.as_str() {
        "package.json" => return "files/npm",
        "dockerfile" | "containerfile" => return "files/docker",
        "makefile" | "gnumakefile" => return "files/makefile",
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" => return "files/git_ignore",
        _ => {}
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    if ["license", "licence", "copying"].iter().any(|l| stem.starts_with(l)) && matches!(ext, "" | "md" | "txt") {
        return "files/license";
    }
    if (stem.starts_with("tsconfig") || stem.starts_with("jsconfig")) && ext == "json" {
        return "files/tsconfig";
    }
    match ext {
        "ts" | "mts" | "cts" => "files/typescript",
        "tsx" | "jsx" => "files/react",
        "js" | "mjs" | "cjs" => "files/javascript",
        "py" => "files/python",
        "go" => "files/go",
        "rs" => "files/rust",
        "java" => "files/java",
        "kt" | "kts" => "files/kotlin",
        "swift" => "files/swift",
        "c" | "h" | "m" | "mm" => "files/c",
        "cc" | "cpp" | "hpp" => "files/cpp",
        "cs" => "files/c-sharp",
        "rb" => "files/ruby",
        "php" => "files/php",
        "sh" | "bash" | "zsh" | "fish" => "files/shell",
        "lua" => "files/lua",
        "vue" => "files/vue",
        "svelte" => "files/svelte",
        "html" | "htm" | "xhtml" => "files/html",
        "scala" => "files/scala",
        "ex" | "exs" => "files/elixir",
        "dart" => "files/dart",
        "zig" => "files/zig",
        "sql" => "files/db",
        "pl" => "files/perl",
        "r" => "files/r",
        "elm" => "files/elm",
        "hs" => "files/haskell",
        "ml" => "files/ocaml",
        "clj" => "files/clojure",
        "css" | "pcss" | "postcss" => "files/css",
        "scss" | "sass" => "files/sass",
        "less" => "files/less",
        "styl" => "files/stylus",
        "json" | "jsonc" | "json5" | "ndjson" => "files/json",
        "csv" | "tsv" => "files/csv",
        "yml" | "yaml" => "files/yml",
        "md" | "mdx" | "markdown" => "files/markdown",
        "xml" => "files/xml",
        "svg" => "files/svg",
        "pdf" => "files/pdf",
        "zip" | "gz" | "tgz" | "tar" | "bz2" | "xz" | "7z" | "rar" => "files/zip",
        "woff" | "woff2" | "ttf" | "otf" | "eot" => "files/font",
        "mp4" | "mov" | "webm" | "mkv" | "avi" => "files/video",
        "mp3" | "wav" | "ogg" | "flac" | "m4a" | "aac" => "files/audio",
        _ => match kind {
            // Astro.
            Kind::Code | Kind::Test => "kind-code",
            Kind::Config => "files/config",
            Kind::Image => "files/image",
            Kind::Style => "files/css",
            Kind::Markup => "files/html",
            Kind::Data => "files/json",
            Kind::Docs | Kind::Lock | Kind::Other => "files/default",
        },
    }
}

/// The glyph of `path` ([`mark`]), in the color of its language; gray when it has none.
pub fn glyph(path: &str) -> impl IntoElement {
    let color = language(path).map_or_else(|| GLYPH.hex(), Language::color);
    app_icon(mark(path)).size(px(14.)).flex_none().text_color(c(color))
}

/// Git's letter for the status, in its color.
pub fn letter(status: FileStatus) -> gpui::Div {
    div()
        .w(px(12.))
        .flex_none()
        .text_center()
        .font_family(mono_font())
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

    /// A path of each kind there is a glyph for, and the glyph.
    const MARKS: &[(&str, &str)] = &[
        ("src/a.ts", "typescript"),
        ("x.mts", "typescript"),
        ("src/a.spec.ts", "typescript"),
        ("web/App.tsx", "react"),
        ("web/App.jsx", "react"),
        ("a.js", "javascript"),
        ("a.mjs", "javascript"),
        ("tool/run.py", "python"),
        ("main.go", "go"),
        ("src/main.rs", "rust"),
        ("A.java", "java"),
        ("b.kt", "kotlin"),
        ("C.swift", "swift"),
        ("a.c", "c"),
        ("a.h", "c"),
        ("View.m", "c"),
        ("a.cpp", "cpp"),
        ("a.hpp", "cpp"),
        ("A.cs", "c-sharp"),
        ("a.rb", "ruby"),
        ("a.php", "php"),
        ("run.sh", "shell"),
        ("a.zsh", "shell"),
        ("a.lua", "lua"),
        ("A.vue", "vue"),
        ("A.svelte", "svelte"),
        ("index.html", "html"),
        ("a.scala", "scala"),
        ("a.ex", "elixir"),
        ("a.dart", "dart"),
        ("a.zig", "zig"),
        ("q.sql", "db"),
        ("a.pl", "perl"),
        ("a.R", "r"),
        ("A.elm", "elm"),
        ("A.hs", "haskell"),
        ("a.ml", "ocaml"),
        ("a.clj", "clojure"),
        ("a.module.css", "css"),
        ("a.scss", "sass"),
        ("a.less", "less"),
        ("a.styl", "stylus"),
        ("data.json", "json"),
        ("renovate.json5", "json"),
        ("package.json", "npm"),
        ("tsconfig.json", "tsconfig"),
        ("tsconfig.node.json", "tsconfig"),
        ("data.csv", "csv"),
        (".github/workflows/ci.yml", "yml"),
        ("Cargo.toml", "config"),
        (".env", "config"),
        (".bashrc", "config"),
        ("README.md", "markdown"),
        ("notes.txt", "default"),
        ("LICENSE", "license"),
        ("LICENSE.md", "license"),
        ("feed.xml", "xml"),
        ("logo.png", "image"),
        ("public/icon.SVG", "svg"),
        ("Cargo.lock", "lock"),
        ("pnpm-lock.yaml", "lock"),
        ("package-lock.json", "lock"),
        ("Dockerfile", "docker"),
        ("Makefile", "makefile"),
        (".gitignore", "git_ignore"),
        ("guide.pdf", "pdf"),
        ("dist.tar.gz", "zip"),
        ("a.woff2", "font"),
        ("intro.mp4", "video"),
        ("ding.wav", "audio"),
        ("bin/data.bin", "default"),
        ("Makefile.am", "default"),
    ];

    /// Each language has its own glyph, in its tests too; other files the glyph of what they are.
    #[test]
    fn a_file_shows_the_glyph_of_its_language_or_of_what_it_is() {
        for &(path, want) in MARKS {
            assert_eq!(mark(path), format!("files/{want}"), "{path}");
        }
        // Astro has none of its own: the glyph of code.
        assert_eq!(mark("src/Page.astro"), "kind-code");
    }

    /// Every glyph a file can show is bundled, and every bundled one is shown for something.
    #[test]
    fn the_glyphs_are_bundled_and_used() {
        use gpui::AssetSource;
        let shown: Vec<&str> = MARKS.iter().map(|&(path, _)| mark(path)).chain([mark("a.astro")]).collect();
        for name in &shown {
            assert!(crate::assets::Assets.load(&crate::assets::icon(name)).ok().flatten().is_some(), "{name} isn't bundled");
        }
        for path in crate::assets::Assets.list("icons/files/").unwrap() {
            let name = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")).unwrap();
            assert!(shown.contains(&name), "{name} is bundled for nothing");
        }
    }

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
    fn code_is_tinted_by_its_language() {
        let hue = |p: &str| language(p).map(|l| l.hue);
        // A language has one color, in its tests too.
        for (a, b) in [("src/a.ts", "web/App.tsx"), ("a.mjs", "b.js"), ("src/a.spec.ts", "src/a.ts"), ("x.cc", "x.hpp"), ("a.bash", "b.sh"), ("A.PY", "b.py")] {
            assert_eq!(hue(a), hue(b), "{a} {b}");
        }
        // Those often in one repository look apart.
        let pairs = [
            ("ts", "js"), ("ts", "css"), ("ts", "html"), ("js", "css"), ("js", "html"), ("css", "html"), ("css", "scss"), ("ts", "vue"),
            ("py", "ts"), ("py", "js"), ("py", "sh"), ("py", "sql"), ("rs", "ts"), ("rs", "html"), ("rs", "sh"), ("go", "ts"),
            ("go", "sh"), ("java", "kt"), ("swift", "m"), ("c", "cpp"), ("rb", "js"), ("cs", "ts"), ("php", "js"),
        ];
        for (a, b) in pairs {
            let [x, y] = [a, b].map(|e| hue(&format!("f.{e}")).unwrap_or_else(|| panic!("{e}")));
            let apart = (x - y).abs().min(360. - (x - y).abs());
            assert!(apart >= 25., "{a} {b}: {apart}°");
        }
        // What isn't code keeps the gray glyph.
        for path in ["package.json", "Cargo.toml", ".github/workflows/ci.yml", "README.md", "LICENSE", "logo.png", "Cargo.lock", ".gitignore", ".bashrc", "Makefile", "data.csv", "bin/data.bin"] {
            assert_eq!(hue(path), None, "{path}");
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

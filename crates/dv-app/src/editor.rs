//! Opening a file in the user's editor: the `editor` setting is a command with `{file}`
//! and `{line}` placeholders (e.g. `zed {file}:{line}`, `code -g {file}:{line}`); without
//! one, macOS `open` picks the default app.

use std::path::Path;
use std::process::{Command, Stdio};

pub const DEFAULT: &str = "open {file}";

/// The command's arguments with placeholders filled in. Each word is one argument, so a
/// path with spaces stays whole.
pub fn args(template: &str, file: &Path, line: u32) -> Vec<String> {
    let file = file.to_string_lossy();
    let line = line.max(1).to_string();
    template.split_whitespace().map(|w| w.replace("{file}", &file).replace("{line}", &line)).collect()
}

/// Starts the editor without waiting for it. It runs through the login shell, so commands
/// on the user's shell PATH work when the app was started from Finder.
pub fn open(template: Option<&str>, file: &Path, line: u32) -> std::io::Result<()> {
    let args = args(template.unwrap_or(DEFAULT), file, line);
    if args.is_empty() {
        return Err(std::io::Error::other("empty editor command"));
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
    Command::new(shell)
        .arg("-lc")
        .arg(r#"exec "$0" "$@""#)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_and_spaces() {
        let f = Path::new("/a b/c.rs");
        assert_eq!(args("zed {file}:{line}", f, 12), ["zed", "/a b/c.rs:12"]);
        assert_eq!(args("idea --line {line} {file}", f, 0), ["idea", "--line", "1", "/a b/c.rs"]);
        assert_eq!(args(DEFAULT, f, 3), ["open", "/a b/c.rs"]);
    }

    #[test]
    fn runs_through_the_shell() {
        let dir = std::env::temp_dir().join(format!("dv-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        // `touch` stands in for an editor: it receives the filled-in path.
        open(Some("touch {file}"), &out, 1).unwrap();
        for _ in 0..100 {
            if out.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(out.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

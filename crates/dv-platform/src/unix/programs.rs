//! Running other programs, and the script that updates the app.

use crate::app;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// [`Tools::in_shell`](crate::Tools::in_shell) in `shell`, the user's if they have one.
pub(crate) fn in_shell(shell: Option<OsString>, usual: &str, args: &[String]) -> Command {
    let shell = shell.unwrap_or_else(|| usual.into());
    let name = Path::new(&shell).file_name().and_then(OsStr::to_str).unwrap_or_default();
    // A shell of another language can't run what is written for `sh`.
    let (shell, script) = match name {
        "fish" => (shell.as_os_str(), "exec $argv"),
        "sh" | "bash" | "zsh" | "dash" | "ash" | "ksh" | "mksh" => (shell.as_os_str(), r#"exec "$0" "$@""#),
        _ => (OsStr::new("/bin/sh"), r#"exec "$0" "$@""#),
    };
    let mut command = Command::new(shell);
    command.arg("-lc").arg(script).args(args);
    command
}

/// Where the script is that installs the app, for a copy of `version`. The one on `main`, which the
/// README installs with, knows how the latest release is packed. A pre-release can be ahead of that, and
/// has its own.
fn script(version: &str) -> String {
    let at = if version.contains('-') { format!("v{version}") } else { "main".to_owned() };
    format!("https://raw.githubusercontent.com/cimbolynets/diff-viewer/{at}/scripts/install.sh")
}

/// [`Updates::run`](crate::Updates::run). Becomes the script, which says the rest. Nothing named `dv`
/// is left running by this, so the script can tell whether the app is.
pub(crate) fn become_installer(mut curl: Command) -> String {
    let fetched = curl
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--connect-timeout", "20"])
        .arg(script(env!("CARGO_PKG_VERSION")))
        .stdin(Stdio::null())
        .output();
    let which = app().is_alpha().then_some("--pre-release");
    match fetched {
        Ok(out) if out.status.success() => Command::new("/bin/sh").arg("-c").arg(OsString::from_vec(out.stdout)).arg("sh").args(which).exec().to_string(),
        Ok(out) => String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_owned(),
        Err(e) => format!("can't run curl: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pre_release_is_updated_by_its_own_script() {
        assert!(script("1.2.0").ends_with("/diff-viewer/main/scripts/install.sh"));
        assert!(script("1.2.0-alpha.1").ends_with("/diff-viewer/v1.2.0-alpha.1/scripts/install.sh"));
    }

    #[test]
    fn each_shell_is_told_in_its_own_language() {
        let line = |shell: Option<&str>| {
            let command = in_shell(shell.map(Into::into), "/bin/zsh", &["code".into(), "a b".into()]);
            let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            format!("{} {}", command.get_program().to_string_lossy(), args.join("|"))
        };
        assert_eq!(line(None), r#"/bin/zsh -lc|exec "$0" "$@"|code|a b"#);
        assert_eq!(line(Some("/usr/bin/bash")), r#"/usr/bin/bash -lc|exec "$0" "$@"|code|a b"#);
        assert_eq!(line(Some("/usr/bin/fish")), "/usr/bin/fish -lc|exec $argv|code|a b");
        assert_eq!(line(Some("/usr/bin/nu")), r#"/bin/sh -lc|exec "$0" "$@"|code|a b"#);
    }
}

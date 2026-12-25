//! `dv update`: the latest release in place of the app there is.

use crate::Env;
use crate::commands::Failure;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

/// Where the script puts the app.
const APP: &str = "/Applications/Diff Viewer.app";
/// The script that the README installs with. The one on `main` knows how the latest release is packed.
const SCRIPT: &str = "https://raw.githubusercontent.com/cimbolynets/diff-viewer/main/scripts/install.sh";

/// Whether this app is the one the script would replace: beside one elsewhere it would put another.
pub(crate) fn check(env: &Env) -> Result<(), Failure> {
    if env.exe.starts_with(APP) {
        return Ok(());
    }
    Err(Failure::Error(format!("only the app in /Applications can be updated, not {}", env.exe.display())))
}

/// Becomes the script, which says the rest; returns why it couldn't. Nothing named `dv` is left
/// running by this, so the script can tell whether the app is.
pub(crate) fn run() -> String {
    let fetched = Command::new("/usr/bin/curl")
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--connect-timeout", "20", SCRIPT])
        .stdin(Stdio::null())
        .output();
    match fetched {
        Ok(out) if out.status.success() => Command::new("/bin/sh").arg("-c").arg(OsString::from_vec(out.stdout)).exec().to_string(),
        Ok(out) => String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_owned(),
        Err(e) => format!("can't run curl: {e}"),
    }
}

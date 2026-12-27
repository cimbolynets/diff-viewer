//! The language servers the app knows: finding them on this machine, and getting them.

use crate::Server;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Known {
    RustAnalyzer,
    Ty,
    Gopls,
}

/// A published build: where it is, and its SHA-256.
struct Download {
    version: &'static str,
    url: &'static str,
    sha256: &'static str,
    /// Of the download, in MB.
    size: u32,
}

impl Known {
    pub const ALL: [Known; 3] = [Known::RustAnalyzer, Known::Ty, Known::Gopls];

    pub fn name(self) -> &'static str {
        match self {
            Known::RustAnalyzer => "rust-analyzer",
            Known::Ty => "ty",
            Known::Gopls => "gopls",
        }
    }

    /// The language, as it is written.
    pub fn title(self) -> &'static str {
        match self {
            Known::RustAnalyzer => "Rust",
            Known::Ty => "Python",
            Known::Gopls => "Go",
        }
    }

    /// (Language, file extensions, arguments, the files of a project)
    fn terms(self) -> (&'static str, &'static [&'static str], &'static [&'static str], &'static [&'static str]) {
        match self {
            Known::RustAnalyzer => ("rust", &["rs"], &[], &["Cargo.toml", "rust-project.json"]),
            Known::Ty => ("python", &["py", "pyi"], &["server"], &["pyproject.toml", "ty.toml", "setup.py", "setup.cfg", "requirements.txt"]),
            // It finds the modules of a repository itself.
            Known::Gopls => ("go", &["go"], &[], &[]),
        }
    }

    /// The server, run as `command`; what it keeps goes into `cache`.
    pub fn server(self, command: &Path, cache: &Path) -> Server {
        let (language, extensions, args, project_files) = self.terms();
        let owned = |s: &[&str]| s.iter().map(|s| (*s).to_owned()).collect();
        Server {
            language: language.into(),
            extensions: owned(extensions),
            command: command.display().to_string(),
            args: owned(args),
            settings: self.settings(cache),
            project_files: owned(project_files),
        }
    }

    /// A file of the language, for its icon.
    pub fn file(self) -> &'static str {
        match self {
            Known::RustAnalyzer => "a.rs",
            Known::Ty => "a.py",
            Known::Gopls => "a.go",
        }
    }

    /// As [`Server::language`] names it.
    pub fn language(self) -> &'static str {
        self.terms().0
    }

    pub fn of(path: &str) -> Option<Known> {
        Known::ALL.into_iter().find(|k| k.terms().1.iter().any(|e| e.eq_ignore_ascii_case(crate::extension(path))))
    }

    /// The user's own ones, with their versions, the one used first: where a program is there twice,
    /// under another name (a link), once.
    pub fn own(self) -> Vec<(PathBuf, String)> {
        let mut seen = std::collections::HashSet::new();
        let once = crate::executables(self.name()).filter(|p| seen.insert(p.canonicalize().ok()));
        // A rustup proxy is there without the component it runs: only an answer counts.
        once.filter_map(|p| self.version(&p).map(|v| (p, v))).collect()
    }

    /// The one installed by the app into `dir`, and its version.
    pub fn installed(self, dir: &Path) -> Option<(PathBuf, String)> {
        std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
            let folder = entry.file_name().into_string().ok()?;
            let version = folder.strip_prefix(self.name())?.strip_prefix('-')?;
            let program = entry.path().join(self.name());
            program.is_file().then(|| (program, version.to_owned()))
        })
    }

    /// The version `program` says it is, if it runs.
    pub fn version(self, program: &Path) -> Option<String> {
        use std::os::unix::process::CommandExt;
        use std::time::{Duration, Instant};

        let ask = if self == Known::Gopls { "version" } else { "--version" };
        let path = std::env::join_paths(crate::lsp::executable_dirs()).ok()?;
        let mut child = Command::new(program).arg(ask).current_dir("/").env("PATH", path).process_group(0)
            .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut stdout = child.stdout.take()?.take(65536);
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = send.send(stdout.read_to_end(&mut text).map(|_| text));
        });
        // A helper can keep stdout open. Keep the leader until the pipe closes.
        if let Ok(Ok(text)) = receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                    Ok(Some(status)) => return status.success().then(|| version_in(&String::from_utf8_lossy(&text))),
                    Err(_) => break,
                }
            }
        }
        crate::worker::kill_group(child.id());
        let _ = child.wait();
        None
    }

    fn download(self) -> Option<Download> {
        let arm = cfg!(target_arch = "aarch64");
        Some(match (self, arm) {
            (Known::RustAnalyzer, true) => Download {
                version: "2026-12-14",
                url: "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-14/rust-analyzer-aarch64-apple-darwin.gz",
                sha256: "ee92f8dc78d46b0e8929d18da8184f40f6e839c009a7bc1b64a3d4ad00ee9e4f",
                size: 15,
            },
            (Known::RustAnalyzer, false) => Download {
                version: "2026-12-14",
                url: "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-14/rust-analyzer-x86_64-apple-darwin.gz",
                sha256: "558f50537c3852ca9f911c08fbc9252def05aedfa45f9c0ad641e93b4eab04db",
                size: 15,
            },
            (Known::Ty, true) => Download {
                version: "1.5.0",
                url: "https://github.com/astral-sh/ty/releases/download/1.5.0/ty-aarch64-apple-darwin.tar.gz",
                sha256: "96d7d389ffea673a1e5e2c4123a47eb59ea5726af0ffa120f9f7e3925afc2d0b",
                size: 15,
            },
            (Known::Ty, false) => Download {
                version: "1.5.0",
                url: "https://github.com/astral-sh/ty/releases/download/1.5.0/ty-x86_64-apple-darwin.tar.gz",
                sha256: "64919a4531c11e0af258d966fd0f87cb8e9db60d708885be50be695f2dce80ca",
                size: 15,
            },
            // Only published as source, which Go builds.
            (Known::Gopls, _) => return None,
        })
    }

    /// The version that [`Known::install`] gets, if that doesn't depend on what is installed here.
    pub fn offers(self) -> Option<&'static str> {
        self.download().map(|d| d.version)
    }

    /// The version that [`Known::install`] would get now. Blocking.
    pub fn newest(self) -> Option<&'static str> {
        self.offers().or_else(|| gopls_for(&crate::executable("go")?).ok())
    }

    /// Megabytes to download; `None` for one that is built here.
    pub fn download_size(self) -> Option<u32> {
        self.download().map(|d| d.size)
    }

    /// Gets the server into `dir`, whole or not at all. Blocking.
    pub fn install(self, dir: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        // Moved to its place when it is complete.
        let work = tempfile::Builder::new().prefix(".installing-").tempdir_in(dir)?;
        let (made, version) = match self.download() {
            Some(download) => {
                let archive = work.path().join("download");
                fetch(&download, &archive)?;
                (unpack(&archive, work.path(), self.name())?, download.version)
            }
            None => build_gopls(work.path())?,
        };
        ensure!(self.version(&made).is_some(), "{} {version} doesn't run on this Mac", self.name());
        let out = work.path().join("out");
        std::fs::create_dir(&out)?;
        std::fs::rename(made, out.join(self.name()))?;
        self.uninstall(dir)?;
        let home = dir.join(format!("{}-{version}", self.name()));
        std::fs::rename(out, &home)?;
        Ok(home.join(self.name()))
    }

    /// Removes the one installed by the app.
    pub fn uninstall(self, dir: &Path) -> Result<()> {
        while let Some((program, _)) = self.installed(dir) {
            std::fs::remove_dir_all(program.parent().expect("in a folder of its own"))?;
        }
        Ok(())
    }

    /// What the server is told at the start, and when it asks for its settings: to write nothing
    /// into the repository (`cache` is for that), and to leave out what isn't shown.
    fn settings(self, cache: &Path) -> Value {
        match self {
            Known::RustAnalyzer => json!({
                "cargo": {"targetDir": cache.join("rust-analyzer")},
                "checkOnSave": false,
                "cachePriming": {"enable": false},
                "diagnostics": {"enable": false},
                "lru": {"capacity": 64},
            }),
            Known::Ty => json!({"diagnosticMode": "off"}),
            Known::Gopls => Value::Null,
        }
    }
}

/// A server for another language, for the user to add: one that finds all there is to find with
/// nothing to set up, and writes nothing into the repository.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub name: &'static str,
    /// The language, as it is written.
    pub title: &'static str,
    language: &'static str,
    extensions: &'static [&'static str],
    project_files: &'static [&'static str],
}

pub const OFFERS: [Offer; 2] = [
    Offer { name: "sourcekit-lsp", title: "Swift", language: "swift", extensions: &["swift"], project_files: &["Package.swift", "buildServer.json"] },
    Offer { name: "lua-language-server", title: "Lua", language: "lua", extensions: &["lua"], project_files: &[".luarc.json", ".luarc.jsonc"] },
];

impl Offer {
    /// The server; what it keeps goes into `cache`.
    pub fn server(&self, cache: &Path) -> Server {
        let owned = |s: &[&str]| s.iter().map(|s| (*s).to_owned()).collect();
        let args = match self.name {
            "sourcekit-lsp" => vec!["--scratch-path".to_owned(), cache.join(self.name).join("{project}").display().to_string()],
            _ => Vec::new(),
        };
        // It leaves out files over these limits, which are low else, without saying so.
        let settings = match self.name {
            "lua-language-server" => json!({"workspace": {"maxPreload": 1_000_000, "preloadFileSize": 100_000}}),
            _ => Value::Null,
        };
        Server { language: self.language.into(), extensions: owned(self.extensions), command: self.name.into(), args, settings, project_files: owned(self.project_files) }
    }
}

/// `1.5.0` of `ty 1.5.0 (3f1c2b 2026-12-01)`; gopls says `golang.org/x/tools/gopls v0.14.2`.
fn version_in(said: &str) -> String {
    let word = said.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or_default();
    word.strip_prefix('v').unwrap_or(word).to_owned()
}

/// Downloads with the system's curl, so the app needs no HTTP or TLS of its own.
fn fetch(download: &Download, to: &Path) -> Result<()> {
    let out = Command::new("/usr/bin/curl")
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20", "--speed-time", "30", "--speed-limit", "1000", "--max-filesize", "200000000", "--output"])
        .arg(to)
        .arg(download.url)
        .stdin(Stdio::null())
        .output()
        .context("Can't run curl")?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        bail!("Download failed: {}", why.trim().trim_start_matches("curl: "));
    }
    verify(to, download.sha256)
}

fn verify(file: &Path, sha256: &str) -> Result<()> {
    let mut hash = Sha256::new();
    let mut file = std::fs::File::open(file)?;
    let mut bytes = vec![0; 1 << 16];
    loop {
        match file.read(&mut bytes)? {
            0 => break,
            n => hash.update(&bytes[..n]),
        }
    }
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(found == sha256, "The download isn't the published file");
    Ok(())
}

/// The program `name` from a verified `.gz` or `.tar.gz`.
fn unpack(archive: &Path, work: &Path, name: &str) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let mut plain = work.join(name);
    let mut from = flate2::read::GzDecoder::new(std::fs::File::open(archive)?);
    std::io::copy(&mut from, &mut std::fs::File::create(&plain)?)?;
    let mut magic = [0; 262];
    let is_tar = std::fs::File::open(&plain)?.read_exact(&mut magic).is_ok() && &magic[257..] == b"ustar";
    if is_tar {
        let dir = work.join("unpacked");
        std::fs::create_dir(&dir)?;
        let out = Command::new("/usr/bin/tar").arg("-xf").arg(&plain).arg("-C").arg(&dir).output().context("Can't run tar")?;
        ensure!(out.status.success(), "The download can't be unpacked");
        let inside = std::fs::read_dir(&dir)?.flatten().map(|e| e.path().join(name));
        plain = [dir.join(name)].into_iter().chain(inside).find(|p| p.is_file()).with_context(|| format!("No {name} in the download"))?;
    }
    std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o755))?;
    Ok(plain)
}

/// Versions of gopls, and the Go each needs (1.x). Go checks them against its public log.
const GOPLS: [(&str, u32); 6] = [("v0.25.0", 27), ("v0.23.0", 26), ("v0.21.1", 25), ("v0.20.0", 24), ("v0.18.1", 23), ("v0.16.2", 19)];

/// The user's `go`, which doesn't get itself a newer toolchain.
fn go(go: &Path, args: &[&str], work: &Path) -> Result<std::process::Output> {
    Command::new(go)
        .args(args)
        .current_dir(work)
        .env("GOTOOLCHAIN", "local")
        .env("GOBIN", work)
        .env("GOFLAGS", "")
        .env_remove("GOOS")
        .env_remove("GOARCH")
        .stdin(Stdio::null())
        .output()
        .context("Can't run Go")
}

/// The newest gopls that `program`, a Go, can build.
fn gopls_for(program: &Path) -> Result<&'static str> {
    let found = String::from_utf8_lossy(&go(program, &["env", "GOVERSION"], Path::new("/"))?.stdout).trim().to_owned();
    let minor = found.strip_prefix("go1.").and_then(|v| v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(0);
    GOPLS.into_iter().find(|&(_, needs)| minor >= needs).map(|(version, _)| version).with_context(|| format!("Needs Go 1.19, found {found}"))
}

/// Builds gopls with the user's Go.
fn build_gopls(work: &Path) -> Result<(PathBuf, &'static str)> {
    let program = crate::executable("go").context("Needs Go")?;
    let version = gopls_for(&program)?;
    let run = |args: &[&str]| go(&program, args, work);
    let package = format!("golang.org/x/tools/gopls@{version}");
    let build = |flags: &[&str]| {
        let out = run(&[&["install"], flags, &[package.as_str()]].concat())?;
        let why = String::from_utf8_lossy(&out.stderr);
        ensure!(out.status.success(), "Go can't build gopls: {}", why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("no reason given").trim());
        Ok(())
    };
    let made = work.join("gopls");
    build(&[])?;
    // What older versions of Go link themselves doesn't start on newer versions of macOS. Linked by
    // the system it does, without symbols: Go breaks the signature when it moves those.
    if Known::Gopls.version(&made).is_none() {
        build(&["-ldflags=-linkmode=external -s -w"])?;
    }
    Ok((made, version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_published_file_is_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("download");
        std::fs::write(&file, b"abc").unwrap();
        verify(&file, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").unwrap();
        std::fs::write(&file, b"abd").unwrap();
        assert!(verify(&file, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").is_err());
    }

    #[test]
    fn programs_come_out_of_both_kinds_of_archives() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let program = "#!/bin/sh\necho it runs\n".repeat(50);
        std::fs::create_dir_all(at("tool-arm64")).unwrap();
        std::fs::write(at("tool-arm64/tool"), &program).unwrap();
        let tar = Command::new("/usr/bin/tar").args(["--format", "ustar", "-czf"]).arg(at("a.tar.gz")).arg("-C").arg(dir.path()).arg("tool-arm64").status().unwrap();
        assert!(tar.success());
        let gz = Command::new("/usr/bin/gzip").arg("-k").arg(at("tool-arm64/tool")).status().unwrap();
        assert!(gz.success());
        for (n, archive) in ["a.tar.gz", "tool-arm64/tool.gz"].into_iter().enumerate() {
            let work = at(&format!("work{n}"));
            std::fs::create_dir(&work).unwrap();
            let found = unpack(&at(archive), &work, "tool").unwrap();
            assert_eq!(std::fs::read_to_string(&found).unwrap(), program, "{archive}");
            assert_eq!(found.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        }
        let work = at("work-other");
        std::fs::create_dir(&work).unwrap();
        assert!(unpack(&at("a.tar.gz"), &work, "other").is_err());
    }

    /// Gets every server into `DV_SERVERS`.
    #[test]
    #[ignore = "downloads"]
    fn real_install() {
        let dir = PathBuf::from(std::env::var_os("DV_SERVERS").expect("DV_SERVERS"));
        std::thread::scope(|s| {
            for known in Known::ALL {
                let dir = &dir;
                s.spawn(move || {
                    let start = std::time::Instant::now();
                    let place = known.install(dir).unwrap_or_else(|e| panic!("{}: {e:#}", known.name()));
                    assert_eq!(known.installed(dir).map(|(program, _)| program).as_ref(), Some(&place));
                    let version = known.installed(dir).unwrap().1;
                    assert_eq!(known.newest(), Some(version.as_str()), "nothing to update");
                    println!("{} {} MB in {:?}", place.display(), place.metadata().unwrap().len() / 1_000_000, start.elapsed());
                });
            }
        });
        assert!(Known::Ty.installed(&dir).is_some_and(|(_, version)| version == "1.5.0"));
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 3, "nothing else is left there: {left:?}");
    }

    #[test]
    fn versions_are_read_from_what_servers_say() {
        assert_eq!(version_in("ty 1.5.0 (3f1c2b 2026-12-01)\n"), "1.5.0");
        assert_eq!(version_in("rust-analyzer 0.3.2719-standalone (abc 2026-12-13)\n"), "0.3.2719-standalone");
        assert_eq!(version_in("golang.org/x/tools/gopls v0.14.2\n    golang.org/x/tools/gopls@v0.14.2 h1:x=\n"), "0.14.2");
        assert_eq!(version_in(""), "");
    }

    #[test]
    fn the_server_of_a_file_is_known_by_its_extension() {
        assert_eq!(Known::of("src/main.rs"), Some(Known::RustAnalyzer));
        assert_eq!(Known::of("a/b.pyi"), Some(Known::Ty));
        assert_eq!(Known::of("main.go"), Some(Known::Gopls));
        assert_eq!(Known::of("a.ts"), None);
        for k in Known::ALL {
            k.server(Path::new("/usr/bin/true"), Path::new("/tmp")).validate().unwrap();
        }
    }
}

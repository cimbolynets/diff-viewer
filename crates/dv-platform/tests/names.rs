//! The code of the app never names a system, except in the places for it.

use std::path::{Path, PathBuf};

/// Where the systems are told apart.
const PLACES: [&str; 3] = ["dv-platform/", "dv-app/src/system/", "dv-navigation/src/typescript/"];
const NAMES: [&str; 6] = ["target_os", "target_family", "cfg(unix)", "cfg(windows)", "std::os::", "libc::"];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn only_the_places_for_it_tell_systems_apart() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut all = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        sources(&entry.unwrap().path().join("src"), &mut all);
    }
    assert!(all.len() > 100, "the sources weren't found");
    let mut named = Vec::new();
    for path in all {
        let name = path.strip_prefix(crates).unwrap().to_str().unwrap().replace('\\', "/");
        // Tests may do as they like.
        if PLACES.iter().any(|p| name.starts_with(p)) || name.contains("/e2e") || name.ends_with("/tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let code = text.lines().take_while(|l| *l != "mod tests {");
        for (i, line) in code.enumerate() {
            if NAMES.iter().any(|n| line.contains(n)) {
                named.push(format!("{name}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(named.is_empty(), "belongs behind an interface of dv-platform or of the app's `system`:\n{}", named.join("\n"));
}

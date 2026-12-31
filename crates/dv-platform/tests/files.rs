//! What [`dv_platform::Files`] promises, on the system the tests run on.

use dv_platform::files;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

struct Dir {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn dir() -> Dir {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().canonicalize().unwrap();
    Dir { _dir: d, path }
}

fn read(file: std::io::Result<fs::File>) -> String {
    let mut text = String::new();
    file.unwrap().read_to_string(&mut text).unwrap();
    text
}

#[cfg(unix)]
fn link(to: &str, at: &Path) {
    std::os::unix::fs::symlink(to, at).unwrap();
}

#[cfg(windows)]
fn link(to: &str, at: &Path) {
    if at.parent().unwrap().join(to).is_dir() {
        std::os::windows::fs::symlink_dir(to, at).unwrap();
    } else {
        std::os::windows::fs::symlink_file(to, at).unwrap();
    }
}

#[test]
fn no_link_is_followed_anywhere_in_a_path() {
    let d = dir();
    fs::create_dir(d.path.join("real")).unwrap();
    fs::write(d.path.join("real/f"), "text").unwrap();
    link("real", &d.path.join("folder"));
    link("f", &d.path.join("real/link"));
    let folder = files().open_folder(&d.path).unwrap();
    let whole = |p: &str| files().open(&d.path.join(p));
    let beneath = |p: &str| files().open_beneath(&folder, Path::new(p));
    for open in [&whole as &dyn Fn(&str) -> _, &beneath] {
        assert_eq!(read(open("real/f")), "text");
        for path in ["folder/f", "real/link", "real/none"] {
            assert!(open(path).is_err(), "{path}");
        }
    }
    assert!(files().open_folder(&d.path.join("folder")).is_err(), "a link to a folder isn't one");
}

/// As the folders that all the homes of a computer are in can be.
#[cfg(unix)]
#[test]
fn a_folder_that_is_not_to_be_listed_is_gone_through() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir();
    let closed = d.path.join("closed");
    fs::create_dir_all(closed.join("own")).unwrap();
    fs::write(closed.join("own/f"), "text").unwrap();
    let let_in = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    let_in(0o311);
    let whole = files().open(&closed.join("own/f"));
    let beneath = files().open_folder(&d.path).and_then(|folder| files().open_beneath(&folder, Path::new("closed/own/f")));
    let_in(0o755);
    assert_eq!((read(whole), read(beneath)), ("text".into(), "text".into()));
}

#[cfg(unix)]
#[test]
fn a_pipe_without_a_writer_is_not_waited_for() {
    let d = dir();
    let pipe = d.path.join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    // It opens, or fails, at once.
    let _ = files().open(&pipe);
    let _ = files().open_beneath(&files().open_folder(&d.path).unwrap(), Path::new("pipe"));
}

#[test]
fn a_file_is_known_by_its_id_whatever_its_path() {
    let d = dir();
    let at = |name: &str| d.path.join(name);
    fs::write(at("a"), "same").unwrap();
    fs::write(at("b"), "same").unwrap();
    link("a", &at("link"));
    let a = files().id(&at("a")).unwrap();
    assert_ne!(Some(a), files().id(&at("b")));
    assert_eq!(Some(a), files().id(&at("link")));
    assert_ne!(Some(a), files().link_id(&at("link")));
    fs::rename(at("a"), at("moved")).unwrap();
    assert_eq!(files().id(&at("moved")), Some(a));
    assert_eq!(files().id(&at("a")), None);
}

#[test]
fn a_folder_moved_nearby_is_found_by_its_number() {
    let d = dir();
    let at = |name: &str| d.path.join(name);
    fs::create_dir(at("before")).unwrap();
    let id = files().id(&at("before")).unwrap();
    fs::rename(at("before"), at("after")).unwrap();
    let found = files().by_number(&at("before"), id.number).unwrap();
    assert_eq!(files().id(&found), Some(id));
    fs::remove_dir(at("after")).unwrap();
    // Its number can be another file's by now, but none here.
    assert!(files().by_number(&at("before"), id.number).is_none_or(|p| !p.starts_with(&d.path)));
}

#[test]
fn facts_change_with_the_file() {
    let d = dir();
    let file = d.path.join("f");
    let facts = || files().facts(&file.metadata().unwrap());
    fs::write(&file, "one").unwrap();
    let before = facts();
    assert_eq!(before, facts());
    let seconds = file.metadata().unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap();
    assert_eq!(before.modified, (seconds.as_secs() as i64, i64::from(seconds.subsec_nanos())));
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&file, "two").unwrap();
    assert_ne!(before, facts());
}

#[test]
fn programs_are_what_can_be_run() {
    let d = dir();
    let name = if cfg!(windows) { "tool.exe" } else { "tool" };
    assert_eq!(files().program(&d.path, "tool"), None);
    fs::write(d.path.join(name), "").unwrap();
    if cfg!(unix) {
        assert_eq!(files().program(&d.path, "tool"), None, "not one to run");
        assert!(!files().owner_can_run(&d.path.join(name).metadata().unwrap()));
    }
    files().make_runnable(&d.path.join(name)).unwrap();
    assert_eq!(files().program(&d.path, "tool"), Some(d.path.join(name)));
    fs::create_dir(d.path.join("folder")).unwrap();
    assert_eq!(files().program(&d.path, "folder"), None);
}

#[test]
fn a_private_folder_is_made_once() {
    let d = dir();
    let folder = d.path.join("own");
    files().create_private_folder(&folder).unwrap();
    assert!(files().create_private_folder(&folder).is_err(), "not one that someone else made");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::MetadataExt::mode(&folder.metadata().unwrap()) & 0o777, 0o700);
}

#[test]
fn private_folders_are_made_as_far_as_they_are_not_there() {
    let d = dir();
    let folder = d.path.join("a/b");
    for _ in 0..2 {
        files().create_private_folders(&folder).unwrap();
    }
    assert!(folder.is_dir());
    #[cfg(unix)]
    for made in ["a", "a/b"] {
        assert_eq!(std::os::unix::fs::MetadataExt::mode(&d.path.join(made).metadata().unwrap()) & 0o777, 0o700, "{made}");
    }
}

#[test]
fn text_in_bytes_stays_as_it_is() {
    for text in ["src/main.rs", "päť/файл.txt", ""] {
        assert_eq!(files().os_string(text.as_bytes()), *text);
    }
    #[cfg(unix)]
    assert_eq!(files().os_string(b"\xff.txt").as_encoded_bytes(), b"\xff.txt");
}

#[test]
fn of_what_is_on_this_computer_all_changes_are_told() {
    let d = dir();
    fs::write(d.path.join("f"), "").unwrap();
    for path in [d.path.clone(), d.path.join("f"), d.path.join("none")] {
        assert!(files().tells_of_all_changes(&path), "{path:?}");
    }
}

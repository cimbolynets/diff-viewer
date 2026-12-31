//! The language servers on this machine: the user's own, and those the app installed.

use crate::persist;
use crate::settings::{settings, update};
use dv_navigation::Server;
use dv_navigation::servers::Known;
use gpui::{App, Global, SharedString};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub program: PathBuf,
    pub version: String,
    /// How large it is, if the app installed it.
    pub ours: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Being looked for.
    Unknown,
    Missing,
    Installing,
    /// Why it couldn't be installed.
    Failed(SharedString),
    Ready(Found),
}

/// A server the app knows, on this machine.
#[derive(Clone, Default)]
struct Here {
    /// It was looked for.
    looked: bool,
    /// Those that are there: the app's first, then the user's, the one used first.
    programs: Vec<Found>,
    /// The version that would be installed now.
    newest: Option<&'static str>,
    installing: bool,
    removing: bool,
    /// A program is asked whether it is this server.
    asking: bool,
    /// Why it couldn't be installed, or removed.
    failed: Option<SharedString>,
}

#[derive(Default)]
pub struct Servers(HashMap<Known, Here>);

impl Global for Servers {}

fn here(known: Known, cx: &App) -> Option<&Here> {
    cx.try_global::<Servers>()?.0.get(&known)
}

/// Of the one that is run: the one the user chose, if it is there, else the first. One that is there
/// is run while another is installed, and when that fails.
pub fn state(known: Known, cx: &App) -> State {
    let Some(here) = here(known, cx) else { return State::Unknown };
    if let Some(first) = here.programs.first() {
        let chosen = chosen(known, cx);
        return State::Ready(here.programs.iter().find(|f| Some(&f.program) == chosen.as_ref()).unwrap_or(first).clone());
    }
    match &here.failed {
        _ if here.installing => State::Installing,
        Some(e) => State::Failed(e.clone()),
        None if here.looked => State::Missing,
        None => State::Unknown,
    }
}

pub fn installing(known: Known, cx: &App) -> bool {
    here(known, cx).is_some_and(|h| h.installing)
}

pub fn removing(known: Known, cx: &App) -> bool {
    here(known, cx).is_some_and(|h| h.removing)
}

/// Whether a program that was chosen is being asked what it is.
pub fn asking(known: Known, cx: &App) -> bool {
    here(known, cx).is_some_and(|h| h.asking)
}

/// Why it couldn't be installed, or removed.
pub fn failure(known: Known, cx: &App) -> Option<SharedString> {
    here(known, cx)?.failed.clone().filter(|_| !installing(known, cx))
}

/// All there are to choose from.
pub fn programs(known: Known, cx: &App) -> Vec<Found> {
    here(known, cx).map(|h| h.programs.clone()).unwrap_or_default()
}

/// The version to update to, when the one that is run is the app's and isn't that.
pub fn update_for(known: Known, cx: &App) -> Option<&'static str> {
    let State::Ready(Found { version, ours: Some(_), .. }) = state(known, cx) else { return None };
    here(known, cx)?.newest.filter(|n| *n != version)
}

/// The version that would be installed, as far as it is known.
pub fn newest(known: Known, cx: &App) -> Option<&'static str> {
    here(known, cx).and_then(|h| h.newest).or_else(|| known.offers())
}

/// Changes what is known of a server, and shows it.
fn change(known: Known, cx: &mut App, f: impl FnOnce(&mut Here)) {
    f(cx.default_global::<Servers>().0.entry(known).or_default());
    cx.refresh_windows();
}

/// Makes `state` that of a server, for tests: they have none.
#[cfg(test)]
pub fn set(known: Known, state: State, cx: &mut App) {
    change(known, cx, |here| {
        *here = Here { looked: state != State::Unknown, ..Here::default() };
        match state {
            State::Unknown | State::Missing => {}
            State::Installing => here.installing = true,
            State::Failed(e) => here.failed = Some(e),
            State::Ready(found) => here.programs.push(found),
        }
    });
}

fn dir() -> PathBuf {
    persist::dir().join("servers")
}

/// Where servers keep what they build.
pub fn cache() -> PathBuf {
    persist::caches().join("servers")
}

/// Where the server that `program` is keeps it.
pub fn cache_of(program: &str) -> Option<PathBuf> {
    let name = Path::new(program).file_name()?;
    Some(cache().join(name))
}

/// The bytes that `dir` and all in it take on the disk. Blocking.
pub fn size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let of = |e: std::fs::DirEntry| e.metadata().map_or(0, |m| if m.is_dir() { size(&e.path()) } else { dv_platform::files().room(&m) });
    entries.flatten().map(of).sum()
}

/// `558 MB`, `1.2 GB`.
pub fn says_size(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        mb if mb >= 999.5 => format!("{:.1} GB", mb / 1e3),
        mb => format!("{} MB", mb.round().max(1.)),
    }
}

/// Which are there, `chosen` by the user among them if it is one.
fn find(known: Known, dir: &Path, chosen: Option<PathBuf>) -> Here {
    let ours = known.installed(dir).and_then(|(program, version)| {
        let size = program.metadata().ok()?.len();
        Some(Found { program, version, ours: Some(size) })
    });
    let own = known.own().into_iter().map(|(program, version)| Found { program, version, ours: None });
    let mut programs: Vec<Found> = ours.into_iter().chain(own).collect();
    if let Some(program) = chosen.filter(|p| programs.iter().all(|f| f.program != *p))
        && let Some(version) = known.version(&program)
    {
        programs.push(Found { program, version, ours: None });
    }
    Here { looked: true, programs, newest: known.newest(), ..Here::default() }
}

/// Looks for the servers, the first time one is needed.
pub fn look(cx: &mut App) {
    if !cx.has_global::<Servers>() {
        look_again(cx);
    }
}

/// Looks for them, as the user may have installed one since.
pub fn look_again(cx: &mut App) {
    cx.default_global::<Servers>();
    for known in Known::ALL {
        if installing(known, cx) || removing(known, cx) {
            continue;
        }
        let (dir, chosen) = (dir(), chosen(known, cx));
        let found = cx.background_executor().spawn(async move { find(known, &dir, chosen) });
        cx.spawn(async move |cx| {
            let found = found.await;
            crate::pause("servers").await;
            cx.update(|cx| {
                // One installed meanwhile is known better; one that couldn't be still says why.
                if !installing(known, cx) && !removing(known, cx) {
                    let failed = failure(known, cx).filter(|_| found.programs.is_empty());
                    change(known, cx, |here| *here = Here { failed, asking: here.asking, ..found });
                }
            });
        })
        .detach();
    }
}

fn chosen(known: Known, cx: &App) -> Option<PathBuf> {
    settings(cx).navigation.tuned(known.language()).program
}

/// Installs the app's, which is run then. One that is there already is replaced once this one is.
pub fn install(known: Known, cx: &mut App) {
    if installing(known, cx) {
        return;
    }
    change(known, cx, |here| (here.installing, here.failed) = (true, None));
    let dir = dir();
    let installed = cx.background_executor().spawn(async move { known.install(&dir).map(|_| find(known, &dir, None)) });
    cx.spawn(async move |cx| {
        let installed = installed.await;
        cx.update(|cx| match installed {
            Ok(found) => {
                // The one it replaces may still run.
                let stop = dv_navigation::cancel_one(Some(known.language()));
                cx.background_executor().spawn(async move { stop() }).detach();
                update(cx, |s| s.navigation.tune(known.language(), |t| t.program = None));
                change(known, cx, |here| *here = found);
            }
            Err(e) => change(known, cx, |here| (here.installing, here.failed) = (false, Some(format!("{e:#}").into()))),
        });
    })
    .detach();
}

/// Removes the one the app installed, and what it built; the user's own one is used then, if there
/// is one.
pub fn uninstall(known: Known, cx: &mut App) {
    let (dir, cache, chosen) = (dir(), cache().join(known.name()), chosen(known, cx));
    change(known, cx, |here| *here = Here { removing: true, ..Here::default() });
    let stop = dv_navigation::cancel_one(Some(known.language()));
    let left = cx.background_executor().spawn(async move {
        stop();
        let failed = known.uninstall(&dir).err().map(|e| format!("{e:#}").into());
        if failed.is_none() {
            let _ = std::fs::remove_dir_all(cache);
        }
        Here { failed, ..find(known, &dir, chosen) }
    });
    cx.spawn(async move |cx| {
        let left = left.await;
        crate::pause("uninstall").await;
        cx.update(|cx| change(known, cx, |here| *here = left));
    })
    .detach();
}

/// Runs `program` from now on, one of the user's; says why if it isn't `known`.
pub fn choose(known: Known, program: PathBuf, cx: &mut App) -> gpui::Task<Result<(), SharedString>> {
    change(known, cx, |here| here.asking = true);
    let asked = program.clone();
    let version = cx.background_executor().spawn(async move { known.version(&asked) });
    cx.spawn(async move |cx| {
        let version = version.await;
        crate::pause("choose").await;
        cx.update(|cx| change(known, cx, |here| here.asking = false));
        let Some(version) = version else {
            return Err(format!("{} doesn't run as {}", program.file_name().unwrap_or_default().display(), known.name()).into());
        };
        cx.update(|cx| {
            change(known, cx, |here| {
                if here.programs.iter().all(|f| f.program != program) {
                    here.programs.push(Found { program: program.clone(), version, ours: None });
                }
            });
            update(cx, |s| s.navigation.tune(known.language(), |t| t.program = Some(program)));
        });
        Ok(())
    })
}

/// How `known` is run, if it is there.
pub fn server(known: Known, cx: &App) -> Option<Server> {
    match state(known, cx) {
        State::Ready(found) => {
            let tuned = settings(cx).navigation.tuned(known.language());
            Some(known.server(&found.program, &cache()).with(&tuned.args, &tuned.settings))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn one_that_is_there_is_run_while_another_is_installed(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let found = Found { program: "/bin/ty".into(), version: "1".into(), ours: Some(1) };
            let of = |cx: &App| (state(Known::Ty, cx), installing(Known::Ty, cx), failure(Known::Ty, cx));
            set(Known::Ty, State::Ready(found.clone()), cx);
            change(Known::Ty, cx, |here| here.installing = true);
            assert_eq!(of(cx), (State::Ready(found.clone()), true, None));
            change(Known::Ty, cx, |here| (here.installing, here.failed) = (false, Some("No connection".into())));
            assert_eq!(of(cx), (State::Ready(found), false, Some("No connection".into())));
            change(Known::Ty, cx, |here| here.programs.clear());
            assert_eq!(of(cx).0, State::Failed("No connection".into()));
        });
    }

    #[test]
    fn sizes_are_those_of_all_in_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("in")).unwrap();
        std::fs::write(dir.path().join("in/a"), vec![1; 600_000]).unwrap();
        std::fs::write(dir.path().join("b"), vec![1; 600_000]).unwrap();
        assert!((1_200_000..1_300_000).contains(&size(dir.path())));
        assert_eq!(size(&dir.path().join("nothing")), 0);
        assert_eq!([1, 557_900_000, 1_240_000_000].map(says_size), ["1 MB", "558 MB", "1.2 GB"]);
    }
}

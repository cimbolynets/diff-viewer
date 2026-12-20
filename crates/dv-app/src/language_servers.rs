//! The language servers on this machine: the user's own, and those the app installed.

use crate::persist;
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

#[derive(Default)]
pub struct Servers(HashMap<Known, State>);

impl Global for Servers {}

pub fn state(known: Known, cx: &App) -> State {
    cx.try_global::<Servers>().and_then(|s| s.0.get(&known)).cloned().unwrap_or(State::Unknown)
}

pub fn set(known: Known, state: State, cx: &mut App) {
    let servers = &mut cx.default_global::<Servers>().0;
    if servers.insert(known, state.clone()) != Some(state) {
        cx.refresh_windows();
    }
}

fn dir() -> PathBuf {
    persist::dir().join("servers")
}

/// Where servers keep what they build.
pub fn cache() -> PathBuf {
    persist::caches().join("servers")
}

fn find(known: Known, dir: &Path) -> State {
    let ours = known.installed(dir).and_then(|(program, version)| {
        let size = program.metadata().ok()?.len();
        Some(Found { program, version, ours: Some(size) })
    });
    let own = || {
        let program = dv_navigation::executable(known.name())?;
        let version = known.version(&program)?;
        Some(Found { program, version, ours: None })
    };
    ours.or_else(own).map_or(State::Missing, State::Ready)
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
        if state(known, cx) != State::Installing {
            let dir = dir();
            let found = cx.background_executor().spawn(async move { find(known, &dir) });
            cx.spawn(async move |cx| {
                let found = found.await;
                cx.update(|cx| {
                    // One that couldn't be installed still says why.
                    let failed = matches!(state(known, cx), State::Failed(_)) && found == State::Missing;
                    if !failed && state(known, cx) != State::Installing {
                        set(known, found, cx);
                    }
                });
            })
            .detach();
        }
    }
}

pub fn install(known: Known, cx: &mut App) {
    if state(known, cx) == State::Installing {
        return;
    }
    set(known, State::Installing, cx);
    let dir = dir();
    let installed = cx.background_executor().spawn(async move {
        match known.install(&dir) {
            Ok(_) => find(known, &dir),
            Err(e) => State::Failed(format!("{e:#}").into()),
        }
    });
    cx.spawn(async move |cx| {
        let state = installed.await;
        cx.update(|cx| set(known, state, cx));
    })
    .detach();
}

/// Removes the one the app installed; the user's own one is used then, if there is one.
pub fn uninstall(known: Known, cx: &mut App) {
    let (dir, cache) = (dir(), cache().join(known.name()));
    set(known, State::Unknown, cx);
    let stop = dv_navigation::cancel();
    let left = cx.background_executor().spawn(async move {
        stop();
        match known.uninstall(&dir) {
            Ok(()) => {
                let _ = std::fs::remove_dir_all(cache);
                find(known, &dir)
            }
            Err(e) => State::Failed(format!("{e:#}").into()),
        }
    });
    cx.spawn(async move |cx| {
        let state = left.await;
        cx.update(|cx| set(known, state, cx));
    })
    .detach();
}

/// How `known` is run, if it is there.
pub fn server(known: Known, cx: &App) -> Option<Server> {
    match state(known, cx) {
        State::Ready(found) => Some(known.server(&found.program, &cache())),
        _ => None,
    }
}

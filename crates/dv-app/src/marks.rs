//! The files marked viewed and the answers seen ([`dv_core::marks`]) of each repository the app
//! shows: read once for all its tabs, which follow them ([`gpui::App::observe_global`]), and
//! written back in turn with the texts of comments ([`crate::drafts::write_in_turn`]).

use dv_core::Repo;
use dv_core::comments::Store;
use dv_core::marks::{SEEN_FILE, Seen, VIEWED_FILE, Viewed};
use gpui::{App, BorrowAppContext, Global};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The marks of a comparison nothing was marked in for this long go.
const KEPT_FOR: i64 = 60 * 24 * 60 * 60;

/// What is kept of a repository's review.
#[derive(Default)]
pub struct Kept {
    pub viewed: Viewed,
    pub seen: Seen,
    /// Read: until then it is empty. Without a store (it couldn't be read) nothing is written.
    pub read: bool,
    store: Option<Arc<Store>>,
}

/// Of each repository, by its common folder.
#[derive(Default)]
pub struct Marks(HashMap<PathBuf, Kept>);

impl Global for Marks {}

/// What is kept of the repository with common folder `common`, once read.
pub fn of<'a>(common: &Path, cx: &'a App) -> Option<&'a Kept> {
    cx.try_global::<Marks>()?.0.get(common).filter(|k| k.read)
}

/// Reads what is kept of `repo` (common folder `common`), unless that is done or under way: its
/// tabs hear once it is.
pub fn read(common: &Path, repo: &Repo, cx: &mut App) {
    // Asked for at each frame: a change would be heard of by those that follow the marks.
    if cx.try_global::<Marks>().is_some_and(|m| m.0.contains_key(common)) {
        return;
    }
    cx.default_global::<Marks>().0.insert(common.to_owned(), Kept::default());
    let (common, repo, dir) = (common.to_owned(), repo.clone(), crate::persist::dir());
    cx.spawn(async move |cx| {
        let read = cx
            .background_executor()
            .spawn(async move {
                let store = Store::open(&dir, &repo)?;
                let mut viewed: Viewed = own(&store, VIEWED_FILE);
                viewed.forget_before(dv_core::comments::now() - KEPT_FOR);
                let seen: Seen = own(&store, SEEN_FILE);
                Ok::<_, dv_core::comments::CommentError>((Arc::new(store), viewed, seen))
            })
            .await;
        crate::pause("marks").await;
        cx.update(|cx| {
            cx.update_global::<Marks, _>(|marks, _| {
                let Some(kept) = marks.0.get_mut(&common) else { return };
                *kept = match read {
                    Ok((store, viewed, seen)) => Kept { viewed, seen, read: true, store: Some(store) },
                    Err(e) => {
                        eprintln!("dv: can't read the viewed files and seen answers: {e}");
                        Kept { read: true, ..Kept::default() }
                    }
                };
            })
        })
    })
    .detach();
}

/// Record `name` of `store`. The app's own, of no other version: one that can't be read is begun
/// again, and written over at the next change.
fn own<T: serde::de::DeserializeOwned + Default>(store: &Store, name: &str) -> T {
    store.read_own(name).unwrap_or_else(|e| {
        eprintln!("dv: {name} begun again: {e}");
        T::default()
    })
}

/// Changes the viewed marks of `common`, then writes them.
pub fn change_viewed(common: &Path, cx: &mut App, change: impl FnOnce(&mut Viewed)) {
    let Some(write) = change_kept(common, cx, |k| {
        change(&mut k.viewed);
        let (store, viewed) = (k.store.clone()?, k.viewed.clone());
        Some(writer(store, VIEWED_FILE, viewed))
    }) else {
        return;
    };
    write(common, VIEWED_FILE);
}

/// Changes how far the answers of `common` are seen; written if that changed anything.
pub fn change_seen(common: &Path, cx: &mut App, change: impl FnOnce(&mut Seen) -> bool) {
    let Some(write) = change_kept(common, cx, |k| {
        if !change(&mut k.seen) {
            return None;
        }
        let (store, seen) = (k.store.clone()?, k.seen.clone());
        Some(writer(store, SEEN_FILE, seen))
    }) else {
        return;
    };
    write(common, SEEN_FILE);
}

type Write = Box<dyn FnOnce(&Path, &str)>;

/// `change` of what is kept of `common`, once read: its tabs hear of it.
fn change_kept(common: &Path, cx: &mut App, change: impl FnOnce(&mut Kept) -> Option<Write>) -> Option<Write> {
    of(common, cx)?;
    cx.update_global::<Marks, _>(|marks, _| marks.0.get_mut(common).and_then(change))
}

/// Writes `value` as record `name` of `store`, in turn.
fn writer<T: serde::Serialize + Send + Sync + 'static>(store: Arc<Store>, name: &'static str, value: T) -> Write {
    Box::new(move |common: &Path, file: &str| {
        crate::drafts::write_in_turn(common.join(file), move || {
            if let Err(e) = store.write_own(name, &value) {
                eprintln!("dv: can't keep {name}: {e}");
            }
        })
    })
}

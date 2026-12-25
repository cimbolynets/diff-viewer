//! The files marked viewed and the answers seen ([`dv_core::marks`]) of each repository the app
//! shows: read once for all its tabs, which follow them ([`gpui::App::observe_global`]), and
//! written back in turn with the texts of comments ([`crate::drafts::write_in_turn`]).

use dv_core::{Repo, RepositoryId};
use dv_core::comments::Store;
use dv_core::marks::{SEEN_FILE, Seen, VIEWED_FILE, Viewed};
use gpui::{App, BorrowAppContext, Global};
use std::collections::HashMap;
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
    pub store: Option<Arc<Store>>,
}

/// Of each repository.
#[derive(Default)]
pub struct Marks(HashMap<RepositoryId, Kept>);

impl Global for Marks {}

/// What is kept of repository `id`, once read.
pub fn of<'a>(id: &RepositoryId, cx: &'a App) -> Option<&'a Kept> {
    cx.try_global::<Marks>()?.0.get(id).filter(|k| k.read)
}

/// Reads what is kept of `repo`, which is `id`, unless that is done or under way: its
/// tabs hear once it is.
pub fn read(id: &RepositoryId, repo: &Repo, cx: &mut App) {
    // Asked for at each frame: a change would be heard of by those that follow the marks.
    if cx.try_global::<Marks>().is_some_and(|m| m.0.contains_key(id)) {
        return;
    }
    cx.default_global::<Marks>().0.insert(id.clone(), Kept::default());
    let (id, repo, dir) = (id.clone(), repo.clone(), crate::persist::dir());
    let of = id.clone();
    cx.spawn(async move |cx| {
        let read = cx
            .background_executor()
            .spawn(async move {
                let store = Store::open_of(&dir, &repo, &id)?;
                let mut viewed: Viewed = own(&store, VIEWED_FILE);
                viewed.forget_before(dv_core::comments::now() - KEPT_FOR);
                // Nothing is marked before this is read.
                store.keep_only_viewed(&viewed.copies());
                let seen: Seen = own(&store, SEEN_FILE);
                Ok::<_, dv_core::comments::CommentError>((Arc::new(store), viewed, seen))
            })
            .await;
        crate::pause("marks").await;
        cx.update(|cx| {
            cx.update_global::<Marks, _>(|marks, _| {
                let Some(kept) = marks.0.get_mut(&of) else { return };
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

/// Changes the viewed marks of repository `id`, once read: its tabs hear of it, and they are written.
pub fn change_viewed(id: &RepositoryId, cx: &mut App, change: impl FnOnce(&mut Viewed)) {
    if of(id, cx).is_none() {
        return;
    }
    let changed = cx.update_global::<Marks, _>(|marks, _| {
        let kept = marks.0.get_mut(id)?;
        change(&mut kept.viewed);
        Some((kept.store.clone()?, kept.viewed.clone()))
    });
    if let Some((store, viewed)) = changed {
        write(id, store, VIEWED_FILE, viewed);
    }
}

/// Changes how far the answers of repository `id` are seen, once read: if that changes anything, its
/// tabs hear of it and it is written.
pub fn change_seen(id: &RepositoryId, cx: &mut App, change: impl FnOnce(&mut Seen) -> bool) {
    let Some(kept) = of(id, cx) else { return };
    let (mut seen, store) = (kept.seen.clone(), kept.store.clone());
    if !change(&mut seen) {
        return;
    }
    cx.update_global::<Marks, _>(|marks, _| {
        if let Some(kept) = marks.0.get_mut(id) {
            kept.seen = seen.clone();
        }
    });
    if let Some(store) = store {
        write(id, store, SEEN_FILE, seen);
    }
}

/// Writes `value` as record `name` of `store`, in turn.
fn write<T: serde::Serialize + Send + Sync + 'static>(id: &RepositoryId, store: Arc<Store>, name: &'static str, value: T) {
    crate::drafts::write_in_turn((id.clone(), name), move || {
        if let Err(e) = store.write_own(name, &value) {
            eprintln!("dv: can't keep {name}: {e}");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// A change that changes nothing (the comments read again, none gone, say) tells no tab.
    #[gpui::test]
    fn a_change_of_nothing_seen_tells_no_tab(cx: &mut gpui::TestAppContext) {
        let id = RepositoryId::of(std::path::Path::new("/r/.git"));
        cx.update(|cx| cx.set_global(Marks(HashMap::from([(id.clone(), Kept { read: true, ..Kept::default() })]))));
        let heard = Rc::new(Cell::new(0));
        let h = heard.clone();
        cx.update(|cx| cx.observe_global::<Marks>(move |_| h.set(h.get() + 1)).detach());
        cx.update(|cx| change_seen(&id, cx, |_| false));
        assert_eq!(heard.get(), 0);
        cx.update(|cx| change_seen(&id, cx, |s| s.see(1, 2)));
        assert_eq!(heard.get(), 1);
        assert!(cx.update(|cx| of(&id, cx).is_some_and(|k| k.seen.comments.get(&1) == Some(&2))));
    }
}

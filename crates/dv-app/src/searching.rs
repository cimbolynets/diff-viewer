//! Searches of what is shown. Nearly all are done before the frame of the key that asks for them.
//! A regex can take seconds, though (it can look through the rest of a long line from each place in
//! it): such a one goes on in the background, until it is done or another takes its place.

use crate::review::Review;
use dv_core::model::Diff;
use dv_core::search::{Regex, SearchOptions, SearchResult, search_diff, search_file};
use gpui::{Context, Task};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

/// How long what is shown waits for a search.
const AT_ONCE: Duration = Duration::from_millis(30);

type Then = Box<dyn FnOnce(&mut Review, &mut Context<Review>)>;

/// The side panel's search, or the find bar's.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Panel,
    FindBar,
}

/// A search that goes on. Dropped, it ends.
pub struct Searching {
    wanted: Arc<AtomicBool>,
    /// What to do with its results.
    then: Option<Then>,
    _task: Task<()>,
}

impl Drop for Searching {
    fn drop(&mut self) {
        self.wanted.store(false, Relaxed);
    }
}

/// What to search, apart from the document it is of.
pub enum What {
    Files(Vec<u32>),
    Lines(usize, Vec<u32>),
}

impl What {
    fn search(&self, diff: &Diff, re: &Regex, opts: SearchOptions, wanted: impl Fn() -> bool + Sync) -> SearchResult {
        match self {
            What::Files(order) => search_diff(diff, order, re, opts, wanted),
            What::Lines(file, lines) => search_file(diff, *file, lines.iter().copied(), re, opts, wanted),
        }
    }
}

impl Review {
    /// Searches the diff shown for `place`, instead of what it was searched for before. With no
    /// `re`, nothing is found.
    pub(crate) fn search_for(&mut self, place: Place, re: Option<Regex>, opts: SearchOptions, what: What, cx: &mut Context<Self>) {
        self.put_searching(place, None);
        let (Some(re), Some(doc)) = (re, &self.shown.doc) else { return self.put_found(place, SearchResult::default()) };
        // Text is found in one go through the lines.
        if !opts.regex {
            let found = what.search(&doc.diff, &re, opts, || true);
            return self.put_found(place, found);
        }
        let (diff, wanted) = (doc.diff.clone(), Arc::new(AtomicBool::new(true)));
        let goes_on = wanted.clone();
        let found = cx.background_executor().spawn(async move {
            crate::pause("search").await;
            what.search(&diff, &re, opts, || goes_on.load(Relaxed))
        });
        let rest = match cx.foreground_executor().block_with_timeout(AT_ONCE, found) {
            Ok(found) => return self.put_found(place, found),
            Err(rest) => rest,
        };
        self.put_found(place, SearchResult::default());
        let task = cx.spawn(async move |this, cx| {
            let found = rest.await;
            this.update(cx, |this, cx| {
                let then = this.searching_mut(place).and_then(|s| s.then.take());
                this.put_found(place, found);
                this.put_searching(place, None);
                if let Some(then) = then {
                    then(this, cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.put_searching(place, Some(Searching { wanted, then: None, _task: task }));
    }

    /// Does `then` with what is found: now, or once the search is done. Only the last of these is
    /// done, and none after another search has begun.
    pub(crate) fn once_found(&mut self, place: Place, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        match self.searching_mut(place) {
            Some(s) => s.then = Some(Box::new(then)),
            None => then(self, cx),
        }
    }

    /// Has nothing gone to once a search of the side panel's is done.
    pub(crate) fn cancel_step(&mut self) {
        self.finder.cancel_step();
        if let Some(s) = &mut self.searching {
            s.then = None;
        }
    }

    fn searching_mut(&mut self, place: Place) -> Option<&mut Searching> {
        match place {
            Place::Panel => self.searching.as_mut(),
            Place::FindBar => self.find.as_mut()?.searching.as_mut(),
        }
    }

    fn put_searching(&mut self, place: Place, searching: Option<Searching>) {
        match (place, &mut self.find) {
            (Place::Panel, _) => self.searching = searching,
            (Place::FindBar, Some(f)) => f.searching = searching,
            (Place::FindBar, None) => {}
        }
    }

    fn put_found(&mut self, place: Place, found: SearchResult) {
        self.results_serial += 1;
        match (place, &mut self.find) {
            (Place::Panel, _) => self.put_results(found),
            (Place::FindBar, Some(f)) => f.result = found,
            (Place::FindBar, None) => {}
        }
    }
}

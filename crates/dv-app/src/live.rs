//! The tab shown follows the files: what changes on disk is read once the writes pause.

use crate::review::Review;
use crate::watch::{News, Places, Watch};
use crate::workspace::Workspace;
use futures::StreamExt;
use gpui::{Context, Task, Window};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Writes closer to each other than this are read together.
const PAUSE: Duration = Duration::from_secs(1);
/// But for those that go on: they are read this often.
const EVERY: Duration = Duration::from_secs(5);
/// What the reader is in the middle of is waited for, and looked at again after this.
const AGAIN: Duration = Duration::from_millis(500);
/// So is a read on its way: slow ones follow each other with a pause.
const REST: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Live {
    watch: Option<Watch>,
    /// What the tab shown is of.
    places: Option<Places>,
    /// The first change not read yet, and when it is to be.
    since: Option<Instant>,
    due: Option<Instant>,
    /// When they were read last.
    read: Option<Instant>,
    timer: Option<Task<()>>,
}

impl Workspace {
    /// Begins to follow the files. Tests tell the news themselves ([`Workspace::on_disk`]).
    pub fn watch_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Those that come while one waits say nothing new.
        let (to, mut news) = futures::channel::mpsc::channel(1);
        let to = Mutex::new(to);
        self.live.watch = Some(Watch::new(move |n| {
            to.lock().unwrap_or_else(|e| e.into_inner()).try_send(n).ok();
        }));
        cx.spawn_in(window, async move |this, cx| {
            while let Some(n) = news.next().await {
                if this.update_in(cx, |ws, window, cx| ws.on_disk(n, window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        self.follow_disk(false, cx);
    }

    /// Follows the files of the tab shown, once it is known where they are. `read`: they are being
    /// read now.
    pub(crate) fn follow_disk(&mut self, read: bool, cx: &gpui::App) {
        let Some(r) = self.active_review().map(|r| r.read(cx)) else { return };
        let Some(info) = &r.info else { return };
        let places = Places { root: info.root.clone(), common_dir: info.common_dir.clone(), linked: info.linked.clone(), left_out: r.left_out.clone() };
        if let Some(w) = &self.live.watch {
            w.follow(places.clone(), read);
        }
        self.live.places = Some(places);
    }

    /// Files changed that the tab shown may be of.
    pub(crate) fn on_disk(&mut self, news: News, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let live = &mut self.live;
        let since = *live.since.get_or_insert(now);
        let due = (now + PAUSE).min(since + EVERY);
        live.due = Some(match news {
            News::Began => now,
            News::Changed => live.read.map_or(due, |read| due.max(read + EVERY)),
        });
        self.read_when_due(window, cx);
    }

    /// Reads what changed, or waits for when it can be. While the window can't be seen, that is
    /// until it is (which asks again).
    pub(crate) fn read_when_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.live.timer = None;
        let Some(due) = self.live.due.filter(|_| window.is_visible()) else { return };
        let now = cx.background_executor().now();
        let shown = self.active_review().map(|r| r.read(cx));
        let reading = shown.is_some_and(|r| r.is_reading() || r.lists.as_ref().is_some_and(|l| l.read(cx).is_reading()));
        let wait = if due > now {
            due - now
        } else if reading {
            REST
        } else if window.is_window_active() && shown.is_some_and(Review::in_hand) {
            AGAIN
        } else {
            Duration::ZERO
        };
        if !wait.is_zero() {
            self.live.timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update_in(cx, |ws, window, cx| ws.read_when_due(window, cx)).ok();
            }));
            return;
        }
        let root = self.live.places.as_ref().map(|p| p.root.clone());
        self.refresh_tabs_of(root.as_deref(), cx);
    }

    /// The tab shown is read again, whatever changed.
    pub(crate) fn disk_read(&mut self, cx: &gpui::App) {
        (self.live.since, self.live.due, self.live.timer) = (None, None, None);
        self.live.read = Some(cx.background_executor().now());
    }
}

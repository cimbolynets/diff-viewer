//! The tab shown follows the files: what changes on disk is read once the writes pause.

use crate::review::Review;
use crate::watch::{News, Places, Watch};
use crate::workspace::Workspace;
use futures::StreamExt;
use gpui::{Context, Task, Window};
use std::path::PathBuf;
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
    /// The worktree of the tab shown.
    root: Option<PathBuf>,
    /// The first change not read yet, and when it is to be.
    since: Option<Instant>,
    due: Option<Instant>,
    /// That is to be read whatever changed.
    sure: bool,
    /// When they were read last, and until when nothing is read after that.
    read: Option<Instant>,
    rest: Option<Instant>,
    timer: Option<Task<()>>,
    /// Whether what changed is ignored, while git is asked.
    asking: Option<Task<()>>,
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

    /// Follows the files of the tab shown. `read`: they are being read now, as they are where the
    /// tab's repository isn't known yet.
    pub(crate) fn follow_disk(&mut self, read: bool, cx: &gpui::App) {
        let Some(r) = self.active_review().map(|r| r.read(cx)) else { return };
        let places = match &r.info {
            Some(i) => Places { root: i.root.clone(), common_dir: i.common_dir.clone(), linked: i.linked.clone(), left_out: r.left_out.clone(), asked: true },
            None => match Places::at(r.spec_path()) {
                Some(p) => p,
                None => return,
            },
        };
        let read = read || r.info.is_none();
        self.live.root = Some(places.root.clone());
        if let Some(w) = &self.live.watch {
            w.follow(places, read);
        }
    }

    /// Files changed that the tab shown may be of.
    pub(crate) fn on_disk(&mut self, news: News, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let live = &mut self.live;
        let since = *live.since.get_or_insert(now);
        let due = (now + PAUSE).min(since + EVERY);
        live.sure |= news != News::Changed;
        live.due = Some(if live.sure { now } else { live.read.map_or(due, |read| due.max(read + EVERY)) });
        self.read_when_due(window, cx);
    }

    /// Reads what changed, or waits for when it can be. While the window can't be seen, that is
    /// until it is (which asks again).
    pub(crate) fn read_when_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let shown = self.active_review().map(|r| r.read(cx));
        let reading = shown.is_some_and(|r| r.is_reading() || r.list_beside(cx).is_some_and(|l| l.read(cx).is_reading()));
        let in_hand = window.is_window_active() && shown.is_some_and(Review::in_hand);
        let live = &mut self.live;
        live.timer = None;
        if reading {
            live.rest = Some(now + REST);
        }
        let Some(due) = live.due.filter(|_| window.is_visible() && live.asking.is_none()) else { return };
        let due = live.rest.map_or(due, |rest| rest.max(due));
        if due > now || in_hand {
            let wait = if due > now { due - now } else { AGAIN };
            live.timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update_in(cx, |ws, window, cx| ws.read_when_due(window, cx)).ok();
            }));
            return;
        }
        let Some(counts) = live.watch.as_ref().filter(|_| !live.sure).map(Watch::counts) else { return self.read_changed(cx) };
        (live.since, live.due) = (None, None);
        live.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let counts = cx.background_executor().spawn(async move { counts() }).await;
            this.update_in(cx, |ws, window, cx| {
                ws.live.asking = None;
                if counts {
                    ws.read_changed(cx);
                } else {
                    // What changed meanwhile.
                    ws.read_when_due(window, cx);
                }
            })
            .ok();
        }));
    }

    fn read_changed(&mut self, cx: &mut Context<Self>) {
        let root = self.live.root.clone();
        self.refresh_tabs_of(root.as_deref(), cx);
    }

    /// The tab shown is read again, whatever changed.
    pub(crate) fn disk_read(&mut self, cx: &gpui::App) {
        let live = &mut self.live;
        (live.since, live.due, live.sure, live.timer, live.asking) = (None, None, false, None, None);
        live.read = Some(cx.background_executor().now());
        if let Some(w) = &live.watch {
            w.forget();
        }
    }
}

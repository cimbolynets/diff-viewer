//! Answers not seen yet ([`dv_core::marks::Seen`]): an agent's messages after what was seen of a
//! comment, or after the user's own last word. Each is seen once it has been on screen, with
//! those before it, for a moment: whole, or of one taller than the screen its end, in a tab
//! nothing covers, in the active window.

use crate::review::Review;
use gpui::{Context, Window};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// How long answers are on screen, still, to be seen.
pub const SEEN_AFTER: Duration = Duration::from_millis(650);

impl Review {
    /// Finds the answers not seen yet: none while the marks aren't read.
    pub(crate) fn follow_seen(&mut self, cx: &mut Context<Self>) {
        let seen = self.info.as_ref().and_then(|i| crate::marks::of(&i.common_dir, cx)).map(|k| &k.seen);
        let unseen: HashMap<u32, u32> = match seen {
            Some(seen) => self.comments.shown.iter().filter(|s| seen.unseen(&s.thread).next().is_some()).map(|s| (s.thread.id, seen.seen_to(&s.thread))).collect(),
            None => HashMap::new(),
        };
        if unseen != self.unseen {
            self.unseen = unseen;
            self.unseen_serial += 1;
            cx.notify();
        }
    }

    /// Whether message `message` of comment `id`, an agent's or not, is an answer not seen yet.
    pub(crate) fn is_unseen(&self, id: u32, message: u32, agent: bool) -> bool {
        agent && self.unseen.get(&id).is_some_and(|&to| message > to)
    }

    /// The files with answers not seen yet.
    pub(crate) fn unseen_files(&self) -> HashSet<usize> {
        self.unseen.keys().filter_map(|id| self.comments.files.get(id).copied()).collect()
    }

    /// The first answer of comment `id` not seen yet.
    pub(crate) fn first_unseen(&self, id: u32) -> Option<u32> {
        let to = *self.unseen.get(&id)?;
        self.comments.thread(id)?.thread.messages.iter().find(|m| m.agent.is_some() && m.id > to).map(|m| m.id)
    }

    /// Whether its answers can be seen: its tab shown, nothing over it, in the active window.
    fn in_sight(&self, window: &Window) -> bool {
        !self.hidden && !self.covered && window.is_window_active()
    }

    /// The files with a row on screen.
    fn files_on_screen(&self) -> HashSet<usize> {
        let Some(doc) = &self.doc else { return HashSet::new() };
        let rows = self.layout.visible(self.scroll_y(), self.viewport_height(), 0);
        rows.filter(|&ix| self.layout.height(ix) > 0.).map(|ix| doc.rows[ix].file as usize).collect()
    }

    /// The answers of comment `id` not seen yet that are on screen with all those before them:
    /// each whole, or of one taller than the screen its end.
    fn answers_on_screen(&self, id: u32, window: &Window, cx: &Context<Self>) -> Vec<u32> {
        let (Some(&to), Some(spans)) = (self.unseen.get(&id), self.message_spans(id, window, cx)) else { return Vec::new() };
        // Under the pinned header, as far as it is there.
        let (from, till) = (self.scroll_y() + self.header_cover(), self.scroll_y() + self.viewport_height());
        let shown = |top: f32, end: f32| end > from && end <= till + 0.5 && (top >= from - 0.5 || end - top > till - from);
        spans.into_iter().filter(|&(m, ..)| m > to).take_while(|&(_, top, end)| shown(top, end)).map(|(m, ..)| m).collect()
    }

    /// Watches the answers on screen, at each frame: each is seen once it has been there for
    /// [`SEEN_AFTER`], and is there still.
    pub(crate) fn watch_unseen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut in_view: Vec<(u32, u32)> = Vec::new();
        if !self.unseen.is_empty() && self.in_sight(window) {
            // Of the files on screen, and the cards after the diff if those are.
            let files = self.files_on_screen();
            let end = self.end_height() > 0.;
            let here: Vec<u32> = self.unseen.keys().copied().filter(|id| self.comments.files.get(id).map_or(end, |f| files.contains(f))).collect();
            for id in here {
                in_view.extend(self.answers_on_screen(id, window, cx).into_iter().map(|m| (id, m)));
            }
        }
        self.seeing.retain(|at, _| in_view.contains(at));
        // An answer that comes meanwhile waits a moment of its own.
        for at in in_view {
            if self.seeing.contains_key(&at) {
                continue;
            }
            self.seeing_token += 1;
            let token = self.seeing_token;
            self.seeing.insert(at, token);
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SEEN_AFTER).await;
                this.update_in(cx, |this, window, cx| {
                    if this.seeing.get(&at) != Some(&token) {
                        return;
                    }
                    this.seeing.remove(&at);
                    // There still, as the diff is now: else it waits again once it is.
                    if this.in_sight(window) && this.answers_on_screen(at.0, window, cx).contains(&at.1) {
                        this.see(&[at], cx);
                    } else {
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn last_message(&self, id: u32) -> Option<u32> {
        Some(self.comments.thread(id)?.thread.messages.last()?.id)
    }

    /// Sees each comment up to its message given.
    fn see(&mut self, to: &[(u32, u32)], cx: &mut Context<Self>) {
        let Some(common) = self.info.as_ref().map(|i| i.common_dir.clone()) else { return };
        crate::marks::change_seen(&common, cx, |s| to.iter().fold(false, |further, &(id, last)| s.see(id, last) | further));
        self.follow_seen(cx);
    }

    /// Sees every answer of the comments here.
    pub fn see_all(&mut self, cx: &mut Context<Self>) {
        let to: Vec<(u32, u32)> = self.unseen.keys().filter_map(|&id| Some((id, self.last_message(id)?))).collect();
        self.see(&to, cx);
    }

    /// U, ⇧U: goes to the next answer not seen yet, or the one before, in the order of the
    /// comments' list: from the comment last gone to.
    pub fn next_unseen(&mut self, forward: bool, cx: &mut Context<Self>) {
        let oldest = crate::settings::settings(cx).oldest_comments_first;
        let (open, resolved) = crate::comments_panel::listing_order(self.comments.shown.iter().map(|s| &s.thread), oldest);
        let order: Vec<u32> = open.into_iter().chain(resolved).map(|at| self.comments.shown[at].thread.id).collect();
        let n = order.len();
        let from = self.comments.current.and_then(|c| order.iter().position(|&id| id == c));
        // The one it is from comes last.
        let at = |i: usize| match (from, forward) {
            (Some(f), true) => (f + i) % n,
            (Some(f), false) => (f + n - i % n) % n,
            (None, true) => i - 1,
            (None, false) => n - i,
        };
        let next = (1..=n).map(|i| order[at(i)]).find_map(|id| Some((id, self.first_unseen(id)?)));
        match next {
            Some((id, message)) => {
                self.comments.show_current = true;
                self.jump_to_message(id, message, cx);
            }
            None => self.say("No unseen answers".into(), cx),
        }
    }
}

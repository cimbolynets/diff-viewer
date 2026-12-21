//! Answers not seen yet ([`dv_core::marks::Seen`]): an agent's messages after what was seen of a
//! comment, or after the user's own last word. They are seen once the end of their card has been
//! on screen, still, for a moment, in the active window.

use crate::comments::CardId;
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
    fn first_unseen(&self, id: u32) -> Option<u32> {
        let to = *self.unseen.get(&id)?;
        self.comments.thread(id)?.thread.messages.iter().find(|m| m.agent.is_some() && m.id > to).map(|m| m.id)
    }

    /// Whether the end of comment `id`'s card, where its answers are, is on screen.
    fn answers_in_view(&self, id: u32) -> bool {
        let Some(s) = self.comments.thread(id).filter(|s| self.comments.expanded(s)) else { return false };
        let Some((top, h)) = self.card_top(CardId::Thread(s.thread.id)) else { return false };
        let (from, to) = (self.scroll_y() + self.head_h(), self.scroll_y() + self.viewport_height());
        top + h > from && top + h <= to + 0.5
    }

    /// Watches the answers on screen, at each frame: each is seen once it has been there for
    /// [`SEEN_AFTER`], as long as the window is the active one.
    pub(crate) fn watch_unseen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_view: Vec<(u32, u32)> = match window.is_window_active() {
            true => self.unseen.keys().copied().filter(|&id| self.answers_in_view(id)).filter_map(|id| Some((id, self.last_message(id)?))).collect(),
            false => Vec::new(),
        };
        self.seeing.retain(|(id, _), _| in_view.iter().any(|(i, _)| i == id));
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
                    // Not gone from the screen meanwhile, nor its tab or window left.
                    if this.seeing.get(&at) == Some(&token) && !this.hidden && window.is_window_active() {
                        this.see(&[at], cx);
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

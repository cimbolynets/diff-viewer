//! Answers not seen yet ([`dv_core::marks::Seen`]): an agent's messages after what was seen of a
//! comment, or after the user's own last word. Each is seen once it has been on screen, with
//! those before it, for a moment: whole, or of one taller than the screen its end, in a tab
//! nothing covers, in the active window.
//!
//! Where an answer is shown it is tagged "New", fading out once it is seen; where comments are
//! counted, the count becomes a counter of those with new answers; the ruler pins them. So does
//! a tab that isn't shown, in the place of the button that closes it.

use crate::comments::CardId;
use crate::review::Review;
use crate::ui::NEW_FADES;
use crate::workspace::Workspace;
use dv_core::comments::{Side, Store, Thread};
use dv_core::compare::Subject;
use dv_core::doc::FileDisplay;
use dv_core::repo::{RepoInfo, RepositoryId};
use gpui::{App, Context, Entity, EntityId, Window};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long answers are on screen, still, to be seen.
pub const SEEN_AFTER: Duration = Duration::from_millis(650);

/// What a counter of new answers says when pointed at.
pub fn says_new(answers: usize) -> String {
    if answers == 1 { "1 new message".to_owned() } else { format!("{answers} new messages") }
}

/// The comments of the repositories the tabs are of, for those not shown: they don't read them.
#[derive(Default)]
pub struct Behind {
    /// The repository of each directory a tab is of.
    repositories: HashMap<PathBuf, RepositoryId>,
    threads: HashMap<RepositoryId, Vec<Thread>>,
    /// The branch that each tab not read yet is to show the comments of.
    branches: HashMap<EntityId, String>,
    pub(crate) reads: u64,
}

impl Workspace {
    /// Whether what is counted on each tab, once it is behind, was read. Comments written since are read
    /// as that is told.
    pub(crate) fn answers_known(&self, cx: &App) -> bool {
        self.tabs.iter().all(|t| {
            let r = t.read(cx);
            let threads = self.behind.repositories.get(r.spec_path()).and_then(|id| self.behind.threads.get(id));
            let of_none = |threads: &Vec<Thread>| threads.is_empty() || r.shown.branch.is_some() || self.behind.branches.contains_key(&t.entity_id());
            r.file.is_some() || threads.is_some_and(of_none)
        })
    }

    /// Reads the comments of the tabs' repositories, for the counts on the tabs behind.
    pub(crate) fn read_answers(&mut self, cx: &mut Context<Self>) {
        self.behind.reads += 1;
        let read = self.behind.reads;
        // The only one is shown.
        if self.tabs.len() < 2 {
            return;
        }
        let of = |t: &Entity<Review>| {
            let r = t.read(cx);
            let unread = r.shown.branch.is_none().then(|| (r.branch_override().map(str::to_owned), r.explicit.clone(), r.comments_of().map(str::to_owned)));
            r.file.is_none().then(|| (t.entity_id(), r.repo.clone(), unread))
        };
        let tabs: Vec<_> = self.tabs.iter().filter_map(of).collect();
        let dir = crate::persist::dir();
        cx.spawn(async move |this, cx| {
            let behind = cx
                .background_executor()
                .spawn(async move {
                    let mut behind = Behind { reads: read, ..Behind::default() };
                    let mut found = HashMap::new();
                    let mut infos: HashMap<PathBuf, Option<RepoInfo>> = HashMap::new();
                    for (tab, repo, unread) in tabs {
                        if !behind.repositories.contains_key(repo.path()) {
                            let Ok(store) = Store::open(&dir, &repo) else { continue };
                            let id = store.id().clone();
                            behind.repositories.insert(repo.path().to_owned(), id.clone());
                            behind.threads.entry(id.clone()).or_insert_with(|| store.threads().unwrap_or_default());
                            found.entry(id).or_insert_with(|| repo.clone());
                        }
                        // Without any, it doesn't matter which branch it is to show those of.
                        if !behind.threads[&behind.repositories[repo.path()]].is_empty()
                            && let Some((branch, explicit, of)) = unread
                            && let Some(info) = infos.entry(repo.path().to_owned()).or_insert_with(|| RepoInfo::load(repo.path()).ok())
                            && let Ok(subject) = branch.map_or_else(|| Subject::detect(info), |b| Subject::for_branch(info, &b))
                        {
                            behind.branches.insert(tab, dv_core::comments::branch_compared(info, &subject, explicit.as_ref(), of.as_deref()));
                        }
                    }
                    (behind, found)
                })
                .await;
            this.update(cx, |this, cx| {
                let (behind, found) = behind;
                if this.behind.reads != read {
                    return;
                }
                this.behind = behind;
                for (id, repo) in found {
                    crate::marks::read(&id, &repo, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// How many comments of tab `id`, one behind, have answers not seen yet, and how many answers.
    pub(crate) fn waiting_in(&self, id: EntityId, tab: &Review, cx: &App) -> (usize, usize) {
        let repository = self.behind.repositories.get(tab.spec_path()).filter(|_| tab.file.is_none());
        let Some((threads, kept)) = repository.and_then(|id| Some((self.behind.threads.get(id)?, crate::marks::of(id, cx)?))) else { return (0, 0) };
        let branch = tab.shown.branch.as_ref().or_else(|| self.behind.branches.get(&id));
        let own = threads.iter().filter(|t| branch == Some(&t.branch) || tab.comments.thread(t.id).is_some());
        own.map(|t| kept.seen.unseen(t).count()).filter(|&n| n > 0).fold((0, 0), |(comments, answers), n| (comments + 1, answers + n))
    }
}

impl Review {
    /// Finds the answers not seen yet: none while the marks aren't read. The marks of those seen
    /// since fade out, each from the moment it was seen.
    pub(crate) fn follow_seen(&mut self, cx: &mut Context<Self>) {
        let seen = self.repository().and_then(|id| crate::marks::of(&id, cx)).map(|k| &k.seen);
        let unseen: HashMap<u32, u32> = match seen {
            Some(seen) => self.comments.shown.iter().filter(|s| seen.unseen(&s.thread).next().is_some()).map(|s| (s.thread.id, seen.seen_to(&s.thread))).collect(),
            None => HashMap::new(),
        };
        if unseen == self.unseen {
            return;
        }
        if !cx.reduce_motion() {
            let now = cx.background_executor().now();
            let mut fades = false;
            for (&id, &from) in &self.unseen {
                let to = unseen.get(&id).copied().unwrap_or(u32::MAX);
                let Some(s) = self.comments.thread(id).filter(|_| to > from) else { continue };
                for m in s.thread.messages.iter().filter(|m| m.agent.is_some() && m.id > from && m.id <= to) {
                    self.fading.insert((id, m.id), now);
                    fades = true;
                }
            }
            if fades {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(NEW_FADES).await;
                    this.update(cx, |this, cx| {
                        let now = cx.background_executor().now();
                        let had = this.fading.len();
                        this.fading.retain(|_, &mut start| now.duration_since(start) < NEW_FADES);
                        if this.fading.len() != had {
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
        self.unseen = unseen;
        self.unseen_serial += 1;
        cx.notify();
    }

    /// Whether message `message` of comment `id`, an agent's or not, is an answer not seen yet.
    pub(crate) fn is_unseen(&self, id: u32, message: u32, agent: bool) -> bool {
        agent && self.unseen.get(&id).is_some_and(|&to| message > to)
    }

    /// How much of a new answer's mark shows at `now`: all of it while the answer isn't seen, less
    /// and less once it was, from `seen` on.
    fn shows(seen: Instant, now: Instant) -> f32 {
        let t = (now.saturating_duration_since(seen).as_secs_f32() / NEW_FADES.as_secs_f32()).min(1.);
        1. - t * t
    }

    /// Message `message` of comment `id`, an agent's or not, as a new answer at `now`: how much of
    /// its mark shows, if it has one.
    pub(crate) fn new_mark(&self, id: u32, message: u32, agent: bool, now: Instant) -> Option<f32> {
        if self.is_unseen(id, message, agent) {
            return Some(1.);
        }
        self.fading.get(&(id, message)).map(|&seen| Self::shows(seen, now))
    }

    /// How many answers of comment `id` aren't seen yet.
    fn unseen_answers(&self, id: u32) -> usize {
        let (Some(&to), Some(s)) = (self.unseen.get(&id), self.comments.thread(id)) else { return 0 };
        s.thread.messages.iter().filter(|m| m.agent.is_some() && m.id > to).count()
    }

    /// The answers that the marks of the comments `ids` count, and how much of the marks shows at
    /// `now`: those not seen yet, or else those just seen, fading out with the last of them.
    fn new_of(&self, ids: impl Iterator<Item = u32> + Clone, now: Instant) -> Option<(usize, f32)> {
        let unseen: usize = ids.clone().map(|id| self.unseen_answers(id)).sum();
        if unseen > 0 {
            return Some((unseen, 1.));
        }
        let fading: Vec<Instant> = ids.flat_map(|id| self.fading.iter().filter(move |&(&(c, _), _)| c == id).map(|(_, &seen)| seen)).collect();
        let last = fading.iter().max()?;
        Some((fading.len(), Self::shows(*last, now)))
    }

    /// The answers of comment `id` its mark counts, and how much of the mark shows at `now`.
    pub(crate) fn new_answers(&self, id: u32, now: Instant) -> Option<(usize, f32)> {
        self.new_of(std::iter::once(id), now)
    }

    /// All the answers not seen yet.
    pub(crate) fn new_answers_here(&self) -> usize {
        self.unseen.keys().map(|&id| self.unseen_answers(id)).sum()
    }

    /// By file: how many of its comments have answers not seen yet, and how many answers.
    pub(crate) fn new_in_files(&self) -> HashMap<usize, (usize, usize)> {
        let mut by_file: HashMap<usize, (usize, usize)> = HashMap::new();
        for &id in self.unseen.keys() {
            if let Some(&file) = self.comments.files.get(&id) {
                let n = by_file.entry(file).or_default();
                n.0 += 1;
                n.1 += self.unseen_answers(id);
            }
        }
        by_file
    }

    /// How many comments of file `file` have answers not seen yet, and how many answers.
    pub(crate) fn new_in_file(&self, file: usize) -> (usize, usize) {
        let of_file = self.unseen.keys().filter(|id| self.comments.files.get(id) == Some(&file));
        of_file.fold((0, 0), |(comments, answers), &id| (comments + 1, answers + self.unseen_answers(id)))
    }

    /// The answers of the open comments, or of the resolved ones, that the mark of their folded
    /// section counts, and how much of the mark shows at `now`.
    pub(crate) fn new_in_section(&self, open: bool, now: Instant) -> Option<(usize, f32)> {
        let ids = self.comments.shown.iter().filter(move |s| self.comments.listed_open(&s.thread) == open).map(|s| s.thread.id);
        self.new_of(ids, now)
    }

    /// Where the ruler pins the comments with answers not seen yet, in the diff's content: at
    /// their line, or at their file's header while it is folded.
    pub(crate) fn pins(&self) -> Vec<f32> {
        let Some(doc) = &self.shown.doc else { return Vec::new() };
        let shown = |row: usize| (self.shown.layout.height(row) > 0.).then(|| self.shown.layout.top(row));
        let mut pins: Vec<f32> = self
            .unseen
            .keys()
            .filter_map(|&id| {
                let card = CardId::Thread(id);
                let row = self.comments.slots.iter().find(|s| s.cards.contains(&card)).map(|s| s.row as usize);
                if let Some((row, y)) = row.and_then(|row| Some((row, shown(row)?))) {
                    return Some(y + self.block_offset(row, self.comments.side(card) == Side::Old));
                }
                // A folded file has no place for its cards: its header. One that isn't folded and
                // has no place for it doesn't show it (one commit's diff without its line).
                let file = *self.comments.files.get(&id)?;
                (doc.is_shown(file) && doc.display(file) == FileDisplay::Folded).then(|| shown(doc.file_rows[file] as usize)).flatten()
            })
            .collect();
        pins.sort_by(f32::total_cmp);
        pins
    }

    /// The first answer of comment `id` not seen yet.
    pub(crate) fn first_unseen(&self, id: u32) -> Option<u32> {
        let to = *self.unseen.get(&id)?;
        self.comments.thread(id)?.thread.messages.iter().find(|m| m.agent.is_some() && m.id > to).map(|m| m.id)
    }

    /// Whether its answers can be seen: its tab shown, or its list beside another one, nothing over
    /// it, in the active window.
    fn in_sight(&self, window: &Window) -> bool {
        (!self.hidden || self.listed_aside) && !self.covered && window.is_window_active()
    }

    /// The files with a row on screen.
    fn files_on_screen(&self) -> HashSet<usize> {
        let Some(doc) = &self.shown.doc else { return HashSet::new() };
        let rows = self.shown.layout.visible(self.scroll_y(), self.viewport_height(), 0);
        rows.filter(|&ix| self.shown.layout.height(ix) > 0.).map(|ix| doc.rows[ix].file as usize).collect()
    }

    /// The answers of comment `id` not seen yet that are on screen with all those before them:
    /// each whole, or of one taller than the screen its end.
    fn answers_on_screen(&self, id: u32, window: &Window, cx: &Context<Self>) -> Vec<u32> {
        let Some(&to) = self.unseen.get(&id) else { return Vec::new() };
        let (spans, from, till) = if self.comments.away.contains(&id) {
            // Opened in the list.
            let Some(at) = self.listed_messages(id, window, cx) else { return Vec::new() };
            (at.messages, at.from, at.till)
        } else {
            let Some(spans) = self.message_spans(id, window, cx).filter(|_| !self.hidden) else { return Vec::new() };
            // Under the pinned header, as far as it is there.
            (spans, self.scroll_y() + self.header_cover(), self.scroll_y() + self.viewport_height())
        };
        let shown = |top: f32, end: f32| end > from && end <= till + 0.5 && (top >= from - 0.5 || end - top > till - from);
        spans.into_iter().filter(|&(m, ..)| m > to).take_while(|&(_, top, end)| shown(top, end)).map(|(m, ..)| m).collect()
    }

    /// Watches the answers on screen, at each frame: each is seen once it has been there for
    /// [`SEEN_AFTER`], and is there still.
    pub(crate) fn watch_unseen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut in_view: Vec<(u32, u32)> = Vec::new();
        if !self.unseen.is_empty() && self.in_sight(window) {
            // Of the files on screen, and those opened in the list.
            let files = self.files_on_screen();
            let on_screen = |id: &u32| self.comments.files.get(id).map_or_else(|| self.is_opened_here(*id), |f| files.contains(f));
            let here: Vec<u32> = self.unseen.keys().copied().filter(on_screen).collect();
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
        let Some(id) = self.repository() else { return };
        crate::marks::change_seen(&id, cx, |s| to.iter().fold(false, |further, &(id, last)| s.see(id, last) | further));
        self.follow_seen(cx);
    }

    /// Sees the answers of comment `id` up to message `last`.
    pub(crate) fn see_comment(&mut self, id: u32, last: u32, cx: &mut Context<Self>) {
        self.see(&[(id, last)], cx);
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
        let (open, resolved) = self.comments.in_order(oldest);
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
            None => self.say_done("No new messages".into(), cx),
        }
    }
}

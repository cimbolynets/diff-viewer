//! Comments whose file isn't in the diff shown. They have no card in it: the list says so
//! (`comments_panel.rs`), and they open there, in place, with a way to a diff that has them.

use crate::comment_cards::{message_w, number_tag, text_rows};
use crate::comments::{CardId, Comments, DraftOn, Reveal, Shown, in_whole};
use crate::comments_panel::{CARD_GAP, H_HEAD, PAD_X, PAD_Y, Card, last_said, styled, text_width};
use crate::commits_view::{CommitsState, Panel, Selection};
use crate::diff_pane::{eid, expand_tabs};
use crate::flash::Flash;
use crate::glass;
use crate::menus::menu_on;
use crate::review::{MenuTarget, Review, ReviewEvent, app_icon};
use crate::theme::*;
use crate::ui::{SMALL_ICON, TipExt, icon_button, quiet_button, tag, text_button};
use dv_core::Repo;
use dv_core::compare::Preset;
use dv_core::follow::{Code, Known, Place, has_commit, shown_by, written_on};
use dv_core::git::{DiffSpec, Target};
use gpui::{
    AnyElement, ClickEvent, Context, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, TextRun, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName};
use std::collections::{HashMap, HashSet};

/// Under the head of an opened comment.
const HEAD_GAP: f32 = 6.;
/// Its code: its size and rows, the least room for their numbers, and the space around them.
const CODE_TEXT: f32 = 12.;
const CODE_ROW: f32 = 18.;
const CODE_NO: f32 = 32.;
const CODE_PAD: f32 = 5.;
const CODE_PAD_X: f32 = 8.;
/// Rows a line of code wraps to at most.
const CODE_ROWS: usize = 4;
/// The row of buttons at its end, and under the field while an answer is written.
const FOOT_H: f32 = 40.;
const FIELD_FOOT_H: f32 = 44.;
/// Between the buttons.
const BUTTON_GAP: f32 = 6.;

/// To a comment in a diff that has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// In the whole comparison, while a part of it is shown.
    All,
    Preset(Preset),
    /// As of the commit it was written on.
    Commit(DiffSpec),
}

impl Way {
    fn says(&self) -> SharedString {
        match self {
            Way::All => "All changes".into(),
            Way::Preset(p) => p.label().into(),
            Way::Commit(DiffSpec { target: Target::Rev(sha), .. }) => sha.clone().into(),
            Way::Commit(_) => "".into(),
        }
    }
}

/// A line of the code a comment is on: its number, its text, the rows it has, and whether it would
/// take more.
struct CodeRow {
    no: u32,
    text: SharedString,
    rows: usize,
    cut: bool,
}

/// The parts of a comment opened in the list, from its head down, and their heights.
struct Parts {
    code: Vec<CodeRow>,
    /// The room for the numbers of its lines.
    no_w: f32,
    code_h: f32,
    messages: Vec<f32>,
    foot: f32,
}

/// The head of an opened comment, with the space around it.
fn head_h() -> f32 {
    snap(PAD_Y) + ux(H_HEAD) + snap(HEAD_GAP)
}

impl Parts {
    /// With the border.
    fn height(&self) -> f32 {
        2. * hairline_w() + head_h() + self.code_h + self.messages.iter().sum::<f32>() + self.foot
    }
}

/// Which diffs have `comments`: of those the comparison bar offers, `presets`, the first that has the
/// lines, else the commit it was written on, over the first of `bases` it is in no more, else a diff
/// that has the file without them.
fn ways_to(repo: &Repo, comments: &[(u32, Code, Known)], presets: &[(Preset, DiffSpec)], bases: &[String]) -> HashMap<u32, Option<Way>> {
    let code: Vec<Code> = comments.iter().map(|(_, c, _)| c.clone()).collect();
    let offered: Vec<_> = presets.iter().filter_map(|(p, spec)| Some((*p, spec, shown_by(repo, &code, spec).ok()?))).collect();
    let bases: Vec<&str> = bases.iter().map(String::as_str).collect();
    comments
        .iter()
        .enumerate()
        .map(|(i, (id, code, known))| {
            // Another branch's is only listed where its commit is.
            let lists = |spec: &DiffSpec| !known.by_commit || !known.uncommitted && has_commit(repo, spec, &code.commit);
            let having = |fits: fn(Place) -> bool| {
                let has = |at: &[Option<dv_core::follow::Located>]| at[i].as_ref().and_then(|l| l.place).is_some_and(fits);
                offered.iter().find(|(_, spec, at)| has(at) && lists(spec)).map(|&(p, ..)| Way::Preset(p))
            };
            let commit = || written_on(repo, code, &bases, *known).ok()?.map(Way::Commit);
            (*id, having(|p| matches!(p, Place::Lines { .. })).or_else(commit).or_else(|| having(|_| true)))
        })
        .collect()
}

/// The commented lines, without the indentation they share, wrapped in a card with room for text
/// `width` wide: as they are, or as they were when that changed. And the room for their numbers.
fn code_rows(s: &Shown, width: f32, window: &Window) -> (Vec<CodeRow>, f32) {
    let lines = if s.at.unchanged() { &s.at.now } else { &s.at.written };
    let lines: Vec<(u32, String)> = lines.iter().filter(|l| l.commented).map(|l| (l.no, expand_tabs(&l.text[..l.text.floor_char_boundary(dv_core::doc::MAX_DISPLAY_BYTES)]).0.into_owned())).collect();
    let indent = lines.iter().filter(|(_, l)| !l.trim().is_empty()).map(|(_, l)| l.len() - l.trim_start_matches(' ').len()).min().unwrap_or(0);
    // Digits are all as wide.
    let longest = lines.iter().map(|(no, _)| *no).max().unwrap_or(1).to_string();
    let no_w = CODE_NO.max(f32::from(crate::ui::text_width(longest, code_font(), tx(CODE_TEXT), window)).ceil() + 2. * CODE_PAD_X);
    let room = (width - 2. * hairline_w() - snap(no_w) - snap(CODE_PAD_X)).floor();
    let row = |(no, text): (u32, String)| {
        let text = SharedString::from(text.get(indent..).unwrap_or_default().trim_end().to_owned());
        let run = TextRun { len: text.len(), font: code_font(), color: c(FG_CODE), background_color: None, underline: None, strikethrough: None };
        let rows = text_rows(text.clone(), &[run], room, tx(CODE_TEXT), window);
        CodeRow { no, text, rows: rows.clamp(1, CODE_ROWS), cut: rows > CODE_ROWS }
    };
    (lines.into_iter().map(row).collect(), no_w)
}

/// Where the messages of a comment opened in the list are in that, each from its top to its end, and
/// what of the list is in view under the comment's head.
pub(crate) struct Listed {
    pub messages: Vec<(u32, f32, f32)>,
    pub from: f32,
    pub till: f32,
}

impl Comments {
    /// Those opened in the list for what is written in them stay so once it is sent. Says which weren't
    /// opened before.
    pub(crate) fn hold_open(&mut self) -> Vec<u32> {
        let new = |id: &u32| !self.opened_here.contains_key(id) && self.written_in(*id).next().is_some();
        let new: Vec<u32> = self.away.iter().copied().filter(new).collect();
        for &id in &new {
            self.hold(id);
        }
        new
    }

    /// Opens comment `id` in the list where it is listed now, if it isn't, and says in which section.
    fn hold(&mut self, id: u32) -> Option<bool> {
        let now = self.listed_now(id)?;
        Some(self.opened_here.entry(id).or_insert(now).0)
    }

    /// The section and the time that comment `id` is listed at when it isn't held at another.
    fn listed_now(&self, id: u32) -> Option<(bool, i64)> {
        let t = &self.thread(id)?.thread;
        Some((t.is_open(), last_said(t)))
    }

    fn unfold_section(&mut self, open: bool) {
        if self.is_section_folded(open) {
            self.fold_section(open, false);
        }
    }
}

impl Review {
    /// Whether the panel shows the comments.
    pub(crate) fn lists_comments(&self, cx: &gpui::App) -> bool {
        self.panel == Panel::Comments && crate::ui::panels(cx).side_open
    }

    /// Whether comment `id`, which the diff doesn't have, is opened in the list.
    pub(crate) fn is_opened_here(&self, id: u32) -> bool {
        let c = &self.comments;
        c.away.contains(&id) && (c.opened_here.contains_key(&id) || c.written_in(id).next().is_some())
    }

    /// Opens a comment that the diff doesn't have in the list, wherever that is, and shows as much
    /// of it as `how` says.
    pub(crate) fn open_here(&mut self, id: u32, how: Reveal, cx: &mut Context<Self>) {
        let c = &mut self.comments;
        let Some(open) = c.hold(id) else { return };
        let message = if let Reveal::Go(m) = how { Some(m) } else { None };
        (c.current, c.current_message, c.held) = (Some(id), message, Some((id, None)));
        // Instead of as much as it takes to see any of it.
        (c.reveal_listed, c.show_current) = (Some((id, how)), false);
        c.unfold_section(open);
        c.list_changed();
        if let Some(m) = message {
            self.shown.flash = Some(Flash::message(id, m));
        }
        self.set_panel(Panel::Comments, cx);
        crate::ui::set_panels(cx, |p| p.side_open = true);
        self.find_ways(cx);
        cx.notify();
    }

    /// Closes a comment opened in the list. What is being written in it is kept, as with Esc.
    fn close_here(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        if !self.put_away_in(id, window, cx) {
            return;
        }
        let c = &mut self.comments;
        if c.current == Some(id) {
            (c.current, c.current_message, c.held) = (None, None, None);
        }
        self.close_listed(id);
        cx.notify();
    }

    /// Comment `id` isn't opened in the list any more, if it was: what is left of it is in view.
    pub(crate) fn close_listed(&mut self, id: u32) {
        let c = &mut self.comments;
        if c.opened_here.remove(&id).is_some() && c.away.contains(&id) {
            c.ways.remove(&id);
            c.reveal_listed = Some((id, Reveal::Nearest));
            c.list_changed();
        }
    }

    /// Something is done in comment `id`: if the diff doesn't have it, it is opened in the list, in
    /// view, and the one the keys are about.
    pub(crate) fn mean_listed(&mut self, id: u32, cx: &mut Context<Self>) {
        if !self.comments.away.contains(&id) {
            return;
        }
        if !self.comment_in_view(id, cx) {
            return self.open_here(id, Reveal::Nearest, cx);
        }
        let c = &mut self.comments;
        if c.current != Some(id) {
            (c.current, c.current_message) = (Some(id), None);
        }
        c.held = Some((id, None));
    }

    /// Opens the comments that something is written in, and the diff doesn't have, in the list. Where
    /// that isn't there, or none of them is typed in, it says so: the texts were in the diff.
    pub(crate) fn hold_written(&mut self, cx: &mut Context<Self>) {
        let mut held = self.comments.hold_open();
        held.retain(|&id| self.comments.written_in(id).any(|d| !d.input.read(cx).value().trim().is_empty() && self.comments.focused != Some(d.id)));
        held.sort_unstable();
        for &id in &held {
            if let Some(&(open, _)) = self.comments.opened_here.get(&id) {
                self.comments.unfold_section(open);
            }
        }
        if held.is_empty() || self.lists_comments(cx) {
            return;
        }
        let says = match held[..] {
            [id] => format!("Your reply to #{id} is in Comments"),
            _ => format!("{} of your replies are in Comments", held.len()),
        };
        match self.notice.clone().filter(|_| !self.notice_done) {
            // Not saved, say.
            Some(notice) => self.say(format!("{notice} · {says}").into(), cx),
            None => self.say_done(says.into(), cx),
        }
    }

    /// The draft that has the keys.
    fn typed_in(&self, window: &Window, cx: &gpui::App) -> Option<u32> {
        self.comments.drafts.iter().find(|d| d.input.read(cx).focus_handle(cx).is_focused(window)).map(|d| d.id)
    }

    /// The comment opened in the list that is typed in, if one is.
    pub(crate) fn written_listed(&self, window: &Window, cx: &gpui::App) -> Option<u32> {
        let card = self.comments.card_of(self.typed_in(window, cx)?)?;
        if let CardId::Thread(id) = card { Some(id).filter(|id| self.comments.away.contains(id)) } else { None }
    }

    /// Notes which draft is typed in, and shows it where its comment went meanwhile, to the list or
    /// to the diff: the typing goes on.
    pub(crate) fn follow_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comments.focused = self.typed_in(window, cx);
        if self.comments.placed && self.comments.going.is_none() && let Some(id) = self.comments.answer_going.take() {
            cx.defer_in(window, move |this, window, cx| this.reply_to_comment(id, window, cx));
        }
        let Some(draft) = self.comments.moved.take().filter(|&d| self.comments.focused == Some(d)) else { return };
        let Some(CardId::Thread(id)) = self.comments.card_of(draft) else { return };
        match self.comments.away.contains(&id) {
            true => self.open_here(id, Reveal::Writing(draft), cx),
            false => {
                self.show_card(id, Reveal::Writing(draft), cx);
                // Beside another tab's file that isn't there to be typed in.
                if self.hidden {
                    self.keys_to_diff(window, cx);
                }
            }
        }
    }

    // ---- the way to its diff -----------------------------------------------------------

    /// Finds which diffs have the comments opened in the list; those known are offered until then.
    pub(crate) fn find_ways(&mut self, cx: &mut Context<Self>) {
        self.comments.ways_read += 1;
        let read = self.comments.ways_read;
        let opened: HashSet<u32> = self.comments.away.iter().copied().filter(|&id| self.is_opened_here(id)).collect();
        self.comments.ways.retain(|id, _| opened.contains(id));
        let Some(subject) = self.subject.as_ref().filter(|_| !opened.is_empty()) else { return };
        let whole = self.aside.as_ref();
        let (here, others): (Vec<&Shown>, Vec<&Shown>) =
            self.comments.shown.iter().filter(|s| opened.contains(&s.thread.id)).partition(|s| whole.is_some() && in_whole(s, whole));
        let here: Vec<u32> = here.iter().map(|s| s.thread.id).collect();
        // The branch that every way is of.
        let branch = self.info.as_ref().map(|i| dv_core::comments::branch_of(i, subject));
        let known = |s: &Shown| Known { uncommitted: s.thread.uncommitted, by_commit: branch.as_ref() != Some(&s.thread.branch) };
        let others: Vec<(u32, Code, Known)> = others.iter().map(|s| (s.thread.id, s.code().clone(), known(s))).collect();
        let ctx = subject.ref_context();
        let shown = self.explicit.is_none().then_some(self.cmp.preset);
        // As a click on each in the bar compares.
        let presets: Vec<(Preset, DiffSpec)> =
            subject.available.iter().filter(|&&p| Some(p) != shown).map(|&p| (p, self.cmp.with_preset(p).fit(&ctx).spec(&ctx))).collect();
        let bases = [(subject.has.remote_base, &subject.revs.remote_base), (subject.has.base, &subject.revs.base)];
        let bases: Vec<String> = bases.into_iter().filter(|(there, _)| *there).map(|(_, base)| base.clone()).collect();
        self.comments.ways.extend(here.into_iter().map(|id| (id, Some(Way::All))));
        if others.is_empty() {
            return;
        }
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let ways = cx.background_executor().spawn(async move { ways_to(&repo, &others, &presets, &bases) }).await;
            crate::pause("ways").await;
            this.update(cx, |this, cx| {
                if this.comments.ways_read == read {
                    this.comments.ways.extend(ways);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes to a comment opened in the list in the diff that has it; Back returns here.
    pub(crate) fn go_its_way(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(Some(way)) = self.comments.ways.get(&id).cloned() else { return };
        let c = &self.comments;
        let last = c.thread(id).and_then(|s| s.thread.messages.last()).map(|m| m.id);
        let Some(message) = c.current_message.filter(|_| c.current == Some(id)).or(last) else { return };
        cx.emit(ReviewEvent::Jump(self.look()));
        match way {
            Way::All => {
                self.select(Selection::All, cx);
                self.comments.show_current = true;
                return self.go_to_message(id, message, cx);
            }
            Way::Preset(p) => self.pick_preset(p, cx),
            Way::Commit(spec) => self.compare_from_here(spec, cx),
        }
        // Once its comments are there.
        self.comments.going = Some((id, message));
    }

    /// The comments were read, and are placed in the diff shown.
    pub(crate) fn comments_came(&mut self, cx: &mut Context<Self>) {
        // Those the diff has aren't held where they were in the list.
        let c = &mut self.comments;
        let in_diff: Vec<u32> = c.opened_here.keys().copied().filter(|id| !c.away.contains(id)).collect();
        for id in in_diff {
            match c.listed_now(id) {
                Some(now) => c.opened_here.insert(id, now),
                None => c.opened_here.remove(&id),
            };
        }
        // Opened again by its user, it is among the open ones.
        if let Some(id) = c.follow_listed.filter(|&id| c.thread(id).is_none_or(|s| s.thread.is_open())) {
            c.follow_listed = None;
            c.hold_open();
            if c.away.contains(&id) && let Some(held) = c.opened_here.get_mut(&id) {
                held.0 = true;
                c.reveal_listed = Some((id, Reveal::Nearest));
                c.unfold_section(true);
            }
        }
        if let Some((id, message)) = self.comments.going {
            let there = self.comments.thread(id).is_some();
            // One known by its commit is there once those are read.
            let answer = self.comments.answer_going;
            if there || !matches!(self.commits, CommitsState::Loading) {
                (self.comments.going, self.comments.answer_going) = (None, None);
            }
            if there {
                self.comments.show_current = true;
                if answer.is_some() {
                    // As from the list: beside a file, the comment's tab comes to the front.
                    self.jump_to_message(id, message, cx);
                    self.comments.answer_going = answer;
                } else {
                    self.go_to_message(id, message, cx);
                }
            }
        }
        self.hold_written(cx);
        self.find_ways(cx);
    }

    // ---- where it is in the list -------------------------------------------------------

    fn parts(&self, s: &Shown, window: &Window, cx: &Context<Self>) -> Parts {
        let width = text_width(cx);
        let id = s.thread.id;
        let (code, no_w) = code_rows(s, width, window);
        let rows: usize = code.iter().map(|r| r.rows).sum();
        let code_h = if rows == 0 { 0. } else { 2. * (hairline_w() + snap(CODE_PAD)) + rows as f32 * ux(CODE_ROW) };
        let text_w = message_w(width + 2. + 2. * PAD_X, PAD_X);
        let foot = self.comments.reply_to(id).map_or(snap(FOOT_H), |d| self.field_rows_h(d, width, window, cx) + snap(FIELD_FOOT_H));
        Parts { code, no_w, code_h, messages: s.thread.messages.iter().map(|m| self.message_h(id, m, text_w, window, cx)).collect(), foot }
    }

    /// How high comment `s` is, opened in the list.
    pub(crate) fn opened_h(&self, s: &Shown, window: &Window, cx: &Context<Self>) -> f32 {
        self.parts(s, window, cx).height()
    }

    /// Where the messages of a comment opened in the list are. None while the list isn't shown.
    pub(crate) fn listed_messages(&self, id: u32, window: &Window, cx: &Context<Self>) -> Option<Listed> {
        if !self.lists_comments(cx) || !self.is_opened_here(id) {
            return None;
        }
        let s = self.comments.thread(id)?;
        let (top, _) = self.listed_at(id)?;
        let parts = self.parts(s, window, cx);
        let mut end = top + hairline_w() + head_h() + parts.code_h;
        let messages = s.thread.messages.iter().zip(&parts.messages).map(|(m, h)| {
            end += h;
            (m.id, end - h, end)
        });
        let messages = messages.collect();
        let (y, view) = self.list_view();
        Some(Listed { messages, from: y + head_h(), till: y + view })
    }

    /// Scrolls the list so that the part of comment `id` that `how` is about is in view, all of the
    /// comment if it fits. Before a frame is laid out.
    pub(crate) fn reveal_in_list(&mut self, id: u32, how: Reveal, window: &Window, cx: &Context<Self>) {
        let Some((top, h)) = self.listed_at(id) else { return };
        let (y, view) = self.list_view();
        let all = (top - CARD_GAP, top + h);
        let part = |r: &Review| {
            let s = r.comments.thread(id).filter(|_| h + CARD_GAP > view)?;
            let spans = r.listed_messages(id, window, cx)?.messages;
            let of = |m: u32| spans.iter().find(|s| s.0 == m).copied();
            let foot = (spans.last()?.2, top + h);
            Some(match how {
                Reveal::Nearest => return None,
                Reveal::Go(m) => {
                    // With its answers not seen yet, from the first; and the buttons under the last.
                    let first = r.first_unseen(id).map_or(m, |new| new.min(m));
                    let last = if r.unseen.contains_key(&id) { s.thread.messages.last()?.id } else { m };
                    let end = if s.thread.messages.last()?.id == last { foot.1 } else { of(last)?.2 };
                    (of(first)?.1 - head_h(), end)
                }
                Reveal::Writing(draft) => match *r.comments.draft(draft)?.on() {
                    DraftOn::Edit { message, .. } => (of(message)?.1 - head_h(), of(message)?.2),
                    _ => (foot.0 - head_h(), foot.1),
                },
            })
        };
        let writing = matches!(how, Reveal::Writing(_));
        let (from, to) = part(self).unwrap_or(all);
        // Of what is too tall, its start; of what is written, its end.
        let to = if writing { y.min(from).max(to - view) } else { y.max(to - view).min(from) };
        self.side_scroll.set_offset(gpui::point(px(0.), px(-to.max(0.))));
    }

    // ---- drawing -----------------------------------------------------------------------

    /// A comment opened in the list, `h` high, `under` of it over the top of the view: its head
    /// stays there meanwhile.
    pub(crate) fn opened_row(&self, card: &Card, h: f32, under: f32, window: &Window, cx: &Context<Self>) -> AnyElement {
        let s = card.s;
        let id = s.thread.id;
        let current = self.comments.current == Some(id);
        let parts = self.parts(s, window, cx);
        let under = under.clamp(0., (h - 2. * hairline_w() - head_h() - parts.foot).max(0.));
        let width = text_width(cx);
        let text_w = message_w(width + 2. + 2. * PAD_X, PAD_X);
        let messages = s.thread.messages.iter().map(|m| {
            let target = MenuTarget::Comment { id, message: Some(m.id) };
            menu_on(div().flex_none(), target, cx).child(self.message(s, m, false, 0., (text_w, PAD_X), cx))
        });
        let messages: Vec<gpui::Div> = messages.collect();
        let body = div()
            .absolute()
            .top(px(under + head_h()))
            .bottom_0()
            .left_0()
            .right_0()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(-under))
                    .left_0()
                    .right_0()
                    .flex()
                    .flex_col()
                    .children(self.code_box(&parts))
                    .children(messages)
                    .child(self.opened_foot(s, parts.foot, width, window, cx)),
            );
        div()
            .size_full()
            .pb(px(CARD_GAP))
            .child(
                menu_on(div(), MenuTarget::Comment { id, message: None }, cx)
                    .debug_selector(move || format!("comment-opened-{id}"))
                    .relative()
                    .size_full()
                    .rounded(px(glass::ROW_RADIUS))
                    .border_1()
                    .border_color(ca(if current { ACTIVE_BORDER } else { GLASS_BUTTON_EDGE }))
                    .bg(ca(LISTED_BG))
                    .overflow_hidden()
                    .child(self.opened_head(card, under, cx))
                    .child(body),
            )
            .into_any_element()
    }

    /// What it is on; a click closes it.
    fn opened_head(&self, card: &Card, under: f32, cx: &Context<Self>) -> AnyElement {
        let s = card.s;
        let id = s.thread.id;
        let became = match s.at.place {
            _ if s.deleted => Some("File deleted"),
            Some(Place::Removed { .. }) => Some("Removed"),
            Some(Place::Lines { changed: true, .. }) => Some("Changed"),
            _ => None,
        };
        let delete = self.delete_asked(&s.thread, cx);
        div()
            .id(eid("comment-close", id as usize))
            .debug_selector(move || format!("comment-close-{id}"))
            .absolute()
            .top(px(under))
            .left_0()
            .right_0()
            .h(px(head_h()))
            .pt(px(PAD_Y))
            .px(px(PAD_X))
            .rounded_t(px(glass::ROW_RADIUS - 1.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(HOVER)))
            // Over what goes under it.
            .when(under > 0., |d| d.border_b_1().border_color(ca(HAIRLINE)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.close_here(id, window, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(px(ux(H_HEAD)))
                    .text_size(tx(SECONDARY))
                    .text_color(c(FG_DIM))
                    .whitespace_nowrap()
                    .child(number_tag(styled(&card.number)))
                    .child(card.place())
                    .child(div().flex_1())
                    .children(became.filter(|_| delete.is_none()).map(|says| tag(says, FG_DIM, NUMBER_BG).debug_selector(move || format!("comment-became-{id}"))))
                    .children(delete)
                    // Where its age was.
                    .child(div().w(px(22.)).mr(px(-4.)).flex_none().flex().justify_center().child(Icon::new(IconName::ChevronDown).size(px(SMALL_ICON)).text_color(c(FG_DIM)))),
            )
            .into_any_element()
    }

    fn code_box(&self, parts: &Parts) -> Option<impl IntoElement + use<>> {
        (!parts.code.is_empty()).then(|| {
            div()
                .debug_selector(|| "listed-code".into())
                .h(px(parts.code_h))
                .flex_none()
                .mx(px(PAD_X))
                .py(px(CODE_PAD))
                .rounded(px(glass::ROW_RADIUS))
                .border_1()
                .border_color(ca(HAIRLINE))
                .bg(c(WINDOW_BG))
                .overflow_hidden()
                .in_code_font()
                .text_size(tx(CODE_TEXT))
                .line_height(px(ux(CODE_ROW)))
                .children(parts.code.iter().map(|&CodeRow { no, ref text, rows, cut }| {
                    let number = div().debug_selector(move || format!("listed-code-no-{no}")).child(no.to_string());
                    // Clamped, a line that has the rows it needs can lose its end: its indentation is
                    // counted in each of them.
                    let text = div().text_color(c(FG_CODE)).when(cut, |d| d.text_ellipsis().line_clamp(rows)).child(text.clone());
                    div()
                        .h(px(rows as f32 * ux(CODE_ROW)))
                        .flex()
                        .child(div().w(px(parts.no_w)).pr(px(CODE_PAD_X)).flex_none().flex().justify_end().text_color(c(FG_LINE_NO)).child(number))
                        .child(div().flex_1().min_w_0().pr(px(CODE_PAD_X)).child(text))
                }))
        })
    }

    /// Answer it, resolve it, or see it in its diff; while an answer is written, that.
    fn opened_foot(&self, s: &Shown, h: f32, width: f32, window: &Window, cx: &Context<Self>) -> AnyElement {
        let id = s.thread.id;
        let foot = div().h(px(h)).flex_none().px(px(PAD_X));
        if let Some(d) = self.comments.reply_to(id) {
            let buttons = div().h(px(FIELD_FOOT_H)).flex().items_center().justify_end().gap(px(8.)).children(self.draft_buttons(d, "Reply", cx));
            return foot.child(self.field(d, width, cx)).child(buttons).into_any_element();
        }
        let open = s.thread.is_open();
        let toggle = if open { "Resolve" } else { "Reopen" };
        let way = self.comments.ways.get(&id).and_then(Option::as_ref).map(|way| {
            let says = way.says();
            let arrow = app_icon("arrow-right").size(px(ux(SMALL_ICON)));
            // Its button's space, text and arrow, beside the other two; else the arrow alone.
            let wide = |says: &str| f32::from(crate::ui::text_width(says.to_owned(), gpui::font(ui_font()), tx(TEXT), window));
            let button = |says: &str| wide(says) + 2. * 12. + 2.;
            let named = wide(&says) + 6. + ux(14.) + 2. * 8. + 2.;
            let fits = button("Reply") + button(toggle) + 2. * BUTTON_GAP + named <= width + 6.;
            let named = quiet_button(eid("comment-way", id as usize), says.clone()).px(px(8.)).mr(px(-6.));
            let button = if fits { named.child(arrow) } else { icon_button(eid("comment-way", id as usize), arrow) };
            let says = if *way == Way::All { "all changes".into() } else { says };
            button.debug_selector(move || format!("comment-way-{id}")).tip(format!("Show in {says}")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_its_way(id, cx)))
        });
        foot.flex()
            .items_start()
            .gap(px(BUTTON_GAP))
            .child(
                text_button(eid("comment-reply", id as usize), "Reply")
                    .debug_selector(move || format!("comment-reply-{id}"))
                    .tip_keys("Reply", Some("C"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.reply_to_comment(id, window, cx))),
            )
            .child(
                text_button(eid("comment-toggle", id as usize), toggle)
                    .debug_selector(move || format!("comment-toggle-{id}"))
                    .tip_keys(toggle, Some("⇧C"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| if open { this.be_done_with(id, cx) } else { this.reopen_comment(id, cx) })),
            )
            .child(div().flex_1())
            .children(way)
            .when(!self.comments.ways.contains_key(&id) && self.subject.is_some(), |d| {
                d.child(div().h(px(crate::ui::CONTROL_H)).flex().items_center().child(crate::ui::later(format!("comment-way-loading-{id}"), crate::ui::spinner())))
            })
            .into_any_element()
    }
}

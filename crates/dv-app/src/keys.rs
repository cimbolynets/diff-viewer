//! ?: all the keys.

use crate::actions::{Dismiss, ShowKeys};
use crate::popup;
use crate::review::kbd;
use crate::smooth::Smooth;
use crate::theme::*;
use crate::{glass, ui};
use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};

/// What they do, and the keys; of several, any does.
type Key = (&'static str, &'static [&'static str]);
type Group = (&'static str, &'static [Key]);

const COLUMNS: [&[Group]; 2] = [
    &[
        (
            "Go to",
            &[
                ("File", &["⌘P"]),
                ("All files", &["⇧⌘E"]),
                ("Revision of a file", &["⌘L"]),
                ("Line", &["⌃G"]),
                ("Next, previous hunk", &["J K", "F7 ⇧F7"]),
                ("Next, previous file", &["⇧J ⇧K"]),
                ("Next, previous comment", &["M ⇧M"]),
                ("Next, previous new message", &["U ⇧U"]),
                ("Definition", &["D", "F12"]),
                ("References", &["R", "⇧F12"]),
                ("Back, forward", &["⌘[ ⌘]", "⌃- ⌃⇧-"]),
            ],
        ),
        (
            "Search",
            &[
                ("In the file", &["⌘F"]),
                ("In the diff", &["⇧⌘F"]),
                ("In the repository", &["⇧R"]),
                ("Next, previous match", &["N ⇧N", "⌘G ⇧⌘G"]),
            ],
        ),
        (
            "Compare",
            &[
                ("Presets", &["⌥1–⌥5"]),
                ("Options", &["⌘L"]),
                ("Previous, next commit", &["⌥↑ ⌥↓"]),
                ("Fetch", &["⌘R"]),
            ],
        ),
        (
            "Selection and file",
            &[("Comment, reply", &["C"]), ("Resolve, reopen", &["⇧C"]), ("Open in editor", &["⌘E"]), ("Copy path", &["⌥⌘C"]), ("Copy relative path", &["⌥⇧⌘C"])],
        ),
    ],
    &[
        (
            "View",
            &[
                ("Fold file", &["F"]),
                ("Fold all files", &["⇧F"]),
                ("Mark viewed", &["V"]),
                ("Next not viewed", &["⇧V"]),
                ("New since viewed", &["⌥V"]),
                ("Preview Markdown", &["P"]),
                ("Split or unified", &["S"]),
                ("Word wrap", &["⌥Z"]),
                ("Text size", &["⌘+ ⌘− ⌘0"]),
                ("Files, commits, comments", &["⌃1–⌃3"]),
                ("Side panel", &["⌘B"]),
                ("Workspace sidebar", &["⌥⌘B"]),
            ],
        ),
        (
            "Tabs",
            &[
                ("Go to tab", &["⌘1–⌘9"]),
                ("Next, previous tab", &["⌃⇥ ⌃⇧⇥", "⇧⌘] ⇧⌘["]),
                ("New, close", &["⌘T ⌘W"]),
                ("Reopen closed", &["⇧⌘T"]),
                ("Switch branch or worktree", &["⌘K"]),
            ],
        ),
        ("App", &[("Commands", &["⇧⌘P"]), ("Add repository", &["⌘O"]), ("Settings", &["⌘,"]), ("Keys", &["?"])]),
    ],
];

const ROW_H: f32 = 26.;
/// Over a group's name.
const GROUP_GAP: f32 = 10.;

pub struct Keys {
    focus: FocusHandle,
    scroll: ScrollHandle,
    wheel_input: Smooth,
}

pub struct Closed;

impl EventEmitter<Closed> for Keys {}

impl Focusable for Keys {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Keys {
    pub fn new(cx: &mut Context<Self>) -> Keys {
        Keys { focus: cx.focus_handle(), scroll: ScrollHandle::new(), wheel_input: Default::default() }
    }
}

fn group((name, keys): &Group) -> impl IntoElement + use<> {
    let line = || div().h(px(ux(ROW_H))).flex().items_center().gap(px(4.)).whitespace_nowrap();
    div().child(line().mt(px(GROUP_GAP)).child(ui::heading(*name))).children(
        keys.iter().map(|(does, keys)| line().child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(*does)).children(keys.iter().map(|k| kbd(k)))),
    )
}

impl Render for Keys {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::smooth::apply(&mut self.wheel_input, &self.scroll, window);
        let columns = div().flex().gap(px(36.)).px(px(16.)).pb(px(14.)).children(COLUMNS.map(|groups| div().flex_1().min_w_0().children(groups.iter().map(group))));
        let top = TITLE_BAR_H + popup::TOP;
        let room = f32::from(window.viewport_size().height) - top - popup::TOP;
        let panel = glass::popover(
            popup::frame("keys", popup::WIDTH)
                .mt(px(top))
                .max_h(px(room))
                .track_focus(&self.focus)
                .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(Closed)))
                .on_action(cx.listener(|_, _: &ShowKeys, _, cx| cx.emit(Closed)))
                .child(
                    div()
                        .h(px(ux(42.)))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(16.))
                        .border_b_1()
                        .border_color(ca(HAIRLINE))
                        .text_size(tx(TITLE))
                        .child(div().flex_1().child("Keys"))
                        .child(kbd("esc")),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(
                            div()
                                .id("keys-list")
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .child(crate::smooth::content(div(), cx, |v: &mut Self| Some(&mut v.wheel_input)).child(columns)),
                        )
                        .child(ui::scrollbar("keys-list", &self.scroll)),
                ),
        );
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .child(div().id("keys-backdrop").absolute().inset_0().on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(Closed))))
            .child(panel)
    }
}

/// The keystrokes that `keys`, as they are shown, stand for.
#[cfg(test)]
pub fn keystrokes(keys: &str) -> Vec<gpui::Keystroke> {
    let one = |shown: &str| {
        let (mut cmd, mut alt, mut ctrl, mut shift) = (false, false, false, false);
        let mut rest = shown;
        loop {
            let mut chars = rest.chars();
            let on = match chars.next().expect("a key") {
                '⌘' => &mut cmd,
                '⌥' => &mut alt,
                '⌃' => &mut ctrl,
                '⇧' => &mut shift,
                _ => break,
            };
            *on = true;
            rest = chars.as_str();
        }
        let key = match rest {
            "⇥" => "tab".to_owned(),
            "↑" => "up".to_owned(),
            "↓" => "down".to_owned(),
            "−" => "-".to_owned(),
            k => k.to_lowercase(),
        };
        // As macOS has it: shift is part of any character but a letter.
        let key = match key.as_str() {
            "[" if shift => "{".to_owned(),
            "]" if shift => "}".to_owned(),
            "-" if shift => "_".to_owned(),
            _ => key,
        };
        shift &= !matches!(key.as_str(), "{" | "}" | "_");
        gpui::Keystroke { modifiers: gpui::Modifiers { control: ctrl, alt, shift, platform: cmd, function: false }, key, key_char: None }
    };
    keys.split(' ')
        .flat_map(|part| match part.split_once('–') {
            Some((from, to)) => {
                let digit = |s: &str| s.chars().last().unwrap().to_digit(10).unwrap();
                let stem = &from[..from.len() - 1];
                (digit(from)..=digit(to)).map(|d| one(&format!("{stem}{d}"))).collect()
            }
            None => vec![one(part)],
        })
        .collect()
}

#[cfg(test)]
pub fn all() -> impl Iterator<Item = &'static str> {
    COLUMNS.into_iter().flatten().flat_map(|(_, keys)| keys.iter()).flat_map(|(_, keys)| keys.iter().copied())
}

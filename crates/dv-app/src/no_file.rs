//! The viewer of a file's tab without one: before a file is chosen, where it will be and how to get
//! to one; or in a revision that doesn't have it.

use crate::actions::{FocusSearch, GoToFile};
use crate::diff_pane::file_card;
use crate::review::kbd;
use crate::ruler::ruler_space;
use crate::theme::*;
use crate::ui::quiet_button;
use gpui::{
    Action, ClickEvent, FontWeight, Image, ImageFormat, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};
use std::sync::Arc;

/// A tree with a file picked, and the file: its colours are in it by their names.
const PICTURE: &str = include_str!("../assets/choose-a-file.svg");
const PICTURE_W: f32 = 460.;
const PICTURE_H: f32 = 280.;

/// The picture, in the theme in effect.
fn picture() -> Arc<Image> {
    let svg = picture_colors().iter().fold(PICTURE.to_owned(), |svg, (name, color)| svg.replace(&format!("{{{name}}}"), color));
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
}

/// Where the lines of a file would be, as large as its card, when there are none.
pub fn no_lines(says: impl Into<SharedString>) -> impl IntoElement {
    let card = file_card(div()).debug_selector(|| "no-lines".into()).flex_1().min_w_0().flex().items_center().justify_center();
    div().size_full().flex().child(card.text_color(c(FG_DIM)).child(says.into())).child(ruler_space())
}

/// As large as the card of a file, which takes its place.
pub fn no_file() -> impl IntoElement {
    let way = |id: &'static str, keys: &'static str, says: &'static str, action: fn() -> Box<dyn Action>| {
        quiet_button(id, div().flex().items_center().gap(px(7.)).child(kbd(keys)).child(says))
            .debug_selector(move || id.into())
            .on_click(move |_: &ClickEvent, window, cx| window.dispatch_action(action(), cx))
    };
    let card = file_card(div())
        .debug_selector(|| "no-file".into())
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(16.))
        // Seen as the middle, with the words under the picture.
        .pb(px(28.))
        .overflow_hidden()
        .child(img(picture()).w(px(PICTURE_W)).max_w_full().h(px(PICTURE_H)).min_h_0().flex_shrink(1.).object_fit(ObjectFit::Contain))
        .child(div().flex_none().mt(px(4.)).text_size(tx(HEADLINE)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child("Choose a file"))
        .child(
            div()
                .flex_none()
                .mt(px(8.))
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(6.))
                .child(way("no-file-go", "⌘P", "Go to file", || Box::new(GoToFile)))
                .child(way("no-file-search", "⇧⌘F", "Search repository", || Box::new(FocusSearch))),
        );
    div().size_full().flex().child(card).child(ruler_space())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_of_the_picture_is_filled_in() {
        let svg = String::from_utf8(picture().bytes().to_vec()).unwrap();
        assert!(!svg.contains(['{', '}']), "{}", svg.lines().find(|l| l.contains(['{', '}'])).unwrap_or_default());
        assert!(picture_colors().iter().all(|(name, _)| PICTURE.contains(&format!("{{{name}}}"))));
        assert!(PICTURE.contains(&format!("width=\"{PICTURE_W}\" height=\"{PICTURE_H}\"")));
    }
}

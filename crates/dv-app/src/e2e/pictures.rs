//! Picture files: both versions of one in the diff, and whole in a tab of its own.

use super::explorer::{open_file, version};
use super::*;
use dv_core::RowKind;
use gpui::{Bounds, Modifiers, MouseButton, Pixels, point};

/// A picture `w` by `h`, of one colour.
fn png(w: u32, h: u32, shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([shade, 0, 0, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn svg(color: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"60\">\n  <rect width=\"100\" height=\"60\" fill=\"{color}\"/>\n</svg>\n")
}

/// A repository with `old` files on `main`, and `new` ones on `feature`: by path, without those that aren't
/// there.
fn repo(old: &[(&str, Vec<u8>)], new: &[(&str, Vec<u8>)]) -> Fixture {
    let repo = Fixture::new(&[("x", "1".into(), "2".into())]);
    git(&repo.path, &["checkout", "-q", "main"]);
    let commit = |files: &[(&str, Vec<u8>)]| {
        for (name, bytes) in files {
            let path = repo.path.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        git(&repo.path, &["add", "-A"]);
        git(&repo.path, &["commit", "-q", "--allow-empty", "-m", "files"]);
    };
    commit(old);
    git(&repo.path, &["checkout", "-q", "-B", "feature"]);
    for (name, _) in old.iter().filter(|(name, _)| new.iter().all(|n| n.0 != *name)) {
        std::fs::remove_file(repo.path.join(name)).unwrap();
    }
    commit(new);
    repo
}

/// 30 changed pictures: more than are read before a diff is shown, if there is no time for them.
pub(super) fn many() -> Fixture {
    let names: Vec<String> = (10..40).map(|i| format!("{i}.png")).collect();
    let files = |shade: u8| -> Vec<(&str, Vec<u8>)> { names.iter().map(|n| (n.as_str(), png(300, 200, shade))).collect() };
    repo(&files(1), &files(2))
}

fn bounds(cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
    shown(cx, name).unwrap_or_else(|| panic!("no {name}"))
}

fn shown(cx: &mut VisualTestContext, name: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

fn size_of(cx: &mut VisualTestContext, name: &str) -> (f32, f32) {
    let b = bounds(cx, name);
    (f32::from(b.size.width).round(), f32::from(b.size.height).round())
}

fn drag(cx: &mut VisualTestContext, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    // A drag begins once the pointer is a little away.
    cx.simulate_mouse_move(from + (to - from) * 0.5, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

/// The kinds of the rows of `path`.
fn rows(r: &Review, path: &str) -> Vec<RowKind> {
    let doc = r.shown.doc.as_ref().unwrap();
    crate::diff_pane::file_span(doc, file_index(r, path)).map(|row| doc.rows[row].kind).collect()
}

#[gpui::test]
fn both_versions_are_side_by_side_at_one_scale(cx: &mut TestAppContext) {
    let repo = repo(&[("a.png", png(1000, 500, 1))], &[("a.png", png(2000, 500, 2))]);
    let (ws, cx) = open(cx, &repo.path);
    let (old, new) = (size_of(cx, "picture-0-0"), size_of(cx, "picture-0-1"));
    assert!((new.0 - 2. * old.0).abs() <= 1. && (new.1 - old.1).abs() <= 1., "{old:?} {new:?}");
    assert!(bounds(cx, "picture-0-0").right() < bounds(cx, "picture-0-1").left());
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(rows(r, "a.png"), [RowKind::FileHeader, RowKind::Read]);
        let says = r.shown.previews.read[&0].says_of_picture();
        assert!(says[0].as_ref().unwrap().starts_with("1000 × 500 · ") && says[1].as_ref().unwrap().starts_with("2000 × 500 · "), "{says:?}");
    });
}

#[gpui::test]
fn a_small_picture_isnt_drawn_larger(cx: &mut TestAppContext) {
    let repo = repo(&[("a.png", png(16, 16, 1))], &[("a.png", png(24, 16, 2))]);
    let (_ws, cx) = open(cx, &repo.path);
    assert_eq!((size_of(cx, "picture-0-0"), size_of(cx, "picture-0-1")), ((16., 16.), (24., 16.)));
}

#[gpui::test]
fn one_that_was_added_or_deleted_is_there_alone(cx: &mut TestAppContext) {
    let repo = repo(&[("gone.png", png(300, 100, 1))], &[("new.png", png(200, 100, 2))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let (gone, new) = review.update(cx, |r, cx| {
        let files = (file_index(r, "gone.png"), file_index(r, "new.png"));
        r.toggle_fold(files.0, cx);
        files
    });
    cx.run_until_parked();
    assert_eq!((size_of(cx, &format!("picture-{gone}-0")), size_of(cx, &format!("picture-{new}-1"))), ((300., 100.), (200., 100.)));
    for nothing in [format!("picture-{gone}-1"), format!("picture-{new}-0"), format!("ways-{gone}-Swipe"), format!("ways-{new}-Swipe")] {
        assert!(shown(cx, &nothing).is_none(), "{nothing}");
    }
}

#[gpui::test]
fn swiped_the_versions_are_over_one_another(cx: &mut TestAppContext) {
    let repo = repo(&[("a.png", png(600, 300, 1)), ("b.png", png(600, 300, 1))], &[("a.png", png(600, 300, 2)), ("b.png", png(600, 300, 2))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let header = bounds(cx, "ways-0-Swipe");
    click(cx, "ways-0-Swipe");
    assert_eq!(bounds(cx, "ways-0-Swipe"), header, "what is in the header stays where it is");
    assert_eq!(size_of(cx, "swipe-0"), (600., 300.));
    assert!(shown(cx, "swipe-1").is_none() && shown(cx, "picture-0-0").is_none());
    let at = bounds(cx, "swipe-0");
    let line = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.swipe_line(0));
    assert_eq!(line(cx), 0.5);
    cx.simulate_click(point(at.left() + px(150.), at.center().y), Modifiers::default());
    assert_eq!(line(cx), 0.25);
    drag(cx, point(at.left() + px(150.), at.center().y), point(at.left() + px(450.), at.top() - px(20.)));
    assert_eq!(line(cx), 0.75);
    drag(cx, point(at.left() + px(450.), at.center().y), point(at.right() + px(90.), at.center().y));
    assert_eq!(line(cx), 1., "no further than the edge");
    click(cx, "ways-0-Side by side");
    assert!(shown(cx, "swipe-0").is_none() && shown(cx, "picture-0-0").is_some());
}

#[gpui::test]
fn what_isnt_a_picture_is_binary(cx: &mut TestAppContext) {
    let repo = repo(&[("a.png", b"no\0".to_vec()), ("half.png", png(80, 40, 1))], &[("a.png", b"none\0".to_vec()), ("half.png", b"none\0".to_vec()), ("a.bin", png(3, 3, 1))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| {
        for path in ["a.png", "a.bin"] {
            assert_eq!(rows(r, path), [RowKind::FileHeader, RowKind::Card], "{path}");
            assert!(!r.opens_whole(file_index(r, path)));
        }
        assert_eq!(rows(r, "half.png"), [RowKind::FileHeader, RowKind::Read], "one of its versions is");
    });
    let half = review.read_with(cx, |r, _| file_index(r, "half.png"));
    assert!(shown(cx, &format!("ways-{half}-Swipe")).is_none(), "with nothing to swipe to");
    let tab = open_file(&ws, cx, "a.png", version(Some("feature")));
    tab.read_with(cx, |r, _| assert!(matches!(&r.state, crate::review::LoadState::Failed(e) if e == "Binary file")));
}

#[gpui::test]
fn an_svg_is_shown_by_its_lines_until_asked_for(cx: &mut TestAppContext) {
    let repo = repo(&[("a.svg", svg("red").into())], &[("a.svg", svg("blue").into())]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    focus_diff(&review, cx);
    let lines = review.read_with(cx, |r, _| rows(r, "a.svg"));
    assert!(lines.contains(&RowKind::Line));
    cx.press("p");
    review.read_with(cx, |r, _| assert_eq!(rows(r, "a.svg"), [RowKind::FileHeader, RowKind::Read]));
    assert_eq!((size_of(cx, "picture-0-0"), size_of(cx, "picture-0-1")), ((100., 60.), (100., 60.)));
    // Whole, it is shown as it was in the diff.
    review.update(cx, |r, cx| r.open_file(0, None, cx));
    cx.run_until_parked();
    assert_eq!(size_of(cx, "picture-whole"), (100., 60.));
    cx.press("p");
    active(&ws, cx).read_with(cx, |r, _| assert!(rows(r, "a.svg").contains(&RowKind::Line)));
    ws.update_in(cx, |ws, window, cx| ws.activate(0, window, cx));
    cx.press("p");
    review.read_with(cx, |r, _| assert_eq!(rows(r, "a.svg"), lines));
}

#[gpui::test]
fn a_picture_fills_a_tab_of_its_own(cx: &mut TestAppContext) {
    let repo = repo(&[("a.png", png(3000, 2000, 1))], &[("a.png", png(3000, 2000, 2))]);
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "a.png", version(Some("feature")));
    let room = tab.read_with(cx, |r, _| (r.row_w(), r.viewport_height()));
    let fits = size_of(cx, "picture-whole");
    assert!((fits.0 / fits.1 - 1.5).abs() < 0.01 && fits.0 <= room.0 - 47. && fits.1 <= room.1 - 47., "{fits:?} in {room:?}");
    tab.read_with(cx, |r, _| assert_eq!((r.max_scroll(), r.picture_max_x()), (0., 0.)));

    let (fit, size) = (bounds(cx, "picture-fit"), bounds(cx, "picture-size"));
    click(cx, "picture-full");
    assert_eq!((bounds(cx, "picture-fit"), bounds(cx, "picture-size")), (fit, size));
    assert_eq!(size_of(cx, "picture-whole"), (3000., 2000.));
    let at = |cx: &mut VisualTestContext| tab.read_with(cx, |r, _| (r.file_x(0), r.scroll_y()));
    let middle = at(cx);
    tab.read_with(cx, |r, _| assert_eq!(middle, (r.picture_max_x() / 2., r.max_scroll() / 2.)));
    // It goes along with the pointer.
    let from = tab.read_with(cx, |r, _| r.diff_scroll.bounds().center());
    drag(cx, from, from + point(px(-100.), px(60.)));
    assert_eq!(at(cx), (middle.0 + 100., middle.1 - 60.));
    click(cx, "picture-fit");
    assert_eq!((size_of(cx, "picture-whole"), at(cx)), (fits, (0., 0.)));
}

#[gpui::test]
fn read_again_the_same_pictures_stay_and_others_take_their_place(cx: &mut TestAppContext) {
    let repo = repo(&[("a.png", png(300, 200, 1)), ("b.png", png(300, 200, 1))], &[("a.png", png(300, 200, 2)), ("b.png", png(300, 200, 2))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let drawn = |r: &Review| r.shown.previews.pictures_shown(true);
    let widths = |r: &Review| [0, 1].map(|f| r.shown.previews.read[&f].drawn_widths());
    let (before, all) = review.read_with(cx, |r, _| (drawn(r), widths(r)));
    assert_eq!(all, [[Some(300); 2]; 2]);
    std::fs::write(repo.path.join("b.png"), png(300, 100, 3)).unwrap();
    git(&repo.path, &["commit", "-q", "-a", "-m", "another"]);
    refresh(&review, cx);
    let (after, all) = review.read_with(cx, |r, _| (drawn(r), widths(r)));
    assert_eq!(all, [[Some(300); 2]; 2]);
    assert_eq!(after.difference(&before).count(), 1, "the one that is new");
    assert_eq!(size_of(cx, "picture-1-1"), (300., 100.));

    let tab = open_file(&ws, cx, "b.png", version(None));
    assert_eq!(size_of(cx, "picture-whole"), (300., 100.));
    std::fs::write(repo.path.join("b.png"), png(200, 100, 4)).unwrap();
    refresh(&tab, cx);
    assert_eq!(size_of(cx, "picture-whole"), (200., 100.));
}

#[gpui::test]
fn a_diff_doesnt_wait_for_all_of_its_pictures(cx: &mut TestAppContext) {
    let repo = many();
    crate::previews::NO_TIME.set(true);
    let held = hold("preview");
    let (ws, cx) = open(cx, &repo.path);
    crate::previews::NO_TIME.set(false);
    let review = active(&ws, cx);
    let read = |r: &Review| r.shown.previews.read.len();
    let first = review.read_with(cx, |r, _| read(r));
    assert!((1..30).contains(&first), "{first}");
    scroll_to(&review, cx, |r| r.max_scroll() / 2.);
    let file = review.read_with(cx, |r, _| r.current_file().unwrap());
    let top = |r: &Review| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file] as usize) - r.scroll_y();
    let was = review.read_with(cx, |r, _| top(r));
    release(held, cx);
    review.read_with(cx, |r, _| {
        assert_eq!(read(r), 30);
        assert_eq!((r.current_file(), top(r).round()), (Some(file), was.round()), "the file looked at is where it was");
    });
}

#[gpui::test]
fn one_that_moves_plays_while_it_is_in_view(cx: &mut TestAppContext) {
    let frame = |shade: u8| image::Frame::from_parts(image::RgbaImage::from_pixel(60, 40, image::Rgba([shade, 0, 0, 255])), 0, 0, image::Delay::from_numer_denom_ms(50, 1));
    let mut gif = Vec::new();
    image::codecs::gif::GifEncoder::new(&mut gif).encode_frames((0..4).map(|i| frame(i * 60))).unwrap();
    let mut files = vec![("a.gif", gif)];
    files.extend(["b.png", "c.png", "d.png", "e.png"].map(|n| (n, png(600, 500, 1))));
    let repo = repo(&[], &files);
    // Its moments come from a thread of their own, whenever that has one.
    cx.executor().allow_parking();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let moment = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.previews.read[&0].drawn_of_picture());
    let changes = |cx: &mut VisualTestContext| {
        let was = moment(cx);
        (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            cx.executor().advance_clock(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            moment(cx) != was
        })
    };
    assert!(changes(cx) && changes(cx));
    scroll_to(&review, cx, |r| r.max_scroll());
    cx.executor().advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    assert!(!changes(cx), "out of view");
    scroll_to(&review, cx, |_| 0.);
    assert!(changes(cx));
    // Each moment that isn't drawn would take its memory until the window is.
    crate::previews::NOT_DRAWN.set(true);
    for _ in 0..8 {
        changes(cx);
    }
    let gone = review.read_with(cx, |r, _| r.previews.gone());
    crate::previews::NOT_DRAWN.set(false);
    assert!(gone <= 1, "{gone} kept");
    review.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(changes(cx) && changes(cx), "it goes on once it is drawn");
}

#[gpui::test]
fn one_gone_back_to_plays_once(cx: &mut TestAppContext) {
    let frame = |shade: u8| image::Frame::from_parts(image::RgbaImage::from_pixel(60, 40, image::Rgba([shade, 0, 0, 255])), 0, 0, image::Delay::from_numer_denom_ms(60_000, 1));
    let mut gif = Vec::new();
    image::codecs::gif::GifEncoder::new(&mut gif).encode_frames((0..4).map(|i| frame(i * 60))).unwrap();
    let mut files = vec![("a.gif", gif)];
    files.extend(["b.png", "c.png", "d.png", "e.png"].map(|n| (n, png(600, 500, 1))));
    let repo = repo(&[], &files);
    // Its moments come from a thread of their own, whenever that has one.
    cx.executor().allow_parking();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let held = |cx: &mut VisualTestContext| review.read_with(cx, |r, _| r.shown.previews.read[&0].held());
    // What plays it ends on a thread of its own.
    let settles = |cx: &mut VisualTestContext, want: usize| (0..200).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
        held(cx) == want
    });
    let once = held(cx);
    for _ in 0..3 {
        scroll_to(&review, cx, |r| r.max_scroll());
        scroll_to(&review, cx, |_| 0.);
    }
    assert!(settles(cx, once), "{} instead of {once}", held(cx));
}

#[gpui::test]
fn copies_of_a_picture_are_all_drawn(cx: &mut TestAppContext) {
    let one = png(300, 200, 2);
    let repo = repo(&[("c.png", png(300, 200, 1))], &[("a.png", one.clone()), ("b.png", one.clone()), ("c.png", one.clone())]);
    let check = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        active(ws, cx).read_with(cx, |r, _| {
            let drawn: Vec<_> = (0..3).map(|f| r.shown.previews.read[&f].drawn_widths()).collect();
            assert_eq!(drawn, [[None, Some(300)], [None, Some(300)], [Some(300), Some(300)]]);
        });
    };
    let (ws, cx) = open(cx, &repo.path);
    check(&ws, cx);
    // On disk, each is a file of its own.
    git(&repo.path, &["reset", "-q", "--soft", "main"]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("main", false));
    check(&ws, cx);
}

#[gpui::test]
fn in_a_window_made_wider_a_picture_goes_on_to_its_right_edge(cx: &mut TestAppContext) {
    let repo = repo(&[], &[("a.png", png(3000, 300, 1))]);
    let state = repo.path.join(".git/dv-state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("settings.json"), r#"{"word_wrap":true}"#).unwrap();
    let (ws, cx) = open(cx, &repo.path);
    let tab = open_file(&ws, cx, "a.png", version(None));
    click(cx, "picture-full");
    let x = |cx: &mut VisualTestContext| tab.read_with(cx, |r, _| (r.file_x(0), r.picture_max_x()));
    tab.update(cx, |r, cx| {
        r.set_file_x(0, 1e6);
        cx.notify();
    });
    cx.run_until_parked();
    let (at, most) = x(cx);
    assert!(at == most && at > 0.);
    cx.simulate_resize(size(px(1900.), px(900.)));
    cx.run_until_parked();
    let (at, less) = x(cx);
    assert!(at == less && less < most, "{at} of {less}");
}

#[gpui::test]
fn in_a_window_made_wider_what_is_at_the_top_stays_there(cx: &mut TestAppContext) {
    let files = |shade: u8| [("a.png", png(900, 500, shade)), ("b.png", png(900, 500, shade)), ("c.txt", format!("{shade}\n").repeat(40).into_bytes())];
    let repo = repo(&files(1), &files(2));
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Where the header of a file is, from the top of the view.
    let at = |cx: &mut VisualTestContext, file: usize| {
        review.read_with(cx, |r, _| {
            let row = r.shown.doc.as_ref().unwrap().file_rows[file] as usize;
            (r.current_file(), r.shown.layout.top(row) - r.scroll_y(), r.shown.layout.height(row + 1))
        })
    };
    let resize = |cx: &mut VisualTestContext, w: f32| {
        cx.simulate_resize(size(px(w), px(900.)));
        cx.run_until_parked();
    };
    let mut high = Vec::new();
    for (file, widths) in [(0, [1000., 1900., 1200.]), (1, [1900., 1000., 1440.])] {
        review.update(cx, |r, cx| r.go_to_file(file, cx));
        cx.run_until_parked();
        for w in widths {
            resize(cx, w);
            let (current, y, h) = at(cx, file);
            assert_eq!((current, y), (Some(file), 0.), "{w}");
            high.push(h);
        }
    }
    assert!(high[1] > high[0] + 50., "the pictures follow the width: {high:?}");
}

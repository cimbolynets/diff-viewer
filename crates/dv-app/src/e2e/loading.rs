//! What takes long says so where it will show, not at once, and not once it is over.

use super::comments::{comment_on, leave, repo, threads};
use super::explorer::{open_file, version};
use super::settings::go_to;
use super::*;
use crate::language_servers::{self as servers, Found, State};
use crate::review::LoadState;
use crate::settings::Section;
use dv_core::comments::Side;
use dv_core::compare::Preset;
use dv_navigation::servers::Known;
use std::time::Duration;

fn shows(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.debug_bounds(Box::leak(name.to_owned().into_boxed_str())).is_some()
}

fn wait(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// `name` shows while what is `held` isn't done.
fn says(cx: &mut VisualTestContext, name: &str, held: oneshot::Sender<()>) {
    cx.run_until_parked();
    wait(cx, 150);
    assert!(!shows(cx, name), "{name} would only flash");
    wait(cx, 100);
    assert!(shows(cx, name), "{name} isn't said");
    release(held, cx);
    assert!(!shows(cx, name), "{name} is over");
}

#[gpui::test]
fn files_to_go_to(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, cx) = open(cx, &repo.path);
    let held = hold("palette-files");
    cx.press("cmd-p");
    cx.simulate_input("nowhere");
    cx.run_until_parked();
    assert!(!shows(cx, "palette-nothing"), "it isn't known yet");
    says(cx, "palette-loading", held);
    assert!(shows(cx, "palette-nothing"));
}

#[gpui::test]
fn the_files_of_a_version(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let held = hold("explorer");
    open_file(&ws, cx, "src/a.ts", version(Some("feature")));
    // The tab before it is shown until then.
    cx.executor().advance_clock(crate::entrance::HOLD);
    says(cx, "explorer-loading", held);
}

#[gpui::test]
fn comments(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let held = hold("read-comments");
    let (_ws, cx) = open(cx, &repo.path);
    click(cx, "panel-comments");
    says(cx, "comments-loading", held);
}

#[gpui::test]
fn the_first_results_of_a_search(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).update(cx, |r, cx| r.toggle_search_opt(|o| o.regex = true, cx));
    cx.press("cmd-shift-f");
    let held = hold("search");
    cx.simulate_input("n");
    says(cx, "results-loading", held);
}

#[gpui::test]
fn a_picture_of_the_diff(cx: &mut TestAppContext) {
    let repo = super::pictures::many();
    crate::previews::NO_TIME.set(true);
    let held = hold("preview");
    let (ws, cx) = open(cx, &repo.path);
    crate::previews::NO_TIME.set(false);
    let review = active(&ws, cx);
    scroll_to(&review, cx, |r| r.max_scroll());
    says(cx, "picture-reading-29", held);
}

/// In the side panel it is where the line over a list is, as far under what is over it in all of them, and
/// what turns is under the icon of the search field.
#[gpui::test]
fn it_is_in_line_with_what_is_around_it(cx: &mut TestAppContext) {
    let repo = repo();
    leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (comments, commits) = (hold("read-comments"), hold("commits"));
    let (ws, cx) = open(cx, &repo.path);
    let at = |cx: &mut VisualTestContext, name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}"));
    // How far its middle is from the lower end of `over`.
    let under = |cx: &mut VisualTestContext, name: &'static str, over: &'static str| f32::from(at(cx, name).center().y - at(cx, over).bottom());
    let icon = f32::from(at(cx, "search-field").left()) + 14.;
    let turns = |cx: &mut VisualTestContext, name: &'static str| f32::from(at(cx, name).left()) + 7.;

    click(cx, "panel-comments");
    wait(cx, 250);
    let gap = under(cx, "comments-loading", "panel-tabs");
    assert_eq!(turns(cx, "comments-loading"), icon);
    release(comments, cx);
    click(cx, "panel-commits");
    wait(cx, 250);
    assert_eq!((under(cx, "commits-loading", "search-field"), turns(cx, "commits-loading")), (gap, icon));
    release(commits, cx);
    assert_eq!(under(cx, "commits-summary", "search-field"), gap);

    click(cx, "panel-files");
    active(&ws, cx).update(cx, |r, cx| r.toggle_search_opt(|o| o.regex = true, cx));
    cx.press("cmd-shift-f");
    let held = hold("search");
    cx.simulate_input("n");
    wait(cx, 250);
    assert_eq!((under(cx, "results-loading", "prev-match"), turns(cx, "results-loading")), (gap, icon));
    release(held, cx);

    let held = hold("explorer");
    open_file(&ws, cx, "src/a.ts", version(Some("feature")));
    cx.executor().advance_clock(crate::entrance::HOLD);
    wait(cx, 250);
    assert_eq!((under(cx, "explorer-loading", "search-field"), turns(cx, "explorer-loading")), (gap, icon));
    release(held, cx);
    assert_eq!(under(cx, "explorer-line", "search-field"), gap);
}

/// A count stays while the next is looked for, unless that takes long.
#[gpui::test]
fn a_count_doesnt_flash(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;
    struct Counts(Option<gpui::SharedString>, Rc<RefCell<String>>);
    impl gpui::Render for Counts {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let said = crate::ui::said("said", self.0.clone(), || "…".into(), window, cx);
            *self.1.borrow_mut() = said.to_string();
            gpui::div()
        }
    }
    let shown = Rc::new(RefCell::new(String::new()));
    let (counts, cx) = cx.add_window_view({
        let shown = shown.clone();
        |_, _| Counts(None, shown)
    });
    let mut after = |now: Option<&str>, ms: u64| {
        let now = now.map(|n| n.to_owned().into());
        counts.update(cx, |c, cx| {
            c.0 = now;
            cx.notify();
        });
        wait(cx, ms);
        shown.borrow().clone()
    };
    assert_eq!(after(None, 150), "");
    assert_eq!(after(Some("12"), 0), "12");
    assert_eq!(after(None, 150), "12");
    assert_eq!(after(Some("7"), 0), "7");
    // From the start again.
    assert_eq!(after(None, 150), "7");
    assert_eq!(after(None, 100), "…");
    assert_eq!(after(Some("3"), 300), "3");
}

#[gpui::test]
fn refs_and_a_typed_one(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let held = hold("refs");
    active(&ws, cx).update_in(cx, |r, window, cx| r.open_ref_picker(crate::ref_picker::PickSide::Base, window, cx));
    says(cx, "refs-loading", held);
    let held = hold("revision");
    cx.simulate_input("nowhere~1");
    cx.press("enter");
    says(cx, "revision-asked", held);
}

#[gpui::test]
fn a_typed_version_of_a_file(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    open_file(&ws, cx, "src/a.ts", version(Some("feature")));
    cx.press("cmd-l");
    cx.simulate_input("nowhere~1");
    let held = hold("revision");
    cx.press("enter");
    says(cx, "revision-asked", held);
}

/// In place of the icon, so that nothing moves.
#[gpui::test]
fn hidden_lines(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let rows = review.read_with(cx, |r, _| r.shown.layout.len());
    let held = hold("text");
    review.update(cx, |r, cx| {
        let file = file_index(r, "src/a.ts");
        r.expand(file, 0, false, cx)
    });
    says(cx, "expand-loading", held);
    assert!(review.read_with(cx, |r, _| r.shown.layout.len()) > rows);
}

#[gpui::test]
fn a_preview_and_a_link_in_it(cx: &mut TestAppContext) {
    let text = |n: &str| format!("Look at [this file](gone.md), {n} of them.\n");
    let repo = Fixture::new(&[("a.md", text("one"), text("two"))]);
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let button = cx.debug_bounds("preview-0");
    let held = hold("preview");
    click(cx, "preview-0");
    says(cx, "preview-loading-0", held);
    assert_eq!(cx.debug_bounds("preview-0"), button);
    let at = review.read_with(cx, |r, _| previews::place(r, "a.md", "this file", crate::selection::SelSide::Unified));
    let held = hold("link");
    cx.simulate_click(at, gpui::Modifiers::default());
    says(cx, "under-way-1", held);
    review.read_with(cx, |r, _| assert_eq!(r.notice.as_deref(), Some("No file gone.md")));
}

#[gpui::test]
fn a_comment_being_saved(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    comment_on(&review, cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("why?");
    let draft = review.read_with(cx, |r, _| r.comments.drafts[0].id);
    let held = hold("write");
    cx.press("cmd-enter");
    says(cx, &format!("draft-saving-{draft}"), held);
    // What is changed of one shows nowhere else.
    let id = threads(&repo)[0].id;
    let held = hold("write");
    review.update(cx, |r, cx| r.resolve_comment(id, cx));
    says(cx, "under-way-1", held);
    assert!(!threads(&repo)[0].is_open());
}

#[gpui::test]
fn where_a_comment_is(cx: &mut TestAppContext) {
    let repo = repo();
    let id = leave(&repo, "src/a.ts", Side::New, (22, 22), "why?");
    let (ws, cx) = open(cx, &repo.path);
    active(&ws, cx).update(cx, |r, cx| r.pick_preset(Preset::Uncommitted, cx));
    cx.run_until_parked();
    click(cx, "panel-comments");
    let held = hold("ways");
    click(cx, &format!("comment-row-{id}"));
    says(cx, &format!("comment-way-loading-{id}"), held);
    assert!(shows(cx, &format!("comment-way-{id}")));
}

#[gpui::test]
fn an_editor_being_opened(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.editor = Some("true {file}".into())));
    let held = hold("open");
    active(&ws, cx).update(cx, |r, cx| r.open_in_editor(0, None, cx));
    says(cx, "under-way-1", held);
}

#[gpui::test]
fn backgrounds(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let held = hold("thumbs");
    cx.press("cmd-,");
    cx.run_until_parked();
    let offered = crate::backdrop::offered(crate::theme::is_light(), &[]);
    let one = offered.iter().find_map(|b| if let crate::backdrop::Background::Pattern(p) = b { Some(format!("{p:?}").to_lowercase()) } else { None });
    says(cx, &format!("background-{}-loading", one.unwrap()), held);
    // An image has its place while it is added.
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("Lake.png");
    image::RgbImage::from_pixel(100, 50, image::Rgb([9, 80, 200])).save(&photo).unwrap();
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).expect("open");
    let held = hold("images");
    view.update(cx, |v, cx| v.add_images(vec![photo], cx));
    says(cx, "background-adding-0", held);
}

fn servers(cx: &mut VisualTestContext) -> Known {
    cx.press("cmd-,");
    go_to(cx, Section::Navigation);
    Known::RustAnalyzer
}

#[gpui::test]
fn servers_looked_for(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, cx) = open(cx, &repo.path);
    // Any of them comes first.
    let held = hold("servers");
    servers(cx);
    let looking = |cx: &mut VisualTestContext| Known::ALL.into_iter().filter(|k| shows(cx, &format!("looking-{}", k.language()))).count();
    wait(cx, 150);
    assert_eq!(looking(cx), 0, "it would only flash");
    wait(cx, 100);
    assert_eq!(looking(cx), 1);
    release(held, cx);
    assert_eq!(looking(cx), 0);
}

#[gpui::test]
fn a_server_being_changed(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, cx) = open(cx, &repo.path);
    let known = servers(cx);
    let found = Found { program: "/nowhere/rust-analyzer".into(), version: "1".into(), ours: Some(1) };
    cx.update(|_, cx| servers::set(known, State::Ready(found), cx));
    let held = hold("size");
    click(cx, "details-rust");
    says(cx, "measuring-rust", held);

    let held = hold("choose");
    let chosen = cx.update(|_, cx| servers::choose(known, "/nowhere/other".into(), cx));
    says(cx, "asking-rust", held);
    drop(chosen);

    let dir = servers::cache_of("rust-analyzer").unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("built"), [0; 9000]).unwrap();
    click(cx, "details-rust");
    click(cx, "details-rust");
    let held = hold("clear");
    click(cx, "clear-rust");
    says(cx, "clearing-rust", held);

    let held = hold("uninstall");
    click(cx, "uninstall-rust");
    says(cx, "uninstalling-rust", held);
}

/// The button that saves a comment is as wide while it does.
#[gpui::test]
fn nothing_moves_as_a_comment_is_saved(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    comment_on(&active(&ws, cx), cx, "src/a.ts", Side::New, (22, 22));
    cx.simulate_input("why?");
    cx.run_until_parked();
    let buttons = |cx: &mut VisualTestContext| ["draft-save", "draft-cancel"].map(|b| cx.debug_bounds(b).unwrap());
    let before = buttons(cx);
    let held = hold("write");
    cx.press("cmd-enter");
    cx.run_until_parked();
    assert_eq!(buttons(cx), before);
    wait(cx, 250);
    assert_eq!(buttons(cx), before);
    release(held, cx);
}

#[gpui::test]
fn what_cant_be_shown_isnt_on_its_way(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("nowhere", "feature"));
    active(&ws, cx).read_with(cx, |r, _| assert!(matches!(r.state, LoadState::Failed(_))));
    click(cx, "panel-comments");
    wait(cx, 300);
    assert!(!shows(cx, "comments-loading"));
    click(cx, "panel-files");
    open_file(&ws, cx, "src/a.ts", version(Some("nowhere")));
    wait(cx, 1000);
    active(&ws, cx).read_with(cx, |r, _| assert!(matches!(r.state, LoadState::Failed(_))));
    assert!(!shows(cx, "explorer-loading"));
    // Nor is the small picture of an image that can't be read.
    let images = crate::persist::dir().join("backgrounds");
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("Broken.jpg"), "x").unwrap();
    assert_eq!(crate::backdrop::images(), ["Broken.jpg"]);
    cx.press("cmd-,");
    cx.run_until_parked();
    wait(cx, 300);
    assert!(shows(cx, "remove-Broken.jpg") && !shows(cx, "background-Broken.jpg-loading"));
}

#[gpui::test]
fn the_fonts(cx: &mut TestAppContext) {
    let repo = repo();
    let (_ws, cx) = open(cx, &repo.path);
    let held = hold("fonts");
    cx.press("cmd-,");
    go_to(cx, Section::Text);
    click(cx, "code-font");
    says(cx, "fonts-loading", held);
    assert!(shows(cx, "font-Fira Code"));
}

/// The working tree became another one while they were read.
#[gpui::test]
fn hidden_lines_come_from_the_files_as_they_are_by_then(cx: &mut TestAppContext) {
    let repo = repo();
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    let rows = review.read_with(cx, |r, _| r.shown.layout.len());
    let held = hold("text");
    review.update(cx, |r, cx| {
        let file = file_index(r, "src/a.ts");
        r.expand(file, 0, false, cx)
    });
    cx.run_until_parked();
    review.update(cx, |r, _| r.drop_texts());
    release(held, cx);
    wait(cx, 300);
    assert!(!shows(cx, "expand-loading"));
    assert!(review.read_with(cx, |r, _| r.shown.layout.len()) > rows);
}

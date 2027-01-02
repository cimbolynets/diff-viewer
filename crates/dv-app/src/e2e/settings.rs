//! The settings, over the window.

use super::*;
use crate::backdrop::{self, Background};
use crate::patterns::Pattern;
use crate::editor::Editor;
use crate::settings::Section;
use crate::system::{EDITORS, Editors};
use std::cell::Cell;

/// The backgrounds of the light and the dark look.
fn backgrounds(cx: &mut VisualTestContext) -> (Background, Background) {
    let s = cx.update(|_, cx| crate::settings::settings(cx));
    (s.background(true).clone(), s.background(false).clone())
}

fn set_appearance(cx: &mut VisualTestContext, a: crate::persist::Appearance) {
    cx.update(|_, cx| crate::settings::update(cx, |s| s.appearance = a));
    cx.run_until_parked();
}

/// Whether the settings are open, and the tab behind them.
fn shown(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, usize) {
    (cx.debug_bounds("settings-close").is_some(), ws.read_with(cx, |w, _| w.active))
}

/// Goes to a section of the open settings, as a click at their side does.
pub(super) fn go_to(cx: &mut VisualTestContext, section: Section) {
    let still = cx.update(|_, cx| (cx.reduce_motion(), cx.set_reduce_motion(true)).0);
    click(cx, &format!("settings-{}", section.id()));
    cx.update(|_, cx| cx.set_reduce_motion(still));
}

/// Scrolls the open settings so that `selector` is at their top.
pub(super) fn scroll_to(ws: &Entity<Workspace>, cx: &mut VisualTestContext, selector: &'static str) {
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).expect("open");
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector}"));
    view.update(cx, |v, cx| {
        let y = v.scroll.offset().y - (at.top() - v.scroll.bounds().top());
        v.scroll.set_offset(gpui::point(px(0.), y.clamp(-v.scroll.max_offset().y, px(0.))));
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_settings_open_over_the_tabs_and_close_again(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx), (false, 0));
    // Every way to close them leaves the tabs alone and gives the diff its keys back.
    for close in ["cmd-w", "escape", "cmd-,"] {
        cx.press("cmd-,");
        cx.run_until_parked();
        assert_eq!(shown(&ws, cx), (true, 0), "before {close}");
        cx.press(close);
        cx.run_until_parked();
        assert_eq!((shown(&ws, cx), ws.read_with(cx, |w, _| w.tabs.len())), ((false, 0), 2), "{close}");
        let review = active(&ws, cx);
        assert!(cx.update(|window, cx| review.read(cx).diff_focus.is_focused(window)), "{close}");
    }
    cx.press("cmd-,");
    cx.run_until_parked();
    // The tabs behind are switched through, none skipped, and the settings keep the keys.
    for tab in [1, 0, 1] {
        cx.press("ctrl-tab");
        cx.run_until_parked();
        assert_eq!(shown(&ws, cx), (true, tab));
    }
    click(cx, "settings-close");
    assert_eq!(shown(&ws, cx), (false, 1));
    // From a text field too, and by a click beside them.
    cx.press("cmd-,");
    cx.run_until_parked();
    go_to(cx, Section::Editor);
    click(cx, "editor-command");
    assert_eq!(shown(&ws, cx), (true, 1));
    cx.press("escape");
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx), (false, 1));
    cx.press("cmd-,");
    cx.run_until_parked();
    cx.simulate_click(gpui::point(px(20.), px(450.)), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx), (false, 1));
    // Once closed, ⌘W closes the tab.
    cx.press("cmd-w");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, _| w.tabs.len()), 1);
}

#[gpui::test]
fn the_settings_open_where_they_were_left(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let y = |cx: &mut VisualTestContext| ws.read_with(cx, |w, cx| w.settings().unwrap().read(cx).scroll.offset().y);
    cx.press("cmd-,");
    cx.run_until_parked();
    assert_eq!(y(cx), px(0.));
    for section in [Section::Reading, Section::Navigation, Section::Appearance] {
        go_to(cx, section);
        let left = y(cx);
        assert_eq!(left == px(0.), section == Section::Appearance);
        for close in ["escape", "cmd-,"] {
            cx.press(close);
            cx.run_until_parked();
            cx.press("cmd-,");
            cx.run_until_parked();
            assert_eq!(y(cx), left, "{section:?}, closed by {close}");
        }
    }
}

#[gpui::test]
fn the_version_is_beside_the_title_of_the_settings(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    for w in [1440., 640.] {
        cx.simulate_resize(size(px(w), px(900.)));
        cx.run_until_parked();
        let (version, close) = (cx.debug_bounds("settings-version").unwrap(), cx.debug_bounds("settings-close").unwrap());
        assert!(version.size.width > px(60.) && version.right() < close.left(), "{version:?} beside {close:?}");
        assert!((version.center().y - close.center().y).abs() < px(2.), "{version:?} beside {close:?}");
    }
}

#[gpui::test]
fn each_look_has_its_own_background_behind_the_glass(cx: &mut TestAppContext) {
    use crate::persist::Appearance;
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let pattern = Background::Pattern;
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| backdrop::shown(cx).map(|b| (b.blurred_size(), b.sharp.size(0), b.sharp.as_bytes(0).map(<[u8]>::to_vec))));
    set_appearance(cx, Appearance::Dark);
    let (light, dark) = (Background::default_for(true), Background::default_for(false));
    assert_eq!(backgrounds(cx), (light.clone(), dark));
    let first = drawn(cx).expect("the first background");
    assert!(first.1.width > first.0.width, "the sharp one took the blurred one's place");
    cx.press("cmd-,");
    cx.run_until_parked();
    // The dark look is in effect: its backgrounds are offered, and only those.
    assert!(cx.debug_bounds("background-koi").is_none());
    click(cx, "background-skyline");
    assert_eq!(backgrounds(cx), (light, pattern(Pattern::Skyline)));
    let skyline = drawn(cx).unwrap();
    assert_ne!(skyline.2, first.2, "shown at once");
    // The other look's can be chosen too, without leaving this one.
    let section = cx.debug_bounds("background-for-dark").unwrap().origin;
    click(cx, "background-for-light");
    assert_eq!(cx.debug_bounds("background-for-dark").unwrap().origin, section);
    assert!(cx.debug_bounds("background-skyline").is_none());
    click(cx, "background-koi");
    assert_eq!(backgrounds(cx), (pattern(Pattern::Koi), pattern(Pattern::Skyline)));
    assert_eq!(drawn(cx).unwrap().2, skyline.2);
    let saved = std::fs::read_to_string(crate::persist::dir().join("settings.json")).unwrap();
    for pattern in ["koi", "skyline"] {
        assert!(saved.contains(&format!("\"pattern\": \"{pattern}\"")), "{saved}");
    }
    set_appearance(cx, Appearance::Light);
    assert_ne!(drawn(cx).unwrap().2, skyline.2, "each is shown in its look");
    let blurs = crate::system::desktop().blurs_desktop();
    assert_eq!(cx.debug_bounds("background-desktop").is_some(), blurs, "offered where it is blurred");
    if blurs {
        click(cx, "background-desktop");
    } else {
        cx.update(|_, cx| crate::settings::update(cx, |s| *s.background_mut(true) = Background::Desktop));
        cx.run_until_parked();
    }
    assert_eq!((backgrounds(cx), drawn(cx)), ((Background::Desktop, pattern(Pattern::Skyline)), None));
    set_appearance(cx, Appearance::Dark);
    assert_eq!(drawn(cx).unwrap().2, skyline.2);
    assert!(cx.debug_bounds("background-skyline").is_some(), "the choice follows the look");
}

/// As clear as over the one that is shown, and so are Kit's colors: its menus are glass by theirs.
#[gpui::test]
fn the_light_look_is_as_clear_as_suits_its_background(cx: &mut TestAppContext) {
    use crate::persist::Appearance;
    use crate::theme::{TINT_POPOVER, ca, clearness};
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let choose = |cx: &mut VisualTestContext, pattern| {
        cx.update(|_, cx| crate::settings::update(cx, |s| *s.background_mut(true) = Background::Pattern(pattern)));
        cx.run_until_parked();
    };
    let is_over = |cx: &mut VisualTestContext, pattern: Pattern| {
        let now = cx.update(|_, cx| (clearness(), gpui_component::Theme::global(cx).colors.popover));
        assert_eq!(now, (pattern.clearness(), ca(TINT_POPOVER)), "{pattern:?}");
    };
    set_appearance(cx, Appearance::Light);
    is_over(cx, Pattern::Mist);
    for pattern in [Pattern::Koi, Pattern::Wisteria, Pattern::Orrery, Pattern::Atlas] {
        choose(cx, pattern);
        is_over(cx, pattern);
    }
    let drawn = hold("backdrop");
    choose(cx, Pattern::Wisteria);
    is_over(cx, Pattern::Atlas);
    release(drawn, cx);
    is_over(cx, Pattern::Wisteria);
    set_appearance(cx, Appearance::Dark);
    set_appearance(cx, Appearance::Light);
    is_over(cx, Pattern::Wisteria);
}

/// How light the picture is that is shown, of 255, if one is.
fn picture_shown(cx: &gpui::App) -> Option<f32> {
    let image = &crate::backdrop::shown(cx)?.sharp;
    let bytes = image.as_bytes(0).unwrap();
    Some(bytes.chunks(4).map(|p| f32::from(p[1])).sum::<f32>() / (bytes.len() / 4) as f32)
}

/// Its colors can't be read on that.
#[gpui::test]
fn a_look_is_never_over_the_picture_of_the_other_one(cx: &mut TestAppContext) {
    use crate::persist::Appearance;
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    set_appearance(cx, Appearance::Dark);
    // The first one is drawn, the others are kept from before.
    for (look, light, is_drawn) in [(Appearance::Light, true, true), (Appearance::Dark, false, false), (Appearance::Light, true, false)] {
        let drawn = is_drawn.then(|| hold("backdrop"));
        cx.update(|_, cx| {
            crate::settings::update(cx, |s| s.appearance = look);
            assert_eq!(picture_shown(cx), None, "{look:?}");
        });
        cx.run_until_parked();
        let of_this_look = |cx: &mut VisualTestContext| cx.update(|_, cx| picture_shown(cx).map(|l| (l > 128.) == light));
        // A blurred copy comes before the rest is drawn.
        assert_eq!(of_this_look(cx), Some(true), "{look:?}, drawn: {is_drawn}");
        if let Some(drawn) = drawn {
            release(drawn, cx);
            assert_eq!(of_this_look(cx), Some(true), "{look:?}");
        }
    }
}

/// Whichever of them is there first.
#[gpui::test]
fn a_theme_has_the_pictures_made_for_it(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let choose = |cx: &mut VisualTestContext, theme| {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.theme = theme));
        cx.run_until_parked();
    };
    let behind_code = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::backdrop::shown(cx).unwrap().mural.is_some());
    // That of the theme chosen first is still being drawn, that of the other one is kept from before.
    let drawn = hold("backdrop");
    choose(cx, crate::themes::ColorTheme::Mural);
    choose(cx, crate::themes::ColorTheme::Default);
    release(drawn, cx);
    assert!(!behind_code(cx), "only Mural has one behind code");
    choose(cx, crate::themes::ColorTheme::Mural);
    assert!(behind_code(cx));
}

/// Whether the system blurs the desktop is only about the desktop as the background.
#[gpui::test]
fn glass_is_solid_only_where_the_user_has_windows_less_see_through(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_, _cx) = open(cx, &repo.path);
    assert_eq!(crate::glass::solid(), crate::system::desktop().reduce_transparency());
}

#[gpui::test]
fn the_users_own_images_are_backgrounds_until_removed(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    set_appearance(cx, crate::persist::Appearance::Dark);
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("Lake.png");
    image::RgbImage::from_fn(1000, 500, |x, _| image::Rgb([x as u8, 80, 200])).save(&photo).unwrap();
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "x").unwrap();
    cx.press("cmd-,");
    cx.run_until_parked();
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).expect("open");
    // One that isn't an image doesn't stop the others.
    view.update(cx, |v, cx| v.add_images(vec![photo.clone(), text], cx));
    cx.run_until_parked();
    let own = Background::Image("Lake.jpg".into());
    assert_eq!(backgrounds(cx), (Background::default_for(true), own.clone()));
    assert_eq!(view.read_with(cx, |v, _| v.image_error.clone()), Some("Can't read notes.txt".into()));
    // The app has its own copy.
    std::fs::remove_file(&photo).unwrap();
    scroll_to(&ws, cx, "background-alpine");
    click(cx, "background-alpine");
    assert_eq!(backgrounds(cx).1, Background::Pattern(Pattern::Alpine));
    scroll_to(&ws, cx, "background-Lake.jpg");
    click(cx, "background-Lake.jpg");
    // The same one in both looks.
    scroll_to(&ws, cx, "background-for-light");
    click(cx, "background-for-light");
    scroll_to(&ws, cx, "background-Lake.jpg");
    click(cx, "background-Lake.jpg");
    assert_eq!(backgrounds(cx), (own.clone(), own.clone()));
    cx.update(|_, cx| {
        let sharp = &backdrop::shown(cx).expect("drawn").sharp;
        assert_eq!(sharp.size(0).width.0, 2 * sharp.size(0).height.0, "as wide as the image is");
        assert!(backdrop::thumb(&own, crate::theme::is_light(), cx).is_some());
    });
    click(cx, "remove-Lake.jpg");
    assert_eq!(backgrounds(cx), (Background::default_for(true), Background::default_for(false)));
    assert_eq!(backdrop::images(), Vec::<String>::new());
    assert!(cx.debug_bounds("background-Lake.jpg").is_none());
}

/// Apps One and Two, which are found, with as many more as a test wants, and Three, which is there
/// without being an editor.
struct Shelf;

thread_local! {
    /// How often the shelf was looked through.
    static LOOKED: Cell<usize> = const { Cell::new(0) };
    static MORE: Cell<usize> = const { Cell::new(0) };
}

impl Shelf {
    fn put_up() {
        Shelf::put_up_with(0);
    }

    fn put_up_with(more: usize) {
        LOOKED.set(0);
        MORE.set(more);
        EDITORS.set(Some(&Shelf));
    }
}

fn app(id: &str) -> Editor {
    Editor { id: id.into(), name: format!("Editor {id}"), path: format!("/apps/{id}").into() }
}

impl Editors for Shelf {
    fn default_command(&self) -> &'static str {
        "open {file}"
    }

    fn at(&self, path: PathBuf) -> Option<Editor> {
        self.find(path.file_name()?.to_str()?)
    }

    fn find(&self, id: &str) -> Option<Editor> {
        LOOKED.set(LOOKED.get() + 1);
        ["one", "two", "three"].contains(&id).then(|| app(id))
    }

    fn installed(&self) -> Vec<Editor> {
        LOOKED.set(LOOKED.get() + 1);
        [app("one"), app("two")].into_iter().chain((0..MORE.get()).map(|n| app(&format!("more-{n}")))).collect()
    }

    fn icon(&self, _: &Editor) -> Option<std::sync::Arc<gpui::Image>> {
        LOOKED.set(LOOKED.get() + 1);
        None
    }

    fn command(&self, editor: &Editor, file: &Path, _: u32) -> Vec<String> {
        vec![editor.id.clone(), file.to_string_lossy().into_owned()]
    }
}

/// Which of the shelf's apps are offered.
fn offered(cx: &mut VisualTestContext) -> [bool; 3] {
    ["editor-one", "editor-two", "editor-three"].map(|tile| cx.debug_bounds(tile).is_some())
}

#[gpui::test]
fn the_settings_open_without_waiting_for_the_disk_that_the_editors_are_on(cx: &mut TestAppContext) {
    Shelf::put_up();
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    ws.update_in(cx, |w, window, cx| w.open_settings(window, cx));
    // Drawn, and nothing of what goes on beside has run yet.
    assert_eq!((shown(&ws, cx).0, LOOKED.get(), offered(cx)), (true, 0, [false; 3]));
    cx.run_until_parked();
    assert_eq!(offered(cx), [true, true, false]);
}

#[gpui::test]
fn editors_that_take_long_to_find_show_as_loading(cx: &mut TestAppContext) {
    Shelf::put_up();
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let held = hold("editors");
    cx.press("cmd-,");
    go_to(cx, Section::Editor);
    let loading = |cx: &mut VisualTestContext| cx.debug_bounds("editors-loading").is_some();
    let wait = |cx: &mut VisualTestContext, ms| {
        cx.executor().advance_clock(std::time::Duration::from_millis(ms));
        cx.run_until_parked();
    };
    wait(cx, 150);
    assert!(!loading(cx), "it would only flash");
    wait(cx, 100);
    assert_eq!((loading(cx), offered(cx)), (true, [false; 3]));
    // What there is without them can be picked.
    assert!(cx.debug_bounds("editor-default").is_some() && cx.debug_bounds("editor-command").is_some());
    release(held, cx);
    assert_eq!((loading(cx), offered(cx)), (false, [true, true, false]));
    // Looked for again, those that are known stay.
    cx.press("cmd-,");
    let held = hold("editors");
    cx.press("cmd-,");
    wait(cx, 500);
    assert_eq!((loading(cx), offered(cx)), (false, [true, true, false]));
    release(held, cx);
}

#[gpui::test]
fn a_search_for_editors_that_is_under_way_goes_on(cx: &mut TestAppContext) {
    Shelf::put_up();
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let held = hold("editors");
    cx.update(|_, cx| crate::editor::look_ahead(cx));
    cx.executor().advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    ws.update_in(cx, |w, window, cx| w.open_settings(window, cx));
    cx.run_until_parked();
    cx.executor().advance_clock(crate::ui::PATIENCE);
    cx.run_until_parked();
    assert!(cx.debug_bounds("editors-loading").is_some());
    assert_eq!(offered(cx), [false; 3], "no other one was started");
    // One that is picked meanwhile isn't left out.
    cx.update(|_, cx| {
        crate::settings::update(cx, |s| s.editor_app = Some("three".into()));
        crate::editor::look(cx);
    });
    release(held, cx);
    assert_eq!((offered(cx), cx.debug_bounds("editors-loading")), ([true; 3], None));
}

#[gpui::test]
fn what_is_read_below_the_editors_stays_as_they_come(cx: &mut TestAppContext) {
    Shelf::put_up_with(12);
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let held = hold("editors");
    cx.press("cmd-,");
    go_to(cx, Section::Navigation);
    cx.executor().advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    let at = |cx: &mut VisualTestContext| cx.debug_bounds("section-navigation").expect("drawn").top();
    let (before, editor) = (at(cx), cx.debug_bounds("section-editor").expect("drawn").top());
    release(held, cx);
    assert!(cx.debug_bounds("editor-more-11").is_some());
    assert_eq!(at(cx), before);
    assert!(cx.debug_bounds("section-editor").expect("drawn").top() < editor, "they take rows of their own");
}

#[gpui::test]
fn the_settings_open_with_the_editors_known_since_the_app_started(cx: &mut TestAppContext) {
    Shelf::put_up();
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.update(|_, cx| crate::settings::update(cx, |s| s.editor_app = Some("three".into())));
    cx.update(|_, cx| crate::editor::look_ahead(cx));
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let looked = LOOKED.get();
    ws.update_in(cx, |w, window, cx| w.open_settings(window, cx));
    // The one that is picked is among them, whatever it is.
    assert_eq!((offered(cx), LOOKED.get()), ([true; 3], looked));
}

#[gpui::test]
fn the_editor_is_picked_from_the_installed_ones(cx: &mut TestAppContext) {
    Shelf::put_up();
    let (tile, id) = ("editor-two", Some("two".to_owned()));
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let editor = |cx: &mut VisualTestContext| {
        let s = cx.update(|_, cx| crate::settings::settings(cx));
        (s.editor_app, s.editor)
    };
    cx.press("cmd-,");
    cx.run_until_parked();
    go_to(cx, Section::Editor);
    assert_eq!(editor(cx), (None, None));
    click(cx, tile);
    assert_eq!(editor(cx), (id.clone(), None));
    // With no command yet, its tile only lets the user type one; that picks it.
    click(cx, "editor-command");
    assert_eq!(editor(cx).0, id);
    cx.simulate_input("vi {file}");
    assert_eq!(editor(cx), (None, Some("vi {file}".into())));
    // An app keeps the command for later.
    click(cx, tile);
    assert_eq!(editor(cx), (id, Some("vi {file}".into())));
    click(cx, "editor-command");
    assert_eq!(editor(cx), (None, Some("vi {file}".into())));
    click(cx, "editor-default");
    assert_eq!(editor(cx), (None, None));
}

#[gpui::test]
fn the_theme_is_picked_in_settings_and_kept(cx: &mut TestAppContext) {
    use crate::theme::{WINDOW_BG, is_light};
    use crate::themes::ColorTheme;
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    let theme = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::settings::settings(cx).theme);
    assert_eq!(theme(cx), ColorTheme::Default);
    for t in [ColorTheme::Mural, ColorTheme::Spotlight, ColorTheme::Default] {
        click(cx, &format!("theme-{}", t.name().to_lowercase()));
        assert_eq!(theme(cx), t);
        assert_eq!(WINDOW_BG.get(), t.roles(is_light()).base, "shown at once");
        let saved = std::fs::read_to_string(crate::persist::dir().join("settings.json")).unwrap();
        assert!(saved.contains(&format!("\"theme\": \"{}\"", t.name().to_lowercase())), "{saved}");
    }
}

#[gpui::test]
fn the_codes_font_is_picked_in_settings_and_kept(cx: &mut TestAppContext) {
    use crate::fonts::CodeFont;
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    scroll_to(&ws, cx, "code-font");
    let chosen = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let s = crate::settings::settings(cx);
            (s.code_font, s.ligatures)
        })
    };
    let saved = || std::fs::read_to_string(crate::persist::dir().join("settings.json")).unwrap_or_default();
    let sample = cx.debug_bounds("font-sample").unwrap();
    assert_eq!(chosen(cx), (CodeFont::default(), true));
    click(cx, "code-font");
    cx.simulate_input("fira co");
    click(cx, "font-Fira Code");
    assert_eq!(chosen(cx), (CodeFont::FIRA_CODE, true));
    assert!(cx.debug_bounds("fonts").is_none(), "the list closes");
    assert_eq!(crate::theme::metrics().font, CodeFont::FIRA_CODE, "in effect at once");
    assert!(saved().contains(r#""code_font": "Fira Code""#), "{}", saved());
    click(cx, "ligatures");
    assert_eq!(chosen(cx), (CodeFont::FIRA_CODE, false));
    assert_eq!(crate::theme::code_font().features, *crate::fonts::NO_LIGATURES);
    assert!(saved().contains(r#""ligatures": false"#), "{}", saved());
    // With the keys, from the one that is chosen.
    click(cx, "code-font");
    cx.simulate_input("mono jet");
    cx.press("enter");
    assert_eq!(chosen(cx), (CodeFont::JETBRAINS_MONO, false));
    assert_eq!(cx.debug_bounds("font-sample").unwrap(), sample, "what is under it stays in place");
    // Escape closes the list, not the settings.
    click(cx, "code-font");
    cx.press("down");
    cx.press("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fonts").is_none() && cx.debug_bounds("code-font").is_some());
    assert_eq!(chosen(cx), (CodeFont::JETBRAINS_MONO, false));
}

#[gpui::test]
fn a_font_file_is_added_chosen_and_removed(cx: &mut TestAppContext) {
    use crate::fonts::CodeFont;
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    scroll_to(&ws, cx, "code-font");
    let view = ws.read_with(cx, |w, _| w.settings().cloned().unwrap());
    let from = tempfile::tempdir().unwrap();
    let files = [from.path().join("Own.ttf"), from.path().join("Broken.ttf")];
    std::fs::write(&files[0], crate::fonts::tests::renamed(include_bytes!("../../assets/fonts/FiraCode-Regular.ttf"), "Fine Code")).unwrap();
    std::fs::write(&files[1], "no font").unwrap();
    view.update(cx, |v, cx| v.add_fonts(files.into(), cx));
    let chosen = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::settings::settings(cx).code_font);
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.font.error.clone()).as_deref(), Some("Broken.ttf isn't a font that can be used"));
    assert_eq!(chosen(cx), CodeFont::named("Fine Code"), "the one that could be added");
    click(cx, "code-font");
    let at = view.read_with(cx, |v, _| v.font.open.as_ref().unwrap().selected);
    assert!(at > 0);
    let row = cx.debug_bounds("font-Fine Code").unwrap();
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
    click(cx, "remove-font-Fine Code");
    assert_eq!(chosen(cx), CodeFont::default());
    assert!(cx.debug_bounds("font-Fine Code").is_none());
    assert_eq!(view.read_with(cx, |v, _| v.font.open.as_ref().unwrap().selected), at, "the next one is in its place");
    assert!(!crate::persist::dir().join("fonts/Fine Code").exists());
}

#[gpui::test]
fn the_list_of_fonts_scrolls(cx: &mut TestAppContext) {
    use crate::fonts::{CodeFont, Face, Faces};
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    scroll_to(&ws, cx, "code-font");
    let faces = (10..40).map(|i| Face { font: CodeFont::named(&format!("Font {i}")), ligatures: false, added: false }).collect();
    cx.update(|_, cx| cx.default_global::<Faces>().all = Some(faces));
    click(cx, "code-font");
    let (row, button) = (cx.debug_bounds("font-Font 11").unwrap(), cx.debug_bounds("code-font").unwrap());
    for _ in 0..5 {
        cx.simulate_event(gpui::ScrollEvent { position: row.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-40.))), ..Default::default() });
        cx.executor().advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("font-Font 11").is_none_or(|now| now.top() < row.top() - px(20.)));
    assert_eq!(cx.debug_bounds("code-font").unwrap(), button, "what is under it stays");
}

/// Whether the keys go to the diff that is shown.
fn diff_has_keys(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let review = active(ws, cx);
    cx.update(|window, cx| review.read(cx).diff_focus.is_focused(window))
}

#[gpui::test]
fn a_request_from_the_command_line_is_not_shown_under_what_is_open(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    for open in ["cmd-,", "cmd-k", "cmd-p"] {
        cx.press(open);
        cx.run_until_parked();
        assert!(!diff_has_keys(&ws, cx), "{open}");
        let req = dv_cli::OpenRequest { path: Some(repo.path.clone()), file: Some("src/c.ts".into()), ..Default::default() };
        ws.update_in(cx, |w, window, cx| w.handle_request(req, window, cx));
        cx.run_until_parked();
        assert!(!shown(&ws, cx).0, "{open}: the settings are closed");
        assert!(ws.read_with(cx, |w, cx| w.switcher().is_none() && w.active_review().unwrap().read(cx).palette.is_none()), "{open}: nothing is over the diff");
        assert!(diff_has_keys(&ws, cx), "{open}");
    }
}

#[gpui::test]
fn nothing_is_left_open_without_the_keys(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
    ws.update_in(cx, |w, window, cx| w.background_tab(spec, window, cx));
    cx.run_until_parked();
    let palette = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| active(ws, cx).read_with(cx, |r, _| (r.palette.is_some(), r.ref_picker.is_some()));
    // The settings, the switcher and another tab each take the keys from the palette.
    for (there, back) in [("cmd-,", "escape"), ("cmd-k", "escape"), ("ctrl-tab", "ctrl-shift-tab")] {
        cx.press("cmd-p");
        cx.run_until_parked();
        assert_eq!(palette(&ws, cx), (true, false));
        cx.press(there);
        cx.run_until_parked();
        cx.press(back);
        cx.run_until_parked();
        assert_eq!((palette(&ws, cx), diff_has_keys(&ws, cx)), ((false, false), true), "{there}");
    }
    for there in ["cmd-,", "cmd-k", "cmd-f"] {
        let review = active(&ws, cx);
        review.update_in(cx, |r, window, cx| r.toggle_ref_picker(crate::ref_picker::PickSide::Base, window, cx));
        cx.run_until_parked();
        assert_eq!(palette(&ws, cx), (false, true));
        cx.press(there);
        cx.run_until_parked();
        cx.press("escape");
        cx.run_until_parked();
        assert_eq!((palette(&ws, cx), diff_has_keys(&ws, cx)), ((false, false), true), "{there} over the ref picker");
    }
}

#[gpui::test]
fn the_palette_closes_when_a_search_takes_the_keys(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    for there in ["cmd-f", "cmd-shift-f", "cmd-shift-p"] {
        cx.press("cmd-p");
        cx.run_until_parked();
        cx.press(there);
        cx.run_until_parked();
        let again = there == "cmd-shift-p";
        assert_eq!(active(&ws, cx).read_with(cx, |r, _| r.palette.is_some()), again, "{there}");
    }
    cx.press("escape");
    cx.run_until_parked();
    assert!(active(&ws, cx).read_with(cx, |r, _| r.palette.is_none()));
    assert!(diff_has_keys(&ws, cx));
}

/// Settings that couldn't be read when the app started, read later once they can be (the
/// editor reads them): they are what is saved when something is changed, not the defaults.
#[gpui::test]
fn settings_that_can_be_read_later_are_kept_when_saved(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let repo = commits_repo();
    let path = repo.path.join(".git/dv-state/settings.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, r#"{"word_wrap":true,"editor":"true {file}"}"#).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::write(repo.path.join("a.ts"), "base\nedited\n").unwrap();
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::working_tree("HEAD", false));
    assert!(!cx.update(|_, cx| crate::settings::settings(cx).word_wrap), "the defaults meanwhile");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    active(&ws, cx).update(cx, |r, cx| r.open_in_editor(0, Some(1), cx));
    cx.run_until_parked();
    cx.update(|_, cx| crate::settings::update(cx, |s| s.smooth_scroll = !s.smooth_scroll));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((&saved["word_wrap"], &saved["editor"]), (&serde_json::json!(true), &serde_json::json!("true {file}")));
}

/// Read again while an edit by hand doesn't parse yet: the settings stay as they were, and the
/// file as it is, also when something is changed meanwhile.
#[gpui::test]
fn settings_that_dont_parse_when_read_again_are_left_alone(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let path = repo.path.join(".git/dv-state/settings.json");
    cx.update(|_, cx| crate::settings::update(cx, |s| s.editor = Some("my-editor".into())));
    std::fs::write(&path, "{not finished").unwrap();
    cx.update(|_, cx| {
        crate::settings::reread(cx);
        assert_eq!(crate::settings::settings(cx).editor.as_deref(), Some("my-editor"));
        crate::settings::update(cx, |s| s.word_wrap = !s.word_wrap);
    });
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not finished");
}

/// Edited by hand (or a link pointed at other settings) since they were read: a change in the
/// app is made to what is saved now, not saved over it.
#[gpui::test]
fn a_change_is_made_to_the_settings_saved_now(cx: &mut TestAppContext) {
    let repo = commits_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let path = repo.path.join(".git/dv-state/settings.json");
    cx.update(|_, cx| crate::settings::update(cx, |s| s.editor = Some("before".into())));
    std::fs::write(&path, r#"{"editor":"by hand"}"#).unwrap();
    cx.update(|_, cx| crate::settings::update(cx, |s| s.word_wrap = true));
    let saved = crate::persist::Settings::load(&path);
    assert_eq!((saved.editor.as_deref(), saved.word_wrap), (Some("by hand"), true));
}

/// A language turned off by hand: what was asked of its server stops once that is read, as
/// when it is turned off in the settings.
#[gpui::test]
fn navigation_turned_off_by_hand_stops_when_read(cx: &mut TestAppContext) {
    use dv_navigation::servers::Known;
    let repo = commits_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let path = repo.path.join(".git/dv-state/settings.json");
    cx.update(|_, cx| {
        let mut s = crate::settings::settings(cx);
        s.navigation.turn("go", false);
        s.save(&path).unwrap();
        let server = |known: Known| dv_navigation::Backend::Local(known.server(Path::new("/bin/none"), Path::new("/c")));
        let before = dv_navigation::Generation::current();
        assert!(before.is_current(&server(Known::Gopls)));
        crate::settings::reread(cx);
        assert!(!crate::settings::settings(cx).navigation.is_on("go"));
        assert!(!before.is_current(&server(Known::Gopls)), "what was asked before still goes on");
    });
}

/// Every background's small picture is there or none is: they don't come up one after another.
#[gpui::test]
fn the_backgrounds_show_their_pictures_together(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let there = |cx: &gpui::App| {
        let light = crate::theme::is_light();
        Background::patterns(light).iter().filter(|&&p| backdrop::thumb(&Background::Pattern(p), light, cx).is_some()).count()
    };
    let counts = Rc::new(RefCell::new(vec![]));
    let seen = counts.clone();
    let _watch = cx.update(|_, cx| cx.observe_global::<backdrop::Backdrop>(move |cx| seen.borrow_mut().push(there(cx))));
    cx.press("cmd-,");
    cx.run_until_parked();
    let mut counts = counts.take();
    counts.dedup();
    counts.retain(|&n| n > 0);
    assert_eq!(counts, [Background::patterns(cx.update(|_, _| crate::theme::is_light())).len()]);
}

/// A frame has all that the settings show: nothing else has to be drawn for the scrollbar.
#[gpui::test]
fn the_settings_have_their_scrollbar_from_the_first_frame(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    // What they ask for as they open is there the second time, and draws no other frame.
    for keys in ["cmd-,", "escape"] {
        cx.press(keys);
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("settings-scrollbar-thumb").is_none());
    cx.press("cmd-,");
    cx.run_until_parked();
    let first = cx.debug_bounds("settings-scrollbar-thumb");
    assert!(first.is_some());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("settings-scrollbar-thumb"), first);
}

/// Both looks' are drawn once the app has started, so that no tile is without one as they open.
#[gpui::test]
fn the_backgrounds_pictures_are_drawn_before_the_settings_open(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let missing = |cx: &mut VisualTestContext| {
        let there = |b: &Background, light, cx: &gpui::App| *b == Background::Desktop || backdrop::thumb(b, light, cx).is_some();
        cx.update(|_, cx| [true, false].map(|light| backdrop::offered(light, &[]).iter().filter(|b| !there(b, light, cx)).count()))
    };
    cx.update(|_, cx| backdrop::draw_thumbs_ahead(cx));
    cx.run_until_parked();
    assert!(missing(cx).iter().all(|&n| n > 0), "the start comes first");
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(missing(cx), [0, 0]);
}

/// They are drawn once, and read at every later start.
#[gpui::test]
fn the_backgrounds_small_pictures_are_kept(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (_ws, cx) = open(cx, &repo.path);
    let start = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            backdrop::forget_thumbs(cx);
            backdrop::draw_thumbs_ahead(cx);
        });
        cx.executor().advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        cx.update(|_, cx| [true, false].map(|light| backdrop::offered(light, &[]).iter().filter_map(|b| backdrop::thumb(b, light, cx)?).map(|i| i.as_bytes(0).unwrap().to_vec()).collect::<Vec<_>>()))
    };
    let drawn = start(cx);
    let file = crate::persist::caches().join("backgrounds/small");
    let mut kept = std::fs::read(&file).expect("kept");
    // What is in the file is what shows.
    let last = kept.len() - 4;
    kept[last] ^= 0xff;
    std::fs::write(&file, &kept).unwrap();
    let read = start(cx);
    let differ = drawn.iter().flatten().zip(read.iter().flatten()).filter(|(a, b)| a != b).count();
    assert_eq!((read.each_ref().map(Vec::len), differ), (drawn.each_ref().map(Vec::len), 1));
    // Cut short, the rest is drawn again and all is kept.
    std::fs::write(&file, &kept[..kept.len() / 2]).unwrap();
    assert!(start(cx) == drawn && std::fs::read(&file).unwrap().len() == kept.len());
}

/// The sections are one under the other: the side goes to them, and follows the scrolling.
#[gpui::test]
fn the_side_goes_to_a_section_and_follows_the_scrolling(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).unwrap();
    let shown = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.shown());
    let top = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| f32::from(v.scroll.bounds().top()));
    assert_eq!(shown(cx), Section::Appearance);
    for section in [Section::Navigation, Section::Reading, Section::Text, Section::Editor, Section::Appearance] {
        go_to(cx, section);
        assert_eq!(shown(cx), section);
        let heading = cx.debug_bounds(Box::leak(format!("section-{}", section.id()).into_boxed_str())).unwrap();
        assert!((f32::from(heading.top()) - top(cx) - 24.).abs() < 1., "{section:?}, also the last one: {heading:?}");
    }
    scroll_to(&ws, cx, "smooth-scroll");
    assert_eq!(shown(cx), Section::Editor, "its heading is near the top");
    scroll_to(&ws, cx, "word-wrap");
    assert_eq!(shown(cx), Section::Reading);
}

/// On the way there the side has the section already, and the wheel ends the way.
#[gpui::test]
fn the_wheel_takes_over_from_the_way_to_a_section(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).unwrap();
    let state = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| (v.shown(), -f32::from(v.scroll.offset().y)));
    let at = view.read_with(cx, |v, _| v.scroll.bounds().center());
    click(cx, "settings-navigation");
    assert_eq!(state(cx).0, Section::Navigation);
    cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Lines(gpui::point(0., 1.)), ..Default::default() });
    cx.run_until_parked();
    let (section, y) = state(cx);
    std::thread::sleep(std::time::Duration::from_millis(300));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(state(cx), (section, y), "it goes no further");
}

/// Fingers that go slowly are never quite straight: what they do to the side doesn't scroll.
#[gpui::test]
fn a_movement_to_the_side_doesnt_scroll_the_settings(cx: &mut TestAppContext) {
    use gpui::ScrollDelta::{Lines, Pixels};
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    cx.press("cmd-,");
    cx.run_until_parked();
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).unwrap();
    let at = view.read_with(cx, |v, _| v.scroll.bounds().center());
    let mut scrolled = |delta: gpui::ScrollDelta| {
        cx.simulate_event(gpui::ScrollEvent { position: at, delta, ..Default::default() });
        std::thread::sleep(std::time::Duration::from_millis(60));
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        view.read_with(cx, |v, _| -f32::from(v.scroll.offset().y))
    };
    let y = scrolled(Pixels(gpui::point(px(0.), px(-200.))));
    assert_eq!(y, 200.);
    for delta in [Lines(gpui::point(-0.5, 0.)), Lines(gpui::point(0.5, 0.1)), Pixels(gpui::point(px(-12.), px(0.))), Pixels(gpui::point(px(12.), px(3.)))] {
        assert_eq!(scrolled(delta), y, "{delta:?}");
    }
}

#[gpui::test]
fn a_section_is_reset_alone(cx: &mut TestAppContext) {
    use crate::persist::Settings;
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let d = Settings::default();
    cx.update(|_, cx| crate::settings::update(cx, |s| {
        (s.theme, s.code_font_size, s.word_wrap) = (crate::themes::ColorTheme::Spotlight, 17., !d.word_wrap);
        s.editor = Some("my-editor {file}".into());
        s.navigation.turn("go", false);
    }));
    cx.press("cmd-,");
    cx.run_until_parked();
    let has = |cx: &mut VisualTestContext, s: Section| cx.debug_bounds(Box::leak(format!("reset-{}", s.id()).into_boxed_str())).is_some();
    let resets = |cx: &mut VisualTestContext| Section::ALL.map(|s| has(cx, s));
    assert_eq!(resets(cx), [true, true, true, true, false], "languages and repositories aren't reset");
    let height = view_height(&ws, cx);
    for (i, section) in [Section::Text, Section::Appearance, Section::Editor, Section::Reading].into_iter().enumerate() {
        go_to(cx, section);
        click(cx, &format!("reset-{}", section.id()));
        assert!(!has(cx, section), "nothing is left to reset");
        assert_eq!(resets(cx).iter().filter(|on| **on).count(), 3 - i, "the others are as they were");
    }
    assert_eq!(view_height(&ws, cx), height, "the button's place was kept");
    let s = cx.update(|_, cx| crate::settings::settings(cx));
    assert!(!s.navigation.is_on("go"));
    assert_eq!(Settings { navigation: d.navigation.clone(), ..s }, d);
    // The command typed goes with it, and doesn't come back when another setting changes.
    click(cx, "editor-command");
    assert_eq!(cx.update(|_, cx| crate::settings::settings(cx).editor), None);
}

/// How far the open settings scroll.
fn view_height(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> f32 {
    let view = ws.read_with(cx, |w, _| w.settings().cloned()).unwrap();
    view.read_with(cx, |v, _| f32::from(v.scroll.max_offset().y))
}

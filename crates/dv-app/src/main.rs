//! `dv`: a native, read-only git diff viewer.

mod actions;
mod agents;
mod assets;
mod backdrop;
mod beside;
#[cfg(feature = "bench")]
mod bench_hook;
mod cards;
mod code_line;
mod comment_cards;
mod comments;
mod drafts;
mod comments_panel;
mod commit_search;
mod commits_view;
mod compare_bar;
mod compare_window;
mod context;
#[cfg(feature = "dev-tools")]
mod dev;
mod diff_pane;
#[cfg(all(test, feature = "dev-tools"))]
mod e2e;
mod editor;
mod elsewhere;
mod entrance;
mod explorer;
mod file_filter;
mod file_mark;
mod file_tab;
mod find;
mod flash;
mod font_picker;
mod fonts;
mod found;
#[cfg(feature = "dev-tools")]
mod gallery;
mod glass;
mod history;
mod hold;
mod language_servers;
mod markdown;
mod marks;
mod unseen;
mod viewed;
mod mentions;
mod menus;
mod miniature;
mod navigation;
mod navigation_settings;
mod no_file;
mod keys;
mod live;
mod logfile;
mod palette;
mod part;
mod patterns;
mod persist;
mod place;
mod popup;
mod previews;
mod ref_picker;
mod requests;
mod review;
mod revision_picker;
mod revisions;
mod ruler;
mod searching;
mod selection;
mod settings;
mod shown;
mod side_panel;
mod sideways;
mod sidebar;
mod smooth;
mod soft_ends;
mod start;
mod switcher;
mod system;
mod tabs;
#[cfg(test)]
mod test_middle;
#[cfg(test)]
mod test_render;
mod theme;
mod themes;
mod ui;
mod vlist;
mod watch;
mod workspace;
mod wrap;

/// Where a test can hold up what was read, to see what happens meanwhile.
#[cfg(not(feature = "dev-tools"))]
async fn pause(_: &str) {}
#[cfg(all(not(test), feature = "dev-tools"))]
use dev::pause;
#[cfg(all(test, feature = "dev-tools"))]
use e2e::pause;

/// Where a test can see what each frame shows of a tab, and how far that has faded in.
#[cfg(not(all(test, feature = "dev-tools")))]
fn drawn(_: &review::Review, _: f32) {}
#[cfg(all(test, feature = "dev-tools"))]
use e2e::drawn;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, point, px, size};
use gpui_component::Root;
use persist::TabSpec;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use workspace::Workspace;

#[global_allocator]
static ALLOCATOR: dv_platform::Allocator = dv_platform::Allocator;

fn main() {
    let keep_objects = || dv_core::git::keep_objects_in(persist::dir().join("objects"));
    if std::env::args_os().nth(1).is_some_and(|s| s == dv_navigation::WORKER_ARG) {
        keep_objects();
        if let Err(e) = dv_navigation::run_worker() {
            eprintln!("dv: navigation worker: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(feature = "dev-tools")]
    std::sync::LazyLock::force(&dev::STARTED);
    #[cfg(feature = "bench")]
    let bench = std::env::var_os("DV_BENCH_OUT").is_some();
    #[cfg(not(feature = "bench"))]
    let bench = false;
    // The command line runs first: most invocations (`dv files`, `dv` with the app already
    // up, ...) end here, and it must run before any other thread exists.
    let request = if bench {
        None
    } else {
        match dv_cli::dispatch(std::env::args_os().skip(1).collect()) {
            dv_cli::Invocation::Gui(req) => Some(req),
            dv_cli::Invocation::Exit(code) => std::process::exit(code),
        }
    };
    let foreground = std::env::args_os().any(|a| a == "--foreground");
    // Started where its errors would be lost: they are kept.
    if !bench {
        logfile::to_file(&persist::dir());
    }
    logfile::log_to_stderr();

    // Later `dv` calls reach this app through its socket.
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<dv_cli::ipc::Request>();
    // Where the CLI looks for it.
    let socket = dv_cli::ipc::socket_path();
    let listen_tx = tx.clone();
    // A scripted run listens only where it is told to, never in the user's app's place.
    let scripted = cfg!(feature = "dev-tools") && foreground && std::env::var_os(dv_cli::ipc::SOCKET_ENV).is_some();
    let server = if bench || foreground && !scripted {
        None
    } else {
        match dv_cli::ipc::serve(&socket, move |mut req| {
            if let dv_cli::ipc::Request::Open(open) = &mut req
                && let Some(p) = &open.path
            {
                open.path = Some(requests::toplevel(p)?);
            }
            listen_tx.unbounded_send(req).map_err(|_| "the app is closing".to_owned())
        }) {
            Ok(server) => Some(server),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // Another app started first: it shows this request instead.
                if let Some(req) = &request {
                    match dv_cli::ipc::send(&socket, req) {
                        Ok(true) => {
                            dv_cli::tell_command(Ok(()));
                            std::process::exit(0)
                        }
                        Ok(false) => {}
                        Err(e) => {
                            eprintln!("dv: {e}");
                            dv_cli::tell_command(Err(&e.to_string()));
                            std::process::exit(1);
                        }
                    }
                }
                None
            }
            Err(e) => {
                eprintln!("dv: not listening for `dv` requests: {e}");
                None
            }
        }
    };
    if let Some(mut req) = request {
        if let Some(p) = &req.path {
            match requests::toplevel(p) {
                Ok(top) => req.path = Some(top),
                Err(e) => eprintln!("dv: {e}"),
            }
        }
        let _ = tx.unbounded_send(dv_cli::ipc::Request::Open(req));
    }

    let state = persist::State::load(&persist::dir().join("workspace.json"));
    #[allow(unused_mut)]
    let mut open: Option<TabSpec> = None;
    #[cfg(feature = "bench")]
    let state = if bench_hook::install() {
        // Its own state: a benchmark never saves over the user's workspace or settings.
        if std::env::var_os(dv_cli::ipc::STATE_DIR_ENV).is_none_or(|d| d.is_empty()) {
            persist::set_dir(std::env::temp_dir().join(format!("dv-bench-{}", std::process::id())));
        }
        let (repo, spec) = dv_bench::fixture();
        open = Some(TabSpec { path: repo.path().to_owned(), explicit: Some(spec), ..TabSpec::default() });
        persist::State::default()
    } else {
        state
    };
    keep_objects();

    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        // Scripted and benchmark runs stay in the background: no Dock icon, never the
        // active app or the key window, so they don't take the keyboard from the user.
        #[cfg(feature = "dev-tools")]
        let background = std::env::var_os("DV_SCRIPT").is_some();
        #[cfg(not(feature = "dev-tools"))]
        let background = false;
        #[cfg(feature = "bench")]
        let background = background || bench_hook::active();
        if background {
            cx.set_activation_policy(gpui::ActivationPolicy::Accessory);
            BACKGROUND.store(true, Relaxed);
        } else {
            system::desktop().app_starts();
        }
        gpui_component::init(cx);
        // Light or dark (and Kit's theme) before the first window.
        settings::init(cx);
        cx.set_text_rendering_mode(system::fonts().smoothing());
        actions::bind(cx);
        cx.on_action(|_: &actions::Quit, cx| cx.quit());
        // What is only written as the app quits is kept when the user logs out.
        let (ask, asked) = futures::channel::oneshot::channel();
        if let Err(e) = dv_platform::this_process().when_asked_to_end(Box::new(move || ask.send(()).unwrap_or_default())) {
            eprintln!("dv: won't quit in order when the system ends it: {e}");
        }
        cx.spawn(async move |cx| {
            if asked.await.is_ok() {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        // The saved frame, if it is still on a connected display.
        let saved = state.window.map(|w| Bounds::new(point(px(w.x), px(w.y)), size(px(w.w.max(640.)), px(w.h.max(400.)))));
        let on_screen = |b: &Bounds<gpui::Pixels>| cx.displays().iter().any(|d| d.bounds().intersects(b));
        let window_bounds = match (saved, state.window) {
            (Some(b), Some(w)) if on_screen(&b) && w.maximized => WindowBounds::Maximized(b),
            (Some(b), _) if on_screen(&b) => WindowBounds::Windowed(b),
            _ => WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx)),
        };
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(800.), px(480.))),
            titlebar: Some(system::frame().title_bar()),
            // The title bar is ours: it starts window moves itself.
            app_owns_titlebar_drag: true,
            window_decorations: Some(gpui::WindowDecorations::Client),
            // The name of the app's entry on desktops that have those.
            app_id: Some(dv_platform::app().name.into()),
            focus: !background,
            // Once it has something to show (see `entrance`).
            show: false,
            // A notched wheel never counts as GPUI's "high-rate input", so an unfocused
            // window under the pointer would scroll at 30 fps. It only draws on demand.
            inactive_frame_interval: None,
            window_background: backdrop::window_background(settings::settings(cx).background(theme::is_light())),
            ..Default::default()
        };
        #[cfg(feature = "bench")]
        let options = if bench_hook::active() {
            // Stay above other windows (hidden ones are throttled) and never cap frames.
            WindowOptions { kind: gpui::WindowKind::PopUp, show: true, inactive_frame_interval: None, low_power_frame_interval: None, ..options }
        } else {
            options
        };
        #[cfg(feature = "dev-tools")]
        let script = std::env::var("DV_SCRIPT").ok();
        #[cfg(feature = "dev-tools")]
        let options = if script.is_some() {
            // Off every screen, at the normal level: never in the user's way (screenshots
            // render offscreen), and never throttled for not being the active window.
            let right = cx.displays().iter().map(|d| f32::from(d.bounds().right())).fold(0., f32::max);
            let aside = Bounds::new(point(px(right + 400.), px(0.)), size(px(1440.), px(900.)));
            let bounds = dev::on_screen().map_or(aside, |size| Bounds::new(point(px(0.), px(0.)), size));
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), inactive_frame_interval: None, ..options }
        } else {
            options
        };
        let state = state.clone();
        let open = open.clone();
        let server = std::cell::RefCell::new(server);
        cx.on_app_quit(move |cx| {
            // Removes the socket file.
            server.borrow_mut().take();
            // Also with no window left.
            comments::finish_writes();
            drafts::flush_at_quit();
            let stop = dv_navigation::cancel();
            cx.background_executor().spawn(async move { stop() })
        })
        .detach();
        let opened = cx.open_window(options, move |window, cx| {
            // Light or dark with the system (when the setting says so).
            window.observe_window_appearance(|_, cx| settings::appearance_changed(cx)).detach();
            window.observe_button_layout_changed(|window, _| window.refresh()).detach();
            let workspace = cx.new(|cx| Workspace::new(state.clone(), open.clone(), window, cx));
            if !bench {
                entrance::begin(workspace.clone(), background, window, cx);
            }
            if !bench {
                workspace.update(cx, |ws, cx| ws.watch_disk(window, cx));
            }
            let ws = workspace.clone();
            window
                .spawn(cx, async move |cx| {
                    use futures::StreamExt;
                    while let Some(req) = rx.next().await {
                        cx.update(|window, cx| {
                            ws.update(cx, |ws, cx| match req {
                                dv_cli::ipc::Request::Open(open) => ws.handle_request(open, window, cx),
                                dv_cli::ipc::Request::Comments(repository) => ws.comments_changed(&repository, cx),
                                dv_cli::ipc::Request::Agents {} => agents::load(cx),
                            })
                        })
                        .ok();
                    }
                })
                .detach();
            #[cfg(feature = "dev-tools")]
            if let Some(s) = script.clone() {
                dev::hide_window(window);
                // Again once shown: opening a window brings it to the front.
                window.on_next_frame(|window, _| dev::hide_window(window));
                dev::run(s, workspace.clone(), window, cx);
                if let Some(dir) = std::env::var_os("DV_FILM") {
                    dev::film(dir, workspace.clone(), window, cx);
                }
            }
            cx.new(|cx| Root::new(workspace, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(e) = opened.await {
                // It would go on, and take the requests of `dv`, without a window to show them in.
                let why = system::desktop().why_no_window(&format!("{e:#}"));
                eprintln!("dv: can't open a window: {why}");
                let seen = dv_cli::tell_command(Err(&why)) || foreground;
                NO_WINDOW.set((!seen).then_some(why)).ok();
                cx.update(|cx| cx.quit());
            } else {
                dv_cli::tell_command(Ok(()));
            }
        })
        .detach();
        if !bench {
            backdrop::draw_thumbs_ahead(cx);
            editor::look_ahead(cx);
        }
        if !background {
            cx.activate(true);
        }
    });
    if let Some(unseen) = NO_WINDOW.get() {
        // An icon was clicked. What there was of the window is gone by now: while it is there, GNOME takes
        // the notification for one of a running app's, and removes it when the app ends.
        if let Some(why) = unseen {
            system::desktop().say_without_window(why);
        }
        std::process::exit(1);
    }
}

/// Set if no window could be opened: why, unless the user sees that already.
static NO_WINDOW: OnceLock<Option<String>> = OnceLock::new();

/// Set for scripted and benchmark runs (see `main`): nothing may activate the app.
pub static BACKGROUND: AtomicBool = AtomicBool::new(false);

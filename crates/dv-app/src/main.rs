//! `dv`: a native, read-only git diff viewer.

mod actions;
mod assets;
#[cfg(feature = "bench")]
mod bench_hook;
mod commit_search;
mod commits_view;
mod compare_bar;
mod context;
#[cfg(feature = "dev-tools")]
mod dev;
mod diff_pane;
mod editor;
mod palette;
mod persist;
mod requests;
mod review;
mod ruler;
mod side_panel;
mod sidebar;
mod switcher;
mod theme;
mod vlist;
mod workspace;

use gpui::{App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, point, px, size};
use gpui_component::Root;
use review::TabSpec;
use workspace::Workspace;

fn main() {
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

    // Later `dv` calls reach this app through its socket.
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<dv_cli::OpenRequest>();
    let socket = match std::env::var_os(dv_cli::ipc::SOCKET_ENV) {
        Some(p) if !p.is_empty() => p.into(),
        _ => persist::dir().join("dv.sock"),
    };
    let listen_tx = tx.clone();
    let server = if bench || foreground {
        None
    } else {
        match dv_cli::ipc::serve(&socket, move |mut req| {
            if let Some(p) = &req.path {
                req.path = Some(requests::toplevel(p)?);
            }
            listen_tx.unbounded_send(req).map_err(|_| "the app is closing".to_owned())
        }) {
            Ok(server) => Some(server),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // Another app started first: it shows this request instead.
                if let Some(req) = &request {
                    match dv_cli::ipc::send(&socket, req) {
                        Ok(true) => std::process::exit(0),
                        Ok(false) => {}
                        Err(e) => {
                            eprintln!("dv: {e}");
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
        let _ = tx.unbounded_send(req);
    }

    let state = persist::State::load(&persist::dir().join("workspace.json"));
    #[allow(unused_mut)]
    let mut open: Option<TabSpec> = None;
    #[cfg(feature = "bench")]
    let state = if bench_hook::install() {
        let (repo, spec) = dv_bench::fixture();
        open = Some(TabSpec { path: repo.path().to_owned(), explicit: Some(spec), ..TabSpec::default() });
        persist::State::default()
    } else {
        state
    };

    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        theme::apply(cx);
        actions::bind(cx);
        cx.on_action(|_: &actions::Quit, cx| cx.quit());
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
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: Some(point(px(18.), px(18.))),
            }),
            // The title bar is ours: it starts window moves itself.
            app_owns_titlebar_drag: true,
            focus: true,
            show: true,
            ..Default::default()
        };
        #[cfg(feature = "bench")]
        let options = if bench_hook::active() {
            // Stay above other windows (macOS throttles hidden ones) and never cap frames.
            WindowOptions { kind: gpui::WindowKind::PopUp, inactive_frame_interval: None, low_power_frame_interval: None, ..options }
        } else {
            options
        };
        #[cfg(feature = "dev-tools")]
        let script = std::env::var("DV_SCRIPT").ok();
        #[cfg(feature = "dev-tools")]
        let options = if script.is_some() {
            // Stay above other windows so frames keep rendering while scripted.
            WindowOptions { kind: gpui::WindowKind::PopUp, inactive_frame_interval: None, ..options }
        } else {
            options
        };
        let state = state.clone();
        let open = open.clone();
        let server = std::cell::RefCell::new(server);
        cx.on_app_quit(move |_| {
            // Removes the socket file.
            server.borrow_mut().take();
            async {}
        })
        .detach();
        cx.open_window(options, move |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state.clone(), open.clone(), window, cx));
            let ws = workspace.clone();
            window
                .spawn(cx, async move |cx| {
                    use futures::StreamExt;
                    while let Some(req) = rx.next().await {
                        cx.update(|window, cx| ws.update(cx, |ws, cx| ws.handle_request(req, window, cx))).ok();
                    }
                })
                .detach();
            #[cfg(feature = "dev-tools")]
            if let Some(s) = script.clone() {
                dev::run(s, workspace.clone(), window, cx);
            }
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

//! Development only (`--features dev-tools`): drive the app from a script and save
//! screenshots, to check the UI without screen-recording permission.
//!
//! `DV_SCRIPT="query:const;wait:300;shot:/tmp/a.png;action:next-file;shot:/tmp/b.png;quit"`
//!
//! Run it in this process with its own state: `DV_STATE_DIR=<dir> DV_SCRIPT=… dv open
//! <path> [CMP] --foreground` (without `--foreground`, `dv` hands off to a separate app).
//!
//! Steps: `wait:<ms>`, `query:<text>`, `palette:<text>` (type into the open palette),
//! `action:<name>`, `scroll:<px>`, `wip` (toggle the working tree), `loc:base|target`
//! (toggle local/remote), `mode:mb|direct`, `switch:<text>` (type into the ⌘K switcher),
//! `log:<label>` (print the ms since the previous `log`), `mem:<label>` (print the memory used),
//! `time-type:<text>` (type it, printing each key's time with its frame), `settled` (wait until
//! read and highlighted),
//! `sweep:<px>` (scroll through the whole diff), `layout:file|scroll`, `come-back` (as
//! when the app is activated again), `panel:files|commits`, `commit:all|wip|<n>` (1-based, as
//! listed: newest first), `file:<path>[:<line>]`, `expand:<gap>|end[:all]` (more context in the current
//! file), `gallery` (every shared piece of the interface), `settings[:<section>]` (opens them, at
//! `appearance|text|reading|editor|navigation`),
//! `shot:<path.png>`, `close` (the window), `quit`. Steps act on the active tab. The script starts once it
//! has loaded; steps that change the comparison or the commit wait for the new diff.
//!
//! `DV_FILM=<dir>` as well: how the window comes up. Prints when each of its parts arrives
//! (ms since the app started) and saves every picture that differs from the one before to
//! `<dir>`, named by its time; an empty `<dir>` only prints, which disturbs the times less.
//! A `film:<ms>` step films again, for that long from the step after it.
//!
//! `DV_SLOW=<what>:<ms>,…` as well: what is read in the background comes that much later, to see what
//! the app shows until then. The names are those given to `crate::pause`; `all` is each of them.
//!
//! `DV_KEYS=mac|pc` as well: the keys of that system, whichever this one is.
//!
//! `DV_WINDOW=<width>x<height>` as well: the window is on the screen, in its corner, and this large.
//! For a screen of its own (Xvfb's), where GPUI can't take pictures of a window: `log:` says when to
//! take one of the screen.
//!
//! `DV_LOG=warn|info|debug` as well: what the libraries under the app say, down to that level
//! (which graphics adapter GPUI takes, and why not another).

use crate::actions::*;
use crate::review::{LoadState, Review};
use crate::workspace::Workspace;
use gpui::{Action, App, AppContext, Entity, Focusable, Window};
use std::time::Duration;

/// How much of what the libraries say is printed, if more than their errors.
pub fn log_level() -> Option<log::LevelFilter> {
    std::env::var("DV_LOG").ok()?.parse().ok()
}

/// The size of the window if it is to be on the screen.
pub fn on_screen() -> Option<gpui::Size<gpui::Pixels>> {
    let asked = std::env::var("DV_WINDOW").ok()?;
    let (w, h) = asked.split_once('x')?;
    Some(gpui::size(gpui::px(w.parse().ok()?), gpui::px(h.parse().ok()?)))
}

/// Waits for as long as `DV_SLOW` says for `at`.
#[cfg(not(test))]
pub async fn pause(at: &str) {
    static SLOW: std::sync::LazyLock<Vec<(String, u64)>> = std::sync::LazyLock::new(|| {
        let asked = std::env::var("DV_SLOW").unwrap_or_default();
        asked.split(',').filter_map(|one| one.split_once(':')).filter_map(|(at, ms)| Some((at.to_owned(), ms.parse().ok()?))).collect()
    });
    let Some(&(_, ms)) = SLOW.iter().find(|(name, _)| name == at || name == "all") else { return };
    let (over, waits) = futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        over.send(()).ok();
    });
    waits.await.ok();
}

fn action(name: &str) -> Option<Box<dyn Action>> {
    Some(match name {
        "go-to-file" => Box::new(GoToFile),
        "commands" => Box::new(ShowCommands),
        "search" => Box::new(FocusSearch),
        "next-hunk" => Box::new(NextHunk),
        "prev-hunk" => Box::new(PrevHunk),
        "next-file" => Box::new(NextFile),
        "prev-file" => Box::new(PrevFile),
        "next-match" => Box::new(NextMatch),
        "prev-match" => Box::new(PrevMatch),
        "collapse-all" => Box::new(CollapseAllFiles),
        "expand-all" => Box::new(ExpandAllFiles),
        "collapse-folders" => Box::new(CollapseAllFolders),
        "page-down" => Box::new(PageDown),
        "palette-down" => Box::new(PaletteDown),
        "palette-confirm" => Box::new(PaletteConfirm),
        "dismiss" => Box::new(Dismiss),
        "compare" => Box::new(CompareOptions),
        "fetch" => Box::new(Fetch),
        "swap" => Box::new(SwapSides),
        "preset-1" => Box::new(PresetUncommitted),
        "preset-2" => Box::new(PresetLocalBase),
        "preset-3" => Box::new(PresetRemoteBase),
        "preset-4" => Box::new(PresetUpstream),
        "preset-5" => Box::new(PresetRemotePr),
        "switcher" => Box::new(OpenSwitcher),
        "open-in-editor" => Box::new(OpenInEditor),
        "view-split" => Box::new(ViewSplit),
        "next-commit" => Box::new(NextCommit),
        "prev-commit" => Box::new(PrevCommit),
        "view-unified" => Box::new(ViewUnified),
        "definition" => Box::new(GoToDefinition),
        "references" => Box::new(FindReferences),
        "search-repository" => Box::new(SearchRepository),
        "back" => Box::new(GoBack),
        "preview" => Box::new(TogglePreview),
        "forward" => Box::new(GoForward),
        "new-tab" => Box::new(NewTab),
        "close-tab" => Box::new(CloseTab),
        "next-tab" => Box::new(NextTab),
        "prev-tab" => Box::new(PrevTab),
        "toggle-sidebar" => Box::new(ToggleSidebar),
        "keys" => Box::new(ShowKeys),
        "palette-up" => Box::new(PaletteUp),
        "confirm-new-tab" => Box::new(PaletteConfirmNewTab),
        _ => return None,
    })
}

/// Whether the active tab is still loading (no tab: not loading), or the background.
fn loading(ws: &Entity<Workspace>, cx: &App) -> bool {
    crate::backdrop::drawing(cx) || ws.read(cx).active_review().is_some_and(|r| {
        let r = r.read(cx);
        r.started()
            && (matches!(r.state, LoadState::Loading)
                || matches!(r.commits, crate::commits_view::CommitsState::Loading)
                || r.selection != r.shown.sel
                || (r.searching_all_commits() && r.all_hits.is_none()))
    })
}

/// How long to wait after a step: `wait:<ms>` says, any other step 250 ms.
fn pause_ms(cmd: &str, arg: &str) -> u64 {
    match cmd {
        "wait" if !arg.is_empty() => arg.parse().unwrap_or(0),
        _ => 250,
    }
}

/// The keystroke that types `ch`.
fn key_name(ch: char) -> String {
    match ch {
        ' ' => "space".to_owned(),
        c if c.is_ascii_uppercase() => format!("shift-{}", c.to_ascii_lowercase()),
        c => c.to_string(),
    }
}

/// Keeps a scripted run's window out of the user's way: transparent, click-through, behind
/// every other window and out of window cycling. It still renders (screenshots come from
/// `render_to_image`, not the screen).
pub fn hide_window(window: &Window) {
    HIDDEN.store(crate::system::desktop().hide(window), std::sync::atomic::Ordering::Relaxed);
}

/// The window is hidden: it gets no frames of its own, so a script's waits draw them.
static HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// When the app started, as [`film`] counts.
pub static STARTED: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

/// Until when [`film`] films after a `film:<ms>` step; before one, the window's first seconds.
static FILM_UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// See `DV_FILM` above.
pub fn film(dir: std::ffi::OsString, ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let dir = std::path::PathBuf::from(dir);
            let (mut was, mut picture) = (String::new(), None);
            loop {
                let until = FILM_UNTIL.lock().unwrap().unwrap_or(*STARTED + Duration::from_secs(4));
                if std::time::Instant::now() >= until {
                    // Between scenes: the next one starts from its first picture.
                    (was, picture) = (String::new(), None);
                    cx.background_executor().timer(Duration::from_millis(5)).await;
                    if cx.update(|_, _| ()).is_err() {
                        return;
                    }
                    continue;
                }
                let ms = STARTED.elapsed().as_millis();
                let Ok((now, taken)) = cx.update(|window, cx| {
                    let taken = (!dir.as_os_str().is_empty())
                        .then(|| {
                            // Once it is up a hidden window gets no frames of its own: each is drawn here.
                            if !crate::entrance::opening(cx) {
                                window.refresh();
                                window.draw(cx).clear(cx);
                            }
                            window.render_to_image().ok()
                        })
                        .flatten();
                    (parts(&ws, cx), taken)
                }) else {
                    return;
                };
                if now != was {
                    eprintln!("dv film: {ms:>5} ms  {now}");
                    was = now;
                }
                if taken.is_some() && taken != picture {
                    picture = taken;
                    if let Some(p) = &picture {
                        let small = image::imageops::thumbnail(p, p.width() / 2, p.height() / 2);
                        let _ = small.save(dir.join(format!("{ms:05}.png")));
                    }
                }
                cx.background_executor().timer(Duration::from_millis(2)).await;
            }
        })
        .detach();
}

/// Which parts of the window are there.
fn parts(ws: &Entity<Workspace>, cx: &App) -> String {
    let w = ws.read(cx);
    let repos = w.repos.iter().filter(|r| r.info.is_some() || r.error.is_some()).count();
    let tab = w.active_review().map(|r| {
        let r = r.read(cx);
        let state = match r.state {
            LoadState::Loading => "loading",
            LoadState::Ready => "ready",
            LoadState::Failed(_) => "failed",
        };
        format!(
            "repository={} diff={state} commits={} comments={} highlighting={}",
            r.info.is_some(),
            !matches!(r.commits, crate::commits_view::CommitsState::Loading),
            r.comments.slots.len(),
            r.shown.doc.as_ref().is_some_and(|d| d.highlight_pending()),
        )
    });
    let shown = if crate::entrance::opening(cx) { "" } else { "SHOWN " };
    format!("{shown}background={} repositories={repos}/{} {}", !crate::backdrop::drawing(cx), w.repos.len(), tab.unwrap_or_default())
}

pub fn run(script: String, ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let timer = |ms: u64, cx: &mut gpui::AsyncWindowContext| cx.background_executor().timer(Duration::from_millis(ms));
            loop {
                timer(50, cx).await;
                if !cx.update(|_, cx| loading(&ws, cx)).unwrap_or(false) {
                    break;
                }
            }
            timer(300, cx).await;
            let mut last = std::time::Instant::now();
            for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                let (cmd, arg) = step.split_once(':').unwrap_or((step, ""));
                if cmd == "log" {
                    // Time since the previous `log` step (the steps between, and their loads).
                    eprintln!("dv script: {arg} {} ms", last.elapsed().as_millis());
                    last = std::time::Instant::now();
                    continue;
                }
                if cmd == "film" {
                    *FILM_UNTIL.lock().unwrap() = Some(std::time::Instant::now() + Duration::from_millis(arg.parse().unwrap_or(1000)));
                    // What there is before the next step is its first picture.
                    timer(60, cx).await;
                    continue;
                }
                if cmd == "fling" {
                    fling(arg, cx).await;
                    continue;
                }
                if cmd == "mem" {
                    let used = crate::system::desktop().memory().unwrap_or_else(|| "?".into());
                    eprintln!("dv script: {arg} {used}");
                    continue;
                }
                // `time-type:<text>`: each character as `type` types it, and how long it takes with
                // what it sets off (a field tells of its change once the key's own update is over:
                // the search then) and the frame that shows that.
                if cmd == "time-type" {
                    for ch in arg.chars() {
                        let start = std::time::Instant::now();
                        let typed = cx.update(|window, cx| {
                            if let Ok(k) = gpui::Keystroke::parse_with_os(&key_name(ch), gpui::OperatingSystem::Mac) {
                                window.dispatch_keystroke(k, cx);
                            }
                        });
                        let drawn = cx.update(|window, cx| {
                            window.refresh();
                            window.draw(cx).clear(cx);
                        });
                        if typed.is_ok() && drawn.is_ok() {
                            eprintln!("dv script: key {ch:?} {:.1} ms", start.elapsed().as_secs_f64() * 1000.);
                        }
                        timer(150, cx).await;
                    }
                    continue;
                }
                // `settled`: waits until what is shown is read and highlighted, two minutes at most.
                if cmd == "settled" {
                    let start = std::time::Instant::now();
                    while start.elapsed() < Duration::from_secs(120) {
                        let busy = cx.update(|_, cx| {
                            loading(&ws, cx) || ws.read(cx).active_review().is_some_and(|r| r.read(cx).shown.doc.as_ref().is_some_and(|d| d.highlight_pending()))
                        });
                        if !busy.unwrap_or(false) {
                            break;
                        }
                        if HIDDEN.load(std::sync::atomic::Ordering::Relaxed) {
                            let _ = cx.update(|window, cx| {
                                window.refresh();
                                window.draw(cx).clear(cx);
                            });
                        }
                        timer(20, cx).await;
                    }
                    eprintln!("dv script: settled after {} ms", start.elapsed().as_millis());
                    continue;
                }
                // `sweep:<px>`: the whole diff, that far at a time.
                if cmd == "sweep" {
                    let step: f32 = arg.parse().unwrap_or(900.);
                    let mut y = 0.;
                    loop {
                        let done = cx.update(|_, cx| {
                            let review = ws.read(cx).active_review().cloned()?;
                            review.update(cx, |r, cx| {
                                r.set_scroll_y(y);
                                cx.notify();
                                Some(y > r.shown.layout.total())
                            })
                        });
                        if done.ok().flatten().unwrap_or(true) {
                            break;
                        }
                        y += step;
                        timer(16, cx).await;
                    }
                    continue;
                }
                let ms = pause_ms(cmd, arg);
                let arg = arg.to_owned();
                let ws2 = ws.clone();
                let result = cx.update(move |window, cx| -> Result<(), String> {
                    let ws = ws2;
                    let active: Option<Entity<Review>> = ws.read(cx).active_review().cloned();
                    let review = || active.clone().ok_or_else(|| "no tab".to_owned());
                    match cmd {
                        "wait" => {}
                        "query" => review()?.update(cx, |r, cx| r.set_query_text(&arg, window, cx)),
                        "switch" => {
                            if let Some(s) = ws.read(cx).switcher().cloned() {
                                let input = s.read(cx).input.clone();
                                input.update(cx, |i, cx| i.set_value(arg.as_str(), window, cx));
                                s.update(cx, |s, cx| {
                                    s.refilter(&arg);
                                    cx.notify();
                                });
                            }
                        }
                        "palette" => review()?.update(cx, |r, cx| {
                            if let Some(p) = r.palette.clone() {
                                let input = p.read(cx).input.clone();
                                input.update(cx, |s, cx| s.set_value(arg.as_str(), window, cx));
                                // `set_value` doesn't emit the change event typing does.
                                p.update(cx, |p, cx| {
                                    p.refilter(&arg, cx);
                                    cx.notify();
                                });
                            }
                        }),
                        "action" => window.dispatch_action(action(&arg).ok_or(format!("unknown action {arg}"))?, cx),
                        "layout" => ws.update(cx, |w, cx| w.set_one_file(arg == "file", cx)),
                        // What coming back to the app does (a scripted window never activates).
                        "come-back" => ws.update(cx, |w, cx| w.refresh_tabs(cx)),
                        "wip" => review()?.update(cx, |r, cx| r.toggle_wip(cx)),
                        // file:<path>[:<new-side line>]
                        "file" => review()?.update(cx, |r, cx| {
                            let (path, line) = match arg.rsplit_once(':') {
                                Some((p, l)) if l.parse::<u32>().is_ok() => (p.to_owned(), l.parse().ok()),
                                _ => (arg.clone(), None),
                            };
                            r.show_file(path, line, cx)
                        }),
                        // `open:<path>`: a file of the version shown, whole, in its own tab.
                        "open" => review()?.update(cx, |r, cx| {
                            let version = r.version(false).ok_or("no version")?;
                            cx.emit(crate::review::ReviewEvent::OpenFile { file: crate::file_tab::FileRef { path: arg, version }, line: None, keep: false, preview: None });
                            Ok::<_, String>(())
                        })?,
                        // expand:<gap>[:all] on the current file; gap "end" = after the last hunk.
                        "expand" => review()?.update(cx, |r, cx| {
                            let Some(f) = r.current_file() else { return };
                            let mut parts = arg.split(':');
                            let gap = match parts.next() {
                                Some("end") => r.shown.doc.as_ref().map_or(0, |d| d.diff.files[f].hunks.len()),
                                g => g.and_then(|g| g.parse().ok()).unwrap_or(0),
                            };
                            r.expand(f, gap, parts.next() == Some("all"), cx)
                        }),
                        "panel" => review()?.update(cx, |r, cx| {
                            use crate::commits_view::Panel;
                            r.set_panel(
                                match arg.as_str() {
                                    "commits" => Panel::Commits,
                                    "comments" => Panel::Comments,
                                    _ => Panel::Files,
                                },
                                cx,
                            )
                        }),
                        // commit:all | commit:since | commit:wip | commit:<n> (1-based, as listed: newest first)
                        "commit" => review()?.update(cx, |r, cx| {
                            use crate::commits_view::{CommitsState, Selection};
                            let sel = match arg.as_str() {
                                "all" => Selection::All,
                                "since" => Selection::Since,
                                "wip" => Selection::Wip,
                                n => {
                                    let nth = n.parse::<usize>().unwrap_or(1).max(1) - 1;
                                    let commit = if let CommitsState::Ready(c) = &r.commits { c.list.iter().rev().nth(nth) } else { None };
                                    commit.map_or(Selection::All, |c| Selection::Commit(c.sha.clone()))
                                }
                            };
                            r.select(sel, cx)
                        }),
                        "loc" => review()?.update(cx, |r, cx| r.toggle_loc(arg == "base", cx)),
                        "mode" => review()?.update(cx, |r, cx| r.set_merge_base(arg == "mb", cx)),
                        "scroll" => review()?.update(cx, |r, cx| {
                            r.set_scroll_y(arg.parse().unwrap_or(0.));
                            cx.notify();
                        }),
                        "shot" => {}
                        "quit" => cx.quit(),
                        // As the window's close button does.
                        "close" => window.remove_window(),
                        // Every shared piece of the interface (`gallery.rs`); again: closes it.
                        "gallery" => ws.update(cx, |w, cx| {
                            w.gallery = if w.gallery.is_some() { None } else { Some(cx.new(|cx| crate::gallery::Gallery::new(window, cx))) };
                            cx.notify();
                        }),
                        // Real input, as the platform delivers it (window coordinates).
                        "click" | "click2" | "click3" | "rclick" | "hover" | "drag" | "down" | "move" | "up" | "wheel" | "wheel-lines" | "key" => {
                            input(cmd, &arg, window, cx)?
                        }
                        "clipboard" => {
                            let text = crate::menus::SCRIPT_CLIPBOARD.lock().unwrap().clone();
                            eprintln!("dv script: clipboard {text:?}");
                        }
                        "filter" => review()?.update(cx, |r, cx| r.set_filter_for_script(&arg, window, cx)),
                        // `setting:word_wrap=true`: any field of settings.json, as JSON.
                        "setting" => {
                            let (k, v) = arg.split_once('=').ok_or("setting needs key=value")?;
                            let mut j = serde_json::to_value(crate::settings::settings(cx)).map_err(|e| e.to_string())?;
                            j[k] = serde_json::from_str(v).unwrap_or_else(|_| serde_json::Value::String(v.to_owned()));
                            let next: crate::persist::Settings = serde_json::from_value(j).map_err(|e| e.to_string())?;
                            crate::settings::update(cx, |s| *s = next);
                        }
                        "settings" => ws.update(cx, |w, cx| {
                            w.open_settings(window, cx);
                            let section = crate::settings::Section::ALL.into_iter().find(|s| s.id() == arg);
                            if let Some((view, section)) = w.settings().cloned().zip(section) {
                                view.update(cx, |s, cx| s.show(section, cx));
                            }
                        }),
                        // `resize:1920,972`
                        "resize" => {
                            let (w, h) = arg.split_once(',').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or("resize needs w,h")?;
                            window.resize(gpui::size(gpui::px(w), gpui::px(h)));
                        }
                        "find" => review()?.update(cx, |r, cx| r.set_find_text(&arg, window, cx)),
                        "pick" => review()?.update(cx, |r, cx| r.set_picker_text(&arg, window, cx)),
                        // A key, then the diff's scroll position every ~16 ms (see below).
                        "trace-key" => input("key", &arg, window, cx)?,
                        // `type:<text>`: each character as typed, the way the keyboard does it
                        // (key bindings first, then the focused field).
                        "type" => {
                            for ch in arg.chars() {
                                let k = gpui::Keystroke::parse_with_os(&key_name(ch), gpui::OperatingSystem::Mac).map_err(|e| format!("{e:?}"))?;
                                window.dispatch_keystroke(k, cx);
                            }
                        }
                        "dump" => {
                            let b = window.bounds();
                            eprintln!(
                                "dv script: window at {:.0},{:.0} {:.0}×{:.0} active={} light={} system={:?}",
                                f32::from(b.origin.x),
                                f32::from(b.origin.y),
                                f32::from(b.size.width),
                                f32::from(b.size.height),
                                window.is_window_active(),
                                crate::theme::is_light(),
                                cx.window_appearance(),
                            );
                            let r = review()?;
                            let r = r.read(cx);
                            let focus = if r.diff_focus.is_focused(window) {
                                "diff"
                            } else if r.search_input.read(cx).focus_handle(cx).is_focused(window) {
                                "search"
                            } else if window.focused(cx).is_some() {
                                "other"
                            } else {
                                "none"
                            };
                            let w = ws.read(cx);
                            eprintln!(
                                "dv script: dump sel={:?} xs={:?} spec={:?} picker={:?} find={:?} focus={focus} query={:?} diff_y={:.0} side_y={:.0} tabs={:?} active={} panels={:?} mode={:?} filter={:?} shown={} matches={} x={:.0} total_h={:.0} area_w={:.0} wrap={:?} hl={:?} cur_top={:?}",
                                r.selection_text().map(|t| t.chars().take(80).collect::<String>()),
                                {
                                    let mut xs: Vec<(usize, i64)> = r.shown.scroll_x.iter().map(|(&f, &x)| (f, x.round() as i64)).collect();
                                    xs.sort_unstable();
                                    xs
                                },
                                r.spec().map(|s| format!("{}{}{:?}", s.base, if s.merge_base { "..." } else { ".." }, s.target)),
                                r.ref_picker.as_ref().map(|p| (p.side, p.items.len(), p.selected, p.error.clone())),
                                r.find.as_ref().map(|f| (f.file, f.query.clone(), f.current, f.result.matches.len())),
                                r.query,
                                r.scroll_y(),
                                f32::from(-r.list_scroll().offset().y),
                                w.tab_labels(cx),
                                w.active,
                                crate::ui::panels(cx),
                                r.filter_open,
                                r.filter.text,
                                r.shown.doc.as_ref().map_or(0, |d| d.order.len()),
                                r.search.matches.len(),
                                r.current_file().map_or(0., |f| r.file_x(f)),
                                r.shown.layout.total(),
                                r.area_w,
                                r.current_file().and_then(|f| r.file_wrap_cols(f)),
                                // Still highlighting, and the current file's spans.
                                r.shown.doc.as_ref().map(|d| (
                                    d.highlight_pending(),
                                    r.current_file().and_then(|f| d.diff.files.get(f)).map_or(0, |f| f.line_range().map(|l| d.highlights.line(l as usize).len()).sum::<usize>()),
                                )),
                                r.current_file().and_then(|f| r.shown.doc.as_ref().map(|d| (f, r.shown.layout.top(d.file_rows[f] as usize)))),
                            );
                        }
                        other => return Err(format!("unknown step {other}")),
                    }
                    Ok(())
                });
                if let Ok(Err(e)) = result {
                    eprintln!("dv script: {e}");
                }
                if cmd == "trace-key" {
                    let mut ys = Vec::new();
                    for _ in 0..16 {
                        timer(16, cx).await;
                        ys.push(cx.update(|_, cx| ws.read(cx).active_review().map_or(0., |r| r.read(cx).scroll_y())).unwrap_or(0.));
                    }
                    eprintln!("dv script: trace {:?}", ys.iter().map(|y| y.round() as i64).collect::<Vec<_>>());
                }
                if HIDDEN.load(std::sync::atomic::Ordering::Relaxed) {
                    // Frames as a shown window has them, for what is done as it is drawn (a list
                    // read once it is shown).
                    let until = std::time::Instant::now() + Duration::from_millis(ms);
                    while let Some(left) = until.checked_duration_since(std::time::Instant::now()).filter(|d| !d.is_zero()) {
                        timer((left.as_millis() as u64).min(50), cx).await;
                        let _ = cx.update(|window, cx| {
                            if !crate::entrance::opening(cx) {
                                frame(window, cx);
                            }
                        });
                    }
                } else {
                    timer(ms, cx).await;
                }
                // Let a comparison change finish loading.
                for _ in 0..200 {
                    if !cx.update(|_, cx| loading(&ws, cx)).unwrap_or(false) {
                        break;
                    }
                    timer(50, cx).await;
                }
                if cmd == "shot" {
                    let path = step[5..].to_owned();
                    let saved = cx.update(|window, cx| {
                        // A hidden window may not have had a frame since the last step.
                        frame(window, cx);
                        window.render_to_image().map_err(|e| e.to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string()))
                    });
                    match saved {
                        Ok(Ok(())) => eprintln!("dv script: saved {path}"),
                        Ok(Err(e)) => eprintln!("dv script: screenshot failed: {e}"),
                        Err(e) => eprintln!("dv script: screenshot failed: {e}"),
                    }
                }
            }
        })
        .detach();
}

/// A frame as a shown window has it: what hasn't changed stays as it was drawn, for a picture to
/// show also what should have been drawn again and wasn't.
fn frame(window: &mut Window, cx: &mut App) {
    window.simulate_next_frame(cx);
    window.draw(cx).clear(cx);
}

/// `fling:x,y,speed,ms,hz[,lines]`: a scroll gesture at (x, y) as a trackpad sends it: an
/// event every 1/hz s for `ms`, at `speed` px/s held for the first third, then easing off
/// like momentum. With `lines`, the deltas are mouse-wheel lines (of 40 px) instead.
async fn fling(arg: &str, cx: &mut gpui::AsyncWindowContext) {
    use gpui::{PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, point, px};
    let n: Vec<f32> = arg.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let [x, y, speed, ms, hz] = n[..5] else {
        eprintln!("dv script: fling needs x,y,speed,ms,hz");
        return;
    };
    let lines = arg.ends_with("lines");
    let _ = cx.update(|window, cx| {
        let pointer = gpui::MouseMoveEvent { position: point(px(x), px(y)), pressed_button: None, modifiers: Default::default() };
        window.dispatch_event(PlatformInput::MouseMove(pointer), cx);
    });
    let start = std::time::Instant::now();
    let dt = 1. / hz;
    let mut v = speed;
    let mut k = 0u32;
    loop {
        let t = k as f32 * dt;
        if t * 1000. > ms {
            break;
        }
        if t * 1000. > ms / 3. {
            v *= 0.5f32.powf(dt / 0.12);
        }
        let d = v * dt;
        let delta = if lines { ScrollDelta::Lines(point(0., -d / 40.)) } else { ScrollDelta::Pixels(point(px(0.), px(-d))) };
        let phase = if k == 0 { TouchPhase::Started } else { TouchPhase::Moved };
        // Stamped when it was due, as AppKit stamps real events.
        let due = start + std::time::Duration::from_secs_f32(t);
        crate::smooth::SCRIPT_EVENT_TIME.set(Some(due));
        let _ = cx.update(|window, cx| {
            window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: point(px(x), px(y)), delta, touch_phase: phase, ..Default::default() }), cx);
        });
        crate::smooth::SCRIPT_EVENT_TIME.set(None);
        k += 1;
        let next = start + std::time::Duration::from_secs_f32(k as f32 * dt);
        if let Some(wait) = next.checked_duration_since(std::time::Instant::now()) {
            cx.background_executor().timer(wait).await;
        }
    }
}

/// `click:x,y[,cmd|shift|alt]`, `hover:x,y`, `drag:x1,y1,x2,y2`, `wheel:x,y,dy` (pixels, like a trackpad),
/// `wheel-lines:x,y,lines` (like a mouse wheel), `key:<keystroke>` (e.g. `j`, `cmd-b`).
fn input(cmd: &str, arg: &str, window: &mut Window, cx: &mut App) -> Result<(), String> {
    use gpui::{
        Keystroke, KeyDownEvent, KeyUpEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
        PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, point, px,
    };
    let nums: Vec<f32> = arg.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let at = |i: usize| point(px(nums[i]), px(nums[i + 1]));
    let mods = Modifiers {
        platform: arg.contains("cmd"),
        shift: arg.contains("shift"),
        alt: arg.contains("alt"),
        ..Default::default()
    };
    let need = |n: usize| if nums.len() < n { Err(format!("{cmd} needs {n} numbers")) } else { Ok(()) };
    let send = |e: PlatformInput, window: &mut Window, cx: &mut App| {
        window.dispatch_event(e, cx);
    };
    match cmd {
        "hover" => {
            need(2)?;
            send(PlatformInput::MouseMove(MouseMoveEvent { position: at(0), pressed_button: None, modifiers: mods }), window, cx);
        }
        "click" | "click2" | "click3" | "rclick" => {
            need(2)?;
            let p = at(0);
            let (button, n) = match cmd {
                "click2" => (MouseButton::Left, 2),
                "click3" => (MouseButton::Left, 3),
                "rclick" => (MouseButton::Right, 1),
                _ => (MouseButton::Left, 1),
            };
            send(PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: None, modifiers: mods }), window, cx);
            for k in 1..=n {
                send(PlatformInput::MouseDown(MouseDownEvent { button, position: p, modifiers: mods, click_count: k, first_mouse: false }), window, cx);
                send(PlatformInput::MouseUp(MouseUpEvent { button, position: p, modifiers: mods, click_count: k }), window, cx);
            }
        }
        "drag" => {
            need(4)?;
            let (a, b) = (at(0), at(2));
            send(PlatformInput::MouseMove(MouseMoveEvent { position: a, pressed_button: None, modifiers: mods }), window, cx);
            send(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: a, modifiers: mods, click_count: 1, first_mouse: false }), window, cx);
            for k in 1..=12 {
                let t = k as f32 / 12.;
                let p = point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                send(PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: Some(MouseButton::Left), modifiers: mods }), window, cx);
            }
            send(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: b, modifiers: mods, click_count: 1 }), window, cx);
        }
        // A press, a held move and a release as separate steps, so frames render between them.
        "down" => {
            need(2)?;
            send(PlatformInput::MouseMove(MouseMoveEvent { position: at(0), pressed_button: None, modifiers: mods }), window, cx);
            send(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at(0), modifiers: mods, click_count: 1, first_mouse: false }), window, cx);
        }
        "move" => {
            need(2)?;
            send(PlatformInput::MouseMove(MouseMoveEvent { position: at(0), pressed_button: Some(MouseButton::Left), modifiers: mods }), window, cx);
        }
        "up" => {
            need(2)?;
            send(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at(0), modifiers: mods, click_count: 1 }), window, cx);
        }
        "wheel" | "wheel-lines" => {
            need(3)?;
            let delta = if cmd == "wheel" { ScrollDelta::Pixels(point(px(0.), px(-nums[2]))) } else { ScrollDelta::Lines(point(0., -nums[2])) };
            send(PlatformInput::MouseMove(MouseMoveEvent { position: at(0), pressed_button: None, modifiers: mods }), window, cx);
            send(
                PlatformInput::Scroll(ScrollEvent { position: at(0), delta, modifiers: mods, touch_phase: TouchPhase::Moved, ..Default::default() }),
                window,
                cx,
            );
        }
        _ => {
            let k = Keystroke::parse_with_os(arg, gpui::OperatingSystem::Mac).map_err(|e| format!("{e:?}"))?;
            send(PlatformInput::KeyDown(KeyDownEvent { keystroke: k.clone(), is_held: false, prefer_character_input: false }), window, cx);
            send(PlatformInput::KeyUp(KeyUpEvent { keystroke: k }), window, cx);
        }
    }
    window.refresh();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_says_how_long_to_wait_after_it() {
        let step = |s: &str| {
            let (cmd, arg) = s.split_once(':').unwrap_or((s, ""));
            pause_ms(cmd, arg)
        };
        assert_eq!(step("wait:300"), 300);
        assert_eq!(step("wait"), 250);
        assert_eq!(step("shot:/tmp/a.png"), 250);
    }
}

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
//! `log:<label>` (print the ms since the previous `log`), `layout:file|scroll`, `panel:files|commits`, `commit:all|wip|<n>` (1-based, oldest
//! first), `file:<path>[:<line>]`, `expand:<gap>|end[:all]` (more context in the current
//! file), `shot:<path.png>`, `quit`. Steps act on the active tab. The script starts once it
//! has loaded; steps that change the comparison or the commit wait for the new diff.

use crate::actions::*;
use crate::review::{LoadState, Review};
use crate::workspace::Workspace;
use gpui::{Action, App, Entity, Window};
use std::time::Duration;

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
        "new-tab" => Box::new(NewTab),
        "close-tab" => Box::new(CloseTab),
        "next-tab" => Box::new(NextTab),
        "prev-tab" => Box::new(PrevTab),
        "toggle-sidebar" => Box::new(ToggleSidebar),
        "palette-up" => Box::new(PaletteUp),
        "confirm-new-tab" => Box::new(PaletteConfirmNewTab),
        _ => return None,
    })
}

/// Whether the active tab is still loading (no tab: not loading).
fn loading(ws: &Entity<Workspace>, cx: &App) -> bool {
    ws.read(cx).active_review().is_some_and(|r| {
        let r = r.read(cx);
        r.started()
            && (matches!(r.state, LoadState::Loading)
                || matches!(r.commits, crate::commits_view::CommitsState::Loading)
                || r.selection != r.shown
                || (r.searching_all_commits() && r.all_hits.is_none()))
    })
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
                                    p.refilter(&arg);
                                    cx.notify();
                                });
                            }
                        }),
                        "action" => window.dispatch_action(action(&arg).ok_or(format!("unknown action {arg}"))?, cx),
                        "layout" => ws.update(cx, |w, cx| w.set_one_file(arg == "file", cx)),
                        "wip" => review()?.update(cx, |r, cx| r.toggle_wip(cx)),
                        // file:<path>[:<new-side line>]
                        "file" => review()?.update(cx, |r, cx| {
                            let (path, line) = match arg.rsplit_once(':') {
                                Some((p, l)) if l.parse::<u32>().is_ok() => (p.to_owned(), l.parse().ok()),
                                _ => (arg.clone(), None),
                            };
                            r.show_file(path, line, cx)
                        }),
                        // expand:<gap>[:all] on the current file; gap "end" = after the last hunk.
                        "expand" => review()?.update(cx, |r, cx| {
                            let Some(f) = r.current_file() else { return };
                            let mut parts = arg.split(':');
                            let gap = match parts.next() {
                                Some("end") => r.doc.as_ref().map_or(0, |d| d.diff.files[f].hunks.len()),
                                g => g.and_then(|g| g.parse().ok()).unwrap_or(0),
                            };
                            r.expand(f, gap, parts.next() == Some("all"), cx)
                        }),
                        "panel" => review()?.update(cx, |r, cx| {
                            r.set_panel(if arg == "commits" { crate::commits_view::Panel::Commits } else { crate::commits_view::Panel::Files }, cx)
                        }),
                        // commit:all | commit:wip | commit:<n> (1-based, oldest first)
                        "commit" => review()?.update(cx, |r, cx| {
                            use crate::commits_view::Selection;
                            let sel = match arg.as_str() {
                                "all" => Selection::All,
                                "wip" => Selection::Wip,
                                n => Selection::Commit(n.parse::<usize>().unwrap_or(1).saturating_sub(1)),
                            };
                            r.select(sel, cx)
                        }),
                        "loc" => review()?.update(cx, |r, cx| r.toggle_loc(arg == "base", cx)),
                        "mode" => review()?.update(cx, |r, cx| r.set_merge_base(arg == "mb", cx)),
                        "scroll" => review()?.update(cx, |r, cx| {
                            r.set_scroll_y(arg.parse().unwrap_or(0.));
                            cx.notify();
                        }),
                        "shot" => {
                            window.refresh();
                        }
                        "quit" => cx.quit(),
                        other => return Err(format!("unknown step {other}")),
                    }
                    Ok(())
                });
                if let Ok(Err(e)) = result {
                    eprintln!("dv script: {e}");
                }
                let ms = if cmd == "wait" { step[5..].parse().unwrap_or(0) } else { 250 };
                timer(ms, cx).await;
                // Let a comparison change finish loading.
                for _ in 0..200 {
                    if !cx.update(|_, cx| loading(&ws, cx)).unwrap_or(false) {
                        break;
                    }
                    timer(50, cx).await;
                }
                if cmd == "shot" {
                    let path = step[5..].to_owned();
                    let saved = cx.update(|window, _| window.render_to_image().map_err(|e| e.to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string())));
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

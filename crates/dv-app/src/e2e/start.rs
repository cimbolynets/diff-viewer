//! The window without tabs: what was reviewed last, and the ways to the first review.

use super::*;

fn shown(cx: &mut VisualTestContext, name: &'static str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(name)
}

fn close_all(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    while !ws.read_with(cx, |w, _| w.tabs.is_empty()) {
        cx.press("cmd-w");
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_branch_opens_as_it_was_compared_last(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    let spec = active(&ws, cx).read_with(cx, |r, cx| r.tab_spec(cx));
    close_all(&ws, cx);
    assert!(shown(cx, "start-branch-0").is_some() && shown(cx, "start-branch-1").is_none());
    let (branch, ways) = (shown(cx, "start-branch-0").unwrap(), shown(cx, "start-open").unwrap());
    assert!(branch.bottom() < ways.top());
    click(cx, "start-branch-0");
    active(&ws, cx).read_with(cx, |r, cx| {
        assert_eq!(r.tab_spec(cx).explicit, spec.explicit);
        assert_eq!(r.shown.doc.as_ref().unwrap().diff.files.len(), 3);
    });
}

/// One checkout, which had another branch each time.
#[gpui::test]
fn a_branch_opens_though_another_one_is_checked_out(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    ws.update(cx, |w, _| w.recents.clear());
    let compared = TabSpec { path: repo.path.clone(), comparison: Some(dv_core::compare::Comparison::new(dv_core::compare::Preset::LocalBase)), ..TabSpec::default() };
    active(&ws, cx).update(cx, |r, cx| r.apply(&compared, cx));
    cx.run_until_parked();
    git(&repo.path, &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path.join("other.txt"), "other\n").unwrap();
    git(&repo.path, &["add", "-A"]);
    git(&repo.path, &["commit", "-q", "-m", "other"]);
    refresh(&active(&ws, cx), cx);
    ws.update(cx, |w, cx| w.refresh_repos(cx));
    cx.run_until_parked();
    close_all(&ws, cx);
    let names = ws.read_with(cx, |w, _| w.recents.iter().map(|r| r.named().1.to_owned()).collect::<Vec<_>>());
    assert_eq!(names, ["other", "feature"]);
    for (i, name) in ["start-branch-1", "start-branch-0"].into_iter().zip(["feature", "other"]) {
        click(cx, i);
        active(&ws, cx).read_with(cx, |r, _| {
            let files = &r.shown.doc.as_ref().unwrap().diff.files;
            assert_eq!((r.subject.as_ref().unwrap().branch.as_str(), files.iter().any(|f| f.path() == "other.txt")), (name, name == "other"));
        });
        close_all(&ws, cx);
        ws.update(cx, |w, _| w.recents.sort_by_key(|r| r.named().1 == "feature"));
    }
}

#[gpui::test]
fn the_ways_to_a_branch_are_there_without_a_tab(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    close_all(&ws, cx);
    click(cx, "start-open");
    assert!(ws.read_with(cx, |w, _| w.switcher().is_some()));
    cx.press("escape");
    ws.update(cx, |w, cx| {
        w.recents.clear();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(shown(cx, "start-open").is_some() && shown(cx, "start-add").is_some());
    ws.update(cx, |w, cx| {
        w.repos.clear();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(shown(cx, "start-open").is_none() && shown(cx, "start-add").is_some(), "there is nothing to open yet");
}

fn named(cx: &mut VisualTestContext, name: &str, i: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(format!("{name}-{i}").into_boxed_str()))
}

/// Saves reviews of `branches`, each with the folder of its repository, the latest first.
fn reviewed(ws: &Entity<Workspace>, branches: &[(&str, String)], cx: &mut VisualTestContext) {
    ws.update(cx, |w, cx| {
        let one = w.recents[0].clone();
        w.recents = branches.iter().map(|(repo, label)| crate::persist::Recent { repo: repo.into(), label: label.clone(), ..one.clone() }).collect();
        cx.notify();
    });
    cx.run_until_parked();
}

/// Two repositories may have the same name.
#[gpui::test]
fn the_branches_are_in_the_middle_each_under_its_repository(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    close_all(&ws, cx);
    let long = format!("atlas › feature/{}", "offline-maps-".repeat(9));
    reviewed(&ws, &[("/a/atlas", "atlas › one".into()), ("/relay", "relay › two".into()), ("/b/atlas", "atlas › three".into()), ("/a/atlas", long)], cx);
    for (w, sidebar) in [(1440., true), (1440., false), (960., false), (640., true)] {
        cx.simulate_resize(size(px(w), px(900.)));
        if cx.update(|_, cx| crate::ui::panels(cx).sidebar_open) != sidebar {
            ws.update(cx, |w, cx| w.toggle_sidebar(cx));
        }
        cx.run_until_parked();
        let left = if sidebar { cx.update(|_, cx| crate::ui::panels(cx).sidebar_w) } else { 0. };
        let repos = [0, 1, 2].map(|i| named(cx, "start-repo", i).unwrap());
        let branches = [0, 1, 2, 3].map(|i| named(cx, "start-branch", i).unwrap());
        assert!(named(cx, "start-repo", 3).is_none() && named(cx, "start-branch", 4).is_none());
        for b in branches {
            assert!((b.center().x - px((left + w) / 2.)).abs() < px(1.) && b.size.width == branches[0].size.width, "{b:?} in {w} beside {left}");
            assert!(b.left() > px(left + 90.), "the lines have no room beside {b:?} in {w}");
        }
        let down = [repos[0], branches[0], branches[1], repos[1], branches[2], repos[2], branches[3]];
        assert!(down.windows(2).all(|d| d[0].bottom() < d[1].top()), "{down:?}");
        assert!(repos.iter().all(|r| r.left() == branches[0].left()), "{repos:?}");
    }
}

#[gpui::test]
fn a_low_window_has_fewer_branches_and_a_narrow_one_all_of_each(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    close_all(&ws, cx);
    for (repos, sizes) in [(1, [(1440., 900., 6), (1440., 400., 3), (800., 900., 6), (640., 700., 6)]), (8, [(1440., 900., 6), (1440., 400., 2), (800., 900., 6), (640., 700., 5)])] {
        let folders = (0..8).map(|i| format!("/atlas-{}", i % repos)).collect::<Vec<_>>();
        let all = folders.iter().enumerate().map(|(i, f)| (f.as_str(), format!("atlas › feature/{i}{}", "-long".repeat(3 * i)))).collect::<Vec<_>>();
        reviewed(&ws, &all, cx);
        for (w, h, n) in sizes {
            cx.simulate_resize(size(px(w), px(h)));
            cx.run_until_parked();
            let branches = (0..8).filter_map(|i| named(cx, "start-branch", i)).collect::<Vec<_>>();
            assert_eq!(branches.len(), n, "of {repos} repositories in {w} × {h}");
            assert!(named(cx, "start-repo", 0).unwrap().top() > px(crate::theme::TITLE_BAR_H) && shown(cx, "start-add").unwrap().bottom() < px(h), "{w} × {h}");
            assert!(branches.iter().all(|b| b.right() <= px(w) && b.size.width >= px(120.)), "{branches:?} in {w} × {h}");
        }
    }
}

#[gpui::test]
fn large_text_fits_into_a_low_window(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    close_all(&ws, cx);
    let all = [1, 2, 2, 2, 3, 3].iter().enumerate().map(|(i, r)| (format!("/{r}"), format!("{r} › {i}"))).collect::<Vec<_>>();
    reviewed(&ws, &all.iter().map(|(repo, label)| (repo.as_str(), label.clone())).collect::<Vec<_>>(), cx);
    for font in [11., 13., 14., 16.] {
        cx.update(|_, cx| crate::settings::update(cx, |s| s.ui_font_size = font));
        for h in (300..900).step_by(20) {
            cx.simulate_resize(size(px(1280.), px(h as f32)));
            cx.run_until_parked();
            let (first, last) = (named(cx, "start-repo", 0).unwrap(), shown(cx, "start-add").unwrap());
            assert!(first.top() > px(crate::theme::TITLE_BAR_H) && last.bottom() < px(h as f32), "{first:?} to {last:?} at {font} px in a height of {h}");
        }
    }
}

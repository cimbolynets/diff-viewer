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

#[gpui::test]
fn a_low_window_has_fewer_branches_and_a_narrow_one_all_of_each(cx: &mut TestAppContext) {
    let repo = search_repo();
    let (ws, cx) = open(cx, &repo.path);
    close_all(&ws, cx);
    ws.update(cx, |w, cx| {
        let one = w.recents[0].clone();
        w.recents = (0..8).map(|i| crate::persist::Recent { label: format!("atlas › feature/{i}{}", "-long".repeat(3 * i)), ..one.clone() }).collect();
        cx.notify();
    });
    let last = |cx: &mut VisualTestContext| (0..8).filter(|i| cx.debug_bounds(Box::leak(format!("start-branch-{i}").into_boxed_str())).is_some()).count();
    for (w, h, most) in [(1440., 900., 6), (1440., 400., 2), (800., 900., 6), (640., 700., 6)] {
        cx.simulate_resize(size(px(w), px(h)));
        cx.run_until_parked();
        let n = last(cx);
        assert!(n <= most && n > 0, "{n} in {w} × {h}");
        assert!(shown(cx, "start-add").unwrap().bottom() < px(h), "{w} × {h}");
        for i in 0..n {
            let branch = cx.debug_bounds(Box::leak(format!("start-branch-{i}").into_boxed_str())).unwrap();
            assert!(branch.right() <= px(w) && branch.size.width >= px(120.), "{branch:?} in {w} × {h}");
        }
    }
}

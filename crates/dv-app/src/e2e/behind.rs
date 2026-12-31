//! What the comparison bar says of a base that is behind its remote.

use super::*;
use dv_core::compare::{Comparison, Loc, Preset};

/// `feature`, on a clone whose `main` is one commit behind `origin/main`, which `feature` has.
fn repo(base: &str) -> Fixture {
    let repo = Fixture::new(&[("a.ts", lines(20, |i| format!("{i}")), lines(20, |i| format!("a {i}")))]);
    git(&repo.path, &["branch", "-q", "-m", "main", base]);
    let up = repo.path.join(".git/up");
    git(&repo.path, &["clone", "-q", "-b", base, ".", up.to_str().unwrap()]);
    std::fs::write(up.join("theirs.ts"), "theirs\n").unwrap();
    git(&up, &["add", "-A"]);
    git(&up, &["commit", "-q", "-m", "theirs"]);
    git(&repo.path, &["remote", "add", "origin", up.to_str().unwrap()]);
    git(&repo.path, &["fetch", "-q", "origin"]);
    // Newer versions of git do so by themselves.
    git(&repo.path, &["remote", "set-head", "origin", base]);
    git(&repo.path, &["merge", "-q", "--no-edit", &format!("origin/{base}")]);
    repo
}

fn behind(review: &Entity<Review>, cx: &mut VisualTestContext) -> Option<(usize, usize)> {
    let said = review.read_with(cx, |r, _| r.base_behind().map(|b| (b.commits, b.files)));
    assert_eq!(cx.debug_bounds("base-behind").is_some(), said.is_some());
    said
}

#[gpui::test]
fn a_base_behind_its_remote_says_so_where_nothing_moves(cx: &mut TestAppContext) {
    let repo = repo("main");
    let (ws, cx) = open(cx, &repo.path);
    let review = active(&ws, cx);
    // Refs picked by hand.
    assert_eq!(behind(&review, cx), Some((1, 1)));
    let picked = cx.debug_bounds("swap").unwrap();
    git(&repo.path, &["branch", "-f", "main", "origin/main"]);
    refresh(&review, cx);
    assert_eq!(behind(&review, cx), None);
    assert_eq!(cx.debug_bounds("swap").unwrap(), picked);
    // A preset's: with the remote's base there is nothing to say, nor does anything move.
    git(&repo.path, &["branch", "-f", "main", "origin/main~1"]);
    review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::LocalBase), cx));
    refresh(&review, cx);
    assert_eq!(behind(&review, cx), Some((1, 1)));
    let preset = cx.debug_bounds("swap").unwrap();
    review.update(cx, |r, cx| r.set_loc(true, Loc::Remote, cx));
    cx.run_until_parked();
    assert_eq!(behind(&review, cx), None);
    assert_eq!(cx.debug_bounds("swap").unwrap(), preset);
}

#[gpui::test]
fn it_is_told_once_the_repository_is_known(cx: &mut TestAppContext) {
    let repo = repo("main");
    // The diff and its commits are read first.
    let info = hold("info");
    let (ws, cx) = start(cx, &repo.path, DiffSpec::merge_base("main", "feature"));
    let review = active(&ws, cx);
    review.read_with(cx, |r, _| assert!(r.shown.doc.is_some() && r.base_behind().is_none()));
    release(info, cx);
    assert_eq!(behind(&review, cx), Some((1, 1)));
}

#[gpui::test]
fn it_is_in_view_whatever_the_base_is_called(cx: &mut TestAppContext) {
    let repo = repo("release/2026-12-with-quite-a-long-name-for-a-branch");
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base("release/2026-12-with-quite-a-long-name-for-a-branch", "feature"));
    let review = active(&ws, cx);
    for (font, window, side) in [(13., 1920., 320.), (14., 1280., 300.), (14., 960., 300.), (14., 960., 420.), (16., 960., 300.)] {
        cx.update(|_, cx| {
            crate::settings::update(cx, |s| s.ui_font_size = font);
            crate::ui::set_panels(cx, |p| p.side_w = side);
        });
        cx.simulate_resize(size(px(window), px(900.)));
        cx.run_until_parked();
        assert_eq!(behind(&review, cx), Some((1, 1)));
        let [tag, chip] = ["base-behind", "base-side"].map(|n| cx.debug_bounds(n).unwrap());
        assert!(chip.left() < tag.left() && tag.right() + px(20.) < chip.right(), "{font} px, {window}, {side}: {tag:?} {chip:?}");
        for (l, r) in [("base-side", "target-side"), ("target-side", "swap")] {
            let [l, r] = [l, r].map(|n| cx.debug_bounds(n).unwrap());
            assert!(l.right() < r.left() && r.right() < px(window), "{font} px, {window}, {side}: {l:?} {r:?}");
        }
        assert!(!cx.debug_bounds("swap").unwrap().intersects(&cx.debug_bounds("compare-options").unwrap()), "{font} px, {window}, {side}");
    }
}

/// Between the local and the remote base, at any width: the bar neither breaks in two nor moves.
#[gpui::test]
fn the_other_base_is_as_wide(cx: &mut TestAppContext) {
    as_wide("main", cx);
}

#[gpui::test]
fn the_other_base_is_as_wide_with_a_long_name(cx: &mut TestAppContext) {
    as_wide("release/2026-12-sandboxes", cx);
}

fn as_wide(base: &str, cx: &mut TestAppContext) {
    let repo = repo(base);
    git(&repo.path, &["remote", "set-head", "origin", base]);
    let (ws, cx) = open_spec(cx, &repo.path, DiffSpec::merge_base(base, "feature"));
    let review = active(&ws, cx);
    review.update(cx, |r, cx| r.set_comparison(Comparison::new(Preset::LocalBase), cx));
    cx.run_until_parked();
    let widths: Vec<f32> = (0..24).map(|i| 940. + 30. * i as f32).collect();
    let at = |loc: Loc, cx: &mut VisualTestContext| -> Vec<_> {
        review.update(cx, |r, cx| r.set_loc(true, loc, cx));
        cx.run_until_parked();
        assert_eq!(behind(&review, cx).is_some(), loc == Loc::Local);
        let bounds = |w: &f32| {
            cx.simulate_resize(size(px(*w), px(900.)));
            cx.run_until_parked();
            // There may be no room for the swap: not with the other base either then.
            (*w, ["base-side", "target-side", "compare-options"].map(|n| cx.debug_bounds(n).unwrap()), cx.debug_bounds("swap"))
        };
        widths.iter().map(bounds).collect()
    };
    let (remote, local) = (at(Loc::Remote, cx), at(Loc::Local, cx));
    for (remote, local) in remote.iter().zip(&local) {
        assert_eq!(remote, local);
    }
}

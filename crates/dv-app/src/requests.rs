//! Requests from the `dv` command line (`dv`, `dv open`): this process's own at start-up,
//! and later ones over the socket ([`dv_cli::ipc`]).

use crate::persist::TabSpec;
use crate::workspace::Workspace;
use dv_cli::{Compare, OpenRequest};
use dv_core::compare::{Comparison, Preset};
use dv_core::{DiffSpec, Repo};
use gpui::{Context, Window};
use std::path::{Path, PathBuf};

/// The worktree `path` is in, so `dv` from a subdirectory finds the worktree's tab.
pub fn toplevel(path: &Path) -> Result<PathBuf, String> {
    Repo::new(path).toplevel().map_err(|e| dv_cli::request::git_message(&e))
}

/// The tab a request asks for (the command line has already checked it can be shown).
pub fn tab_spec(req: &OpenRequest, path: PathBuf) -> TabSpec {
    let (comparison, explicit) = match &req.compare {
        Compare::Default => (None, None),
        &Compare::Preset { preset, direct, wip, swapped } => {
            let mut c = Comparison::new(preset);
            c.merge_base &= !direct;
            c.include_wip = wip && preset != Preset::Uncommitted;
            c.swapped = swapped;
            (Some(c), None)
        }
        Compare::Range { base, target, direct } => {
            let spec = match target {
                Some(t) if *direct => DiffSpec::direct(base, t),
                Some(t) => DiffSpec::merge_base(base, t),
                None => DiffSpec::working_tree(base, !direct),
            };
            (None, Some(spec))
        }
    };
    TabSpec { path, branch: req.branch.clone(), comparison, explicit, ..TabSpec::default() }
}

impl Workspace {
    /// Brings the window up and shows what `req` asks for: the tab already reviewing that
    /// worktree (or branch) unless a new one is asked for, then the file and line.
    pub fn handle_request(&mut self, req: OpenRequest, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::BACKGROUND.load(std::sync::atomic::Ordering::Relaxed) {
            // The one the app starts with comes before the window is ready to be seen.
            if !crate::entrance::opening(cx) {
                window.activate_window();
            }
            cx.activate(true);
        }
        let Some(path) = req.path.clone() else { return };
        self.uncover(cx);
        let spec = tab_spec(&req, path);
        let existing = !req.new_tab
            && self.tabs.iter().any(|t| {
                let r = t.read(cx);
                r.file.is_none() && r.spec_path() == spec.path && r.branch_override() == spec.branch.as_deref()
            });
        // Never replace the tab the user is on: reuse a matching one or add a tab.
        self.open(spec, None, !existing, true, window, cx);
        if let Some(file) = req.file
            && let Some(review) = self.active_review().cloned()
        {
            review.update(cx, |r, cx| {
                // In the whole comparison, whichever of its commits was looked at.
                r.select(crate::commits_view::Selection::All, cx);
                if req.compare == Compare::Default {
                    r.show_file_anywhere(file, req.line, cx)
                } else {
                    r.show_file(file, req.line, cx)
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_to_tab() {
        let req = |compare| OpenRequest { compare, branch: Some("feat".into()), ..OpenRequest::default() };
        let t = tab_spec(&req(Compare::Default), "/r".into());
        assert_eq!((t.comparison, t.explicit, t.branch.as_deref()), (None, None, Some("feat")));

        let t = tab_spec(&req(Compare::Preset { preset: Preset::RemoteBase, direct: true, wip: true, swapped: false }), "/r".into());
        let c = t.comparison.unwrap();
        assert_eq!((c.preset, c.merge_base, c.include_wip, c.swapped), (Preset::RemoteBase, false, true, false));

        let t = tab_spec(&req(Compare::Preset { preset: Preset::Uncommitted, direct: false, wip: true, swapped: false }), "/r".into());
        assert!(!t.comparison.unwrap().include_wip, "uncommitted already is the working tree");

        let range = |target: Option<&str>, direct| Compare::Range { base: "main".into(), target: target.map(Into::into), direct };
        assert_eq!(tab_spec(&req(range(Some("x"), false)), "/r".into()).explicit, Some(DiffSpec::merge_base("main", "x")));
        assert_eq!(tab_spec(&req(range(Some("x"), true)), "/r".into()).explicit, Some(DiffSpec::direct("main", "x")));
        assert_eq!(tab_spec(&req(range(None, false)), "/r".into()).explicit, Some(DiffSpec::working_tree("main", true)));
    }
}

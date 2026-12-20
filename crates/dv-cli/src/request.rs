//! What `dv` asks the app to show, and how a requested comparison resolves to a diff.
//! The CLI and the app both resolve through [`Compare::resolve`], so a preset means the
//! same thing in both.

use dv_core::compare::{Comparison, Preset, Subject};
use dv_core::{DiffSpec, GitError, RepoInfo};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

/// What to show: sent from `dv` to the running app, or used to start it.
///
/// JSON (the IPC payload and `DV_GUI_REQUEST`): `{"path": "/abs" | null, "branch": "feat" |
/// null, "compare": Compare, "file": "src/a.rs" | null, "line": 12 | null, "new_tab": false}`.
/// Missing fields take their defaults; unknown fields are ignored.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenRequest {
    /// Absolute path inside a repository (a worktree or a subdirectory); None = just bring the app up.
    pub path: Option<PathBuf>,
    /// Review this local branch instead of the worktree's checked-out one.
    pub branch: Option<String>,
    pub compare: Compare,
    /// File to show (repository-relative path) and optionally a 1-based new-side line.
    pub file: Option<String>,
    pub line: Option<u32>,
    pub new_tab: bool,
}

/// The comparison to show.
///
/// JSON: `{"kind": "default"}`, `{"kind": "preset", "preset": "remote-base", "direct": false,
/// "wip": false, "swapped": false}` or `{"kind": "range", "base": "main", "target": "feat" |
/// null, "direct": false}`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Compare {
    /// The app's default for the subject (`Subject::default_preset`).
    #[default]
    Default,
    /// A preset. `direct` forces `base..target` (otherwise the preset's own mode: merge
    /// base, except Upstream); `wip` targets the working tree; `swapped` swaps the sides.
    Preset {
        preset: Preset,
        #[serde(default)]
        direct: bool,
        #[serde(default)]
        wip: bool,
        #[serde(default)]
        swapped: bool,
    },
    /// Explicit refs; `target: None` = the working tree. `base...target` unless `direct`.
    Range {
        base: String,
        #[serde(default)]
        target: Option<String>,
        #[serde(default)]
        direct: bool,
    },
}

/// A [`Compare`] resolved for a subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The preset comparison; None for an explicit range.
    pub comparison: Option<Comparison>,
    pub spec: DiffSpec,
    /// `base...target` / `base..target`, `working tree` for the working tree (as the
    /// app's compare bar shows it).
    pub label: String,
}

/// Why a request can't be resolved; the message is meant for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolveError(pub String);

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ResolveError {}

fn err<T>(msg: impl Into<String>) -> Result<T, ResolveError> {
    Err(ResolveError(msg.into()))
}

impl Compare {
    /// The diff this asks for on `subject`, checked against the presets the subject's
    /// refs allow. Refs of a `Range` are not checked here.
    pub fn resolve(&self, subject: &Subject) -> Result<Resolved, ResolveError> {
        match self {
            Compare::Default => {
                let Some(preset) = subject.default_preset() else {
                    let why = if subject.checked_out { "no commits" } else { "no base branch; give one with --base" };
                    return err(format!("nothing to compare on {} ({why})", subject.branch));
                };
                Compare::Preset { preset, direct: false, wip: false, swapped: false }.resolve(subject)
            }
            &Compare::Preset { preset, direct, wip, swapped } => {
                if preset == Preset::Custom {
                    return err("custom is not a preset to pick; give the refs instead");
                }
                if !subject.is_available(preset) {
                    return err(format!(
                        "{} is not available for {} (available: {})",
                        preset_name(preset),
                        subject.branch,
                        preset_list(&subject.available)
                    ));
                }
                let ctx = subject.ref_context();
                let mut cmp = Comparison::new(preset);
                cmp.merge_base &= !direct;
                // Uncommitted already targets the working tree.
                let wip = wip && preset != Preset::Uncommitted;
                if swapped {
                    if wip {
                        return err("cannot include the working tree in a swapped comparison");
                    }
                    if !cmp.can_swap() {
                        return err(format!("cannot swap {}", preset_name(preset)));
                    }
                    cmp.swapped = true;
                }
                if wip {
                    cmp.include_wip = true;
                    if !cmp.can_include_wip(&ctx) {
                        return err(if subject.detached {
                            "cannot include the working tree: HEAD is detached".to_owned()
                        } else if !subject.checked_out {
                            format!("cannot include the working tree: {} is not checked out here", subject.branch)
                        } else {
                            format!("cannot include the working tree: the target of {} is remote", preset_name(preset))
                        });
                    }
                }
                Ok(Resolved { spec: cmp.spec(&ctx), label: cmp.range_label(&ctx), comparison: Some(cmp) })
            }
            Compare::Range { base, target, direct } => {
                let dots = if *direct { ".." } else { "..." };
                let (spec, target_label) = match target {
                    Some(t) if *direct => (DiffSpec::direct(base, t), t.as_str()),
                    Some(t) => (DiffSpec::merge_base(base, t), t.as_str()),
                    None if !subject.checked_out => {
                        return err(format!("no working tree: {} is not checked out here", subject.branch));
                    }
                    None => (DiffSpec::working_tree(base, !direct), "working tree"),
                };
                Ok(Resolved { comparison: None, label: format!("{base}{dots}{target_label}"), spec })
            }
        }
    }
}

/// The subject of a review: local branch `branch` of `info`'s repository, or the branch
/// checked out in `info`'s worktree.
pub fn subject(info: &RepoInfo, branch: Option<&str>) -> Result<Subject, ResolveError> {
    let subject = match branch {
        None => Subject::detect(info),
        Some(b) if info.branches.iter().any(|x| x.name == b) => Subject::for_branch(info, b),
        Some(b) => return err(format!("no local branch {b}")),
    };
    subject.map_err(|e| ResolveError(git_message(&e)))
}

/// The preset's name on the command line and in JSON (its serde name).
pub fn preset_name(preset: Preset) -> &'static str {
    match preset {
        Preset::Uncommitted => "uncommitted",
        Preset::LocalBase => "local-base",
        Preset::RemoteBase => "remote-base",
        Preset::Upstream => "upstream",
        Preset::RemotePr => "remote-pr",
        Preset::Custom => "custom",
    }
}

/// A preset by name; only the pickable ones ([`Preset::ALL`]).
pub fn parse_preset(name: &str) -> Option<Preset> {
    Preset::ALL.into_iter().find(|&p| preset_name(p) == name)
}

/// `a, b, c`, or `none`.
pub(crate) fn preset_list(presets: &[Preset]) -> String {
    if presets.is_empty() {
        return "none".to_owned();
    }
    presets.iter().map(|&p| preset_name(p)).collect::<Vec<_>>().join(", ")
}

/// A git error as one line for the user: git's own message without `fatal: `.
pub fn git_message(e: &GitError) -> String {
    match e {
        GitError::Failed { stderr, .. } if !stderr.is_empty() => {
            let lines: Vec<&str> = stderr
                .lines()
                .map(|l| l.trim_start_matches("fatal: ").trim_start_matches("error: "))
                .filter(|l| !l.is_empty())
                .collect();
            lines.join("; ")
        }
        other => other.to_string(),
    }
}

//! What a review compares: presets, local/remote sides, swap, merge-base or direct, and
//! whether the working tree's uncommitted changes are included.

use crate::git::{DiffSpec, GitError, Repo, Target};
use crate::repo::{Head, RepoInfo, resolve};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// `HEAD` against the working tree.
    Uncommitted,
    /// Local base branch against the feature branch.
    LocalBase,
    /// Remote base branch against the local feature branch.
    RemoteBase,
    /// The branch's upstream against the local branch: unpushed commits.
    Upstream,
    /// Remote base against the remote feature branch: what a pull request shows.
    RemotePr,
    /// Any other combination of sides.
    Custom,
}

impl Preset {
    /// Presets in bar order (Custom is not picked directly).
    pub const ALL: [Preset; 5] = [Preset::Uncommitted, Preset::LocalBase, Preset::RemoteBase, Preset::Upstream, Preset::RemotePr];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Uncommitted => "Uncommitted",
            Preset::LocalBase => "Local base",
            Preset::RemoteBase => "Remote base",
            Preset::Upstream => "Upstream",
            Preset::RemotePr => "Remote PR",
            Preset::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Loc {
    Local,
    Remote,
}

impl Loc {
    pub fn toggled(self) -> Loc {
        match self {
            Loc::Local => Loc::Remote,
            Loc::Remote => Loc::Local,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Loc::Local => "LOCAL",
            Loc::Remote => "REMOTE",
        }
    }
}

/// The comparison of one review tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Comparison {
    pub preset: Preset,
    /// Sides of a `Custom` comparison.
    pub base_loc: Loc,
    pub target_loc: Loc,
    /// `base...target` when true, `base..target` when false.
    pub merge_base: bool,
    /// Compare against the working tree instead of the target branch's tip.
    pub include_wip: bool,
    pub swapped: bool,
}

impl Comparison {
    pub fn new(preset: Preset) -> Comparison {
        let (base_loc, target_loc) = match preset {
            Preset::RemoteBase | Preset::Upstream => (Loc::Remote, Loc::Local),
            Preset::RemotePr => (Loc::Remote, Loc::Remote),
            _ => (Loc::Local, Loc::Local),
        };
        Comparison { preset, base_loc, target_loc, merge_base: preset != Preset::Upstream, include_wip: false, swapped: false }
    }

    /// Switches to `preset`, keeping the mode the user chose unless the preset implies one
    /// (and the working tree only while the target is local).
    pub fn with_preset(self, preset: Preset) -> Comparison {
        let new = Comparison::new(preset);
        Comparison { include_wip: self.include_wip && preset != Preset::Uncommitted && new.target_loc == Loc::Local, ..new }
    }

    /// Flips the base side as shown (swap applied) between local and remote; the target
    /// side likewise.
    pub fn toggle_base_loc(self, ctx: &RefContext) -> Comparison {
        let loc = self.shown_locs(ctx).0.toggled();
        self.set_base_loc(ctx, loc)
    }

    pub fn toggle_target_loc(self, ctx: &RefContext) -> Comparison {
        let loc = self.shown_locs(ctx).1.toggled();
        self.set_target_loc(ctx, loc)
    }

    /// Sets the base side as shown (swap applied) to `loc`.
    pub fn set_base_loc(self, ctx: &RefContext, loc: Loc) -> Comparison {
        let (b, t) = self.locs(ctx);
        if self.swapped { self.with_locs(b, loc) } else { self.with_locs(loc, t) }
    }

    /// Sets the target side as shown (swap applied) to `loc`.
    pub fn set_target_loc(self, ctx: &RefContext, loc: Loc) -> Comparison {
        let (b, t) = self.locs(ctx);
        if self.swapped { self.with_locs(loc, t) } else { self.with_locs(b, loc) }
    }

    /// Locations of the base and target sides as shown.
    fn shown_locs(&self, ctx: &RefContext) -> (Loc, Loc) {
        let (b, t) = self.locs(ctx);
        if self.swapped { (t, b) } else { (b, t) }
    }

    fn with_locs(self, base: Loc, target: Loc) -> Comparison {
        let preset = match (base, target) {
            (Loc::Local, Loc::Local) => Preset::LocalBase,
            (Loc::Remote, Loc::Local) => Preset::RemoteBase,
            (Loc::Remote, Loc::Remote) => Preset::RemotePr,
            (Loc::Local, Loc::Remote) => Preset::Custom,
        };
        Comparison {
            preset,
            base_loc: base,
            target_loc: target,
            merge_base: self.merge_base,
            include_wip: self.include_wip && target == Loc::Local,
            swapped: self.swapped,
        }
    }

    /// Locations of the base and target sides before swapping.
    fn locs(&self, _ctx: &RefContext) -> (Loc, Loc) {
        match self.preset {
            Preset::Uncommitted | Preset::LocalBase => (Loc::Local, Loc::Local),
            Preset::RemoteBase | Preset::Upstream => (Loc::Remote, Loc::Local),
            Preset::RemotePr => (Loc::Remote, Loc::Remote),
            Preset::Custom => (self.base_loc, self.target_loc),
        }
    }

    /// Whether merge-base/direct applies (not to `Uncommitted`).
    pub fn has_mode(&self) -> bool {
        self.preset != Preset::Uncommitted
    }

    /// Whether the working tree can be included: the target is the branch checked out in
    /// the opened worktree and the sides are not swapped.
    pub fn can_include_wip(&self, ctx: &RefContext) -> bool {
        self.preset != Preset::Uncommitted && !self.swapped && ctx.checked_out && self.locs(ctx).1 == Loc::Local
    }

    pub fn can_swap(&self) -> bool {
        self.preset != Preset::Uncommitted && !self.include_wip
    }

    /// The two sides, swap applied.
    pub fn sides(&self, ctx: &RefContext) -> Sides {
        let local_or_remote = |loc: Loc, branch: &str| match loc {
            Loc::Local => branch.to_owned(),
            Loc::Remote => format!("{}/{}", ctx.remote, branch),
        };
        let (base, target) = match self.preset {
            Preset::Uncommitted => {
                return Sides { base: Side::Rev { name: "HEAD".into(), loc: None }, target: Side::WorkingTree };
            }
            Preset::Upstream => {
                let up = ctx.upstream.map(str::to_owned).unwrap_or_else(|| format!("{}/{}", ctx.remote, ctx.branch));
                (Side::Rev { name: up, loc: Some(Loc::Remote) }, Side::Rev { name: ctx.branch.to_owned(), loc: Some(Loc::Local) })
            }
            _ => {
                let (b, t) = self.locs(ctx);
                (
                    Side::Rev { name: local_or_remote(b, ctx.base), loc: Some(b) },
                    Side::Rev { name: local_or_remote(t, ctx.branch), loc: Some(t) },
                )
            }
        };
        if self.swapped {
            Sides { base: target, target: base }
        } else if self.include_wip && self.can_include_wip(ctx) {
            Sides { base, target: Side::WorkingTree }
        } else {
            Sides { base, target }
        }
    }

    /// `a...b` / `a..b`, with "working tree" for the working tree side.
    pub fn range_label(&self, ctx: &RefContext) -> String {
        let s = self.sides(ctx);
        let op = if self.preset == Preset::Uncommitted || !self.merge_base { ".." } else { "..." };
        format!("{}{}{}", s.base.label(), op, s.target.label())
    }
}

/// Names a comparison resolves against.
#[derive(Clone, Copy, Debug)]
pub struct RefContext<'a> {
    /// The feature branch under review.
    pub branch: &'a str,
    /// The base branch, short local name.
    pub base: &'a str,
    pub remote: &'a str,
    /// The branch's upstream, if configured (e.g. `origin/feat/x`).
    pub upstream: Option<&'a str>,
    /// Whether `branch` is checked out in the worktree being reviewed.
    pub checked_out: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Side {
    Rev { name: String, loc: Option<Loc> },
    WorkingTree,
}

impl Side {
    pub fn label(&self) -> &str {
        match self {
            Side::Rev { name, .. } => name,
            Side::WorkingTree => "working tree",
        }
    }

    pub fn loc(&self) -> Option<Loc> {
        match self {
            Side::Rev { loc, .. } => *loc,
            Side::WorkingTree => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub base: Side,
    pub target: Side,
}

impl Comparison {
    /// The diff to load for this comparison.
    pub fn spec(&self, ctx: &RefContext) -> DiffSpec {
        let sides = self.sides(ctx);
        let merge_base = self.merge_base && self.has_mode();
        match sides.target {
            Side::WorkingTree => DiffSpec::working_tree(sides.base.label(), merge_base),
            Side::Rev { name, .. } => DiffSpec {
                base: sides.base.label().to_owned(),
                target: Target::Rev(name),
                merge_base,
                context: 3,
            },
        }
    }
}

/// What is under review in a worktree, and which presets its refs allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The checked-out branch, or `HEAD` when detached.
    pub branch: String,
    pub detached: bool,
    /// Checked out in the worktree the repository was opened in (it has a working tree).
    pub checked_out: bool,
    /// The base branch (short local name); `main` when none was detected.
    pub base: String,
    pub remote: String,
    pub upstream: Option<String>,
    /// Presets whose refs exist, in bar order.
    pub available: Vec<Preset>,
}

impl Subject {
    /// Works out the subject of `info`'s worktree, checking which refs exist.
    pub fn detect(info: &RepoInfo) -> Result<Subject, GitError> {
        match &info.head {
            Head::Branch(b) | Head::Unborn(b) => Subject::build(info, b.clone(), false, true),
            Head::Detached(_) => Subject::build(info, "HEAD".to_owned(), true, true),
        }
    }

    /// The subject for local branch `branch` of `info`'s repository, which may not be
    /// checked out: then it has no working tree, so no Uncommitted preset and no WIP.
    pub fn for_branch(info: &RepoInfo, branch: &str) -> Result<Subject, GitError> {
        let checked_out = info.head == Head::Branch(branch.to_owned());
        Subject::build(info, branch.to_owned(), false, checked_out)
    }

    fn build(info: &RepoInfo, branch: String, detached: bool, checked_out: bool) -> Result<Subject, GitError> {
        let repo = Repo::new(&info.root);
        let base = info.base.clone().unwrap_or_else(|| "main".to_owned());
        let remote = info.remote.clone();
        let tracked = info.branches.iter().find(|b| b.name == branch);
        let upstream = tracked.filter(|b| !b.upstream_gone).and_then(|b| b.upstream.clone());
        let local_base = info.branches.iter().any(|b| b.name == base);
        let (remote_base, remote_branch) = match &remote {
            Some(r) => (
                resolve(&repo, &format!("{r}/{base}"))?.is_some(),
                !detached && resolve(&repo, &format!("{r}/{branch}"))?.is_some(),
            ),
            None => (false, false),
        };
        let has_head = if checked_out { !matches!(info.head, Head::Unborn(_)) } else { tracked.is_some() };
        let mut available = Vec::new();
        if has_head && checked_out {
            available.push(Preset::Uncommitted);
        }
        if local_base && has_head {
            available.push(Preset::LocalBase);
        }
        if remote_base && has_head {
            available.push(Preset::RemoteBase);
        }
        if (upstream.is_some() || remote_branch) && has_head {
            available.push(Preset::Upstream);
        }
        if remote_base && remote_branch {
            available.push(Preset::RemotePr);
        }
        Ok(Subject { branch, detached, checked_out, base, remote: remote.unwrap_or_else(|| "origin".to_owned()), upstream, available })
    }

    pub fn ref_context(&self) -> RefContext<'_> {
        RefContext {
            branch: &self.branch,
            base: &self.base,
            remote: &self.remote,
            upstream: self.upstream.as_deref(),
            checked_out: self.checked_out && !self.detached,
        }
    }

    pub fn is_available(&self, preset: Preset) -> bool {
        preset == Preset::Custom || self.available.contains(&preset)
    }

    /// The preset a review starts with: against the base (remote first) on a feature
    /// branch; unpushed or uncommitted work on the base branch itself.
    pub fn default_preset(&self) -> Preset {
        let order: &[Preset] = if self.detached || self.branch == self.base {
            &[Preset::Upstream, Preset::Uncommitted]
        } else {
            &[Preset::RemoteBase, Preset::LocalBase, Preset::Uncommitted]
        };
        // Else whatever there is: never a preset the subject lacks (Uncommitted elsewhere
        // would show another branch's working tree).
        order
            .iter()
            .copied()
            .find(|p| self.available.contains(p))
            .or_else(|| self.available.first().copied())
            .unwrap_or(Preset::Uncommitted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> RefContext<'static> {
        RefContext { branch: "feat/pay", base: "main", remote: "origin", upstream: Some("origin/feat/pay"), checked_out: true }
    }

    fn labels(c: Comparison) -> String {
        c.range_label(&ctx())
    }

    #[test]
    fn presets_resolve_to_refs() {
        assert_eq!(labels(Comparison::new(Preset::Uncommitted)), "HEAD..working tree");
        assert_eq!(labels(Comparison::new(Preset::LocalBase)), "main...feat/pay");
        assert_eq!(labels(Comparison::new(Preset::RemoteBase)), "origin/main...feat/pay");
        assert_eq!(labels(Comparison::new(Preset::Upstream)), "origin/feat/pay..feat/pay");
        assert_eq!(labels(Comparison::new(Preset::RemotePr)), "origin/main...origin/feat/pay");
    }

    #[test]
    fn upstream_falls_back_to_remote_branch() {
        let c = RefContext { upstream: None, ..ctx() };
        assert_eq!(Comparison::new(Preset::Upstream).range_label(&c), "origin/feat/pay..feat/pay");
    }

    #[test]
    fn toggling_sides_maps_to_presets_or_custom() {
        let c = ctx();
        let local = Comparison::new(Preset::LocalBase);
        assert_eq!(local.toggle_base_loc(&c).preset, Preset::RemoteBase);
        assert_eq!(local.toggle_base_loc(&c).toggle_target_loc(&c).preset, Preset::RemotePr);
        let custom = local.toggle_target_loc(&c);
        assert_eq!(custom.preset, Preset::Custom);
        assert_eq!(labels(custom), "main...origin/feat/pay");
        assert_eq!(custom.toggle_target_loc(&c).preset, Preset::LocalBase);
        // Upstream's base is remote; flipping it gives the local base.
        assert_eq!(Comparison::new(Preset::Upstream).toggle_base_loc(&c).preset, Preset::LocalBase);
    }

    #[test]
    fn direct_mode_swap_and_working_tree() {
        let c = ctx();
        let direct = Comparison { merge_base: false, ..Comparison::new(Preset::RemoteBase) };
        assert_eq!(labels(direct), "origin/main..feat/pay");
        let swapped = Comparison { swapped: true, ..Comparison::new(Preset::RemoteBase) };
        assert_eq!(labels(swapped), "feat/pay...origin/main");
        let wip = Comparison { include_wip: true, ..Comparison::new(Preset::RemoteBase) };
        assert!(wip.can_include_wip(&c));
        assert_eq!(wip.sides(&c).target, Side::WorkingTree);
        assert!(!wip.can_swap());
        // Not checked out here: no working tree.
        let elsewhere = RefContext { checked_out: false, ..c };
        assert_eq!(wip.sides(&elsewhere).target.label(), "feat/pay");
        // A remote target cannot include the working tree.
        assert!(!Comparison { include_wip: true, ..Comparison::new(Preset::RemotePr) }.can_include_wip(&c));
        assert!(!wip.with_preset(Preset::Uncommitted).include_wip);
    }

    #[test]
    fn location_controls_act_on_the_side_shown() {
        let c = ctx();
        // main...feature swapped shows feature...main: its shown base is the branch.
        let swapped = Comparison { swapped: true, ..Comparison::new(Preset::LocalBase) };
        assert_eq!(labels(swapped), "feat/pay...main");
        assert_eq!(labels(swapped.set_base_loc(&c, Loc::Remote)), "origin/feat/pay...main");
        assert_eq!(labels(swapped.set_target_loc(&c, Loc::Remote)), "feat/pay...origin/main");
        assert_eq!(labels(swapped.toggle_base_loc(&c)), "origin/feat/pay...main");
        assert_eq!(labels(swapped.toggle_target_loc(&c)), "feat/pay...origin/main");
    }

    #[test]
    fn a_remote_target_drops_the_working_tree() {
        let wip = Comparison { include_wip: true, ..Comparison::new(Preset::LocalBase) };
        let pr = wip.with_preset(Preset::RemotePr);
        assert!(!pr.include_wip);
        assert!(pr.can_swap());
        assert!(wip.with_preset(Preset::RemoteBase).include_wip, "a local target keeps it");
    }

    #[test]
    fn the_default_preset_is_one_that_is_available() {
        let subject = |branch: &str, checked_out: bool, available: Vec<Preset>| Subject {
            branch: branch.into(),
            detached: false,
            checked_out,
            base: "main".into(),
            remote: "origin".into(),
            upstream: None,
            available,
        };
        // The base branch, checked out in another worktree, with no remote.
        assert_eq!(subject("main", false, vec![Preset::LocalBase]).default_preset(), Preset::LocalBase);
        assert_eq!(subject("main", true, vec![Preset::Uncommitted, Preset::LocalBase]).default_preset(), Preset::Uncommitted);
        assert_eq!(subject("feat", true, vec![Preset::Uncommitted, Preset::LocalBase]).default_preset(), Preset::LocalBase);
    }

    #[test]
    fn specs() {
        let c = ctx();
        assert_eq!(Comparison::new(Preset::Uncommitted).spec(&c), DiffSpec::working_tree("HEAD", false));
        assert_eq!(Comparison::new(Preset::RemoteBase).spec(&c), DiffSpec::merge_base("origin/main", "feat/pay"));
        assert_eq!(Comparison::new(Preset::Upstream).spec(&c), DiffSpec::direct("origin/feat/pay", "feat/pay"));
        let wip = Comparison { include_wip: true, ..Comparison::new(Preset::LocalBase) };
        assert_eq!(wip.spec(&c), DiffSpec::working_tree("main", true));
        let swapped = Comparison { swapped: true, ..Comparison::new(Preset::RemotePr) };
        assert_eq!(swapped.spec(&c), DiffSpec::merge_base("origin/feat/pay", "origin/main"));
    }
}

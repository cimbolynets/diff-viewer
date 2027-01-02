//! What a review compares: presets, local/remote sides, swap, merge-base or direct, and
//! whether the working tree's uncommitted changes are included.

use crate::git::{DiffSpec, GitError, Repo, Target};
use crate::repo::{Head, RepoInfo, unambiguous};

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

    /// Sets the base side as shown (swap applied) to `loc`.
    pub fn set_base_loc(self, loc: Loc) -> Comparison {
        let (b, t) = self.locs();
        if self.swapped { self.with_locs(b, loc) } else { self.with_locs(loc, t) }
    }

    /// Sets the target side as shown (swap applied) to `loc`.
    pub fn set_target_loc(self, loc: Loc) -> Comparison {
        let (b, t) = self.locs();
        if self.swapped { self.with_locs(loc, t) } else { self.with_locs(b, loc) }
    }

    /// Locations of the base and target sides as shown.
    pub fn shown_locs(&self) -> (Loc, Loc) {
        let (b, t) = self.locs();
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
    fn locs(&self) -> (Loc, Loc) {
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

    /// Whether its target is the branch itself: neither what the remote has of it, nor the base, as with the
    /// sides swapped.
    fn ends_at_branch(&self) -> bool {
        self.preset != Preset::Uncommitted && !self.swapped && self.locs().1 == Loc::Local
    }

    /// Whether the working tree can be included: the target is the branch checked out in
    /// the opened worktree and the sides are not swapped.
    pub fn can_include_wip(&self, ctx: &RefContext) -> bool {
        ctx.checked_out && self.ends_at_branch()
    }

    /// Whether the working tree is wanted once this is picked: as this has it, or as it was `wanted` before if
    /// this can't have it. Without `ctx` the branch is taken for the one checked out.
    pub fn wants_wip(&self, wanted: bool, ctx: Option<&RefContext>) -> bool {
        let can = ctx.map_or_else(|| self.ends_at_branch(), |ctx| self.can_include_wip(ctx));
        if can { self.include_wip } else { wanted }
    }

    /// Without what can't apply to `ctx`: the working tree, once it is another branch's (or the
    /// target is the remote's).
    pub fn fit(self, ctx: &RefContext) -> Comparison {
        Comparison { include_wip: self.include_wip && self.can_include_wip(ctx), ..self }
    }

    pub fn can_swap(&self) -> bool {
        self.preset != Preset::Uncommitted && !self.include_wip
    }

    /// The two sides, swap applied.
    pub fn sides(&self, ctx: &RefContext) -> Sides {
        let pick = |loc: Loc, local: &str, remote: &str| match loc {
            Loc::Local => local.to_owned(),
            Loc::Remote => remote.to_owned(),
        };
        let (base, target) = match self.preset {
            Preset::Uncommitted => {
                return Sides { base: Side::Rev { name: "HEAD".into(), loc: None }, target: Side::WorkingTree };
            }
            Preset::Upstream => {
                let up = ctx.upstream.unwrap_or(ctx.remote_branch).to_owned();
                (Side::Rev { name: up, loc: Some(Loc::Remote) }, Side::Rev { name: ctx.branch.to_owned(), loc: Some(Loc::Local) })
            }
            _ => {
                let (b, t) = self.locs();
                (
                    Side::Rev { name: pick(b, ctx.base, ctx.remote_base), loc: Some(b) },
                    Side::Rev { name: pick(t, ctx.branch, ctx.remote_branch), loc: Some(t) },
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
        format!("{}{}{}", s.base.label(), self.dots(), s.target.label())
    }

    /// Between its sides, as git writes it.
    pub fn dots(&self) -> &'static str {
        if self.preset == Preset::Uncommitted || !self.merge_base { ".." } else { "..." }
    }
}

/// Names a comparison resolves against, each meaning that ref to git ([`Revs`]).
#[derive(Clone, Copy, Debug)]
pub struct RefContext<'a> {
    /// The feature branch under review.
    pub branch: &'a str,
    /// The local base branch.
    pub base: &'a str,
    /// The two on the remote.
    pub remote_branch: &'a str,
    pub remote_base: &'a str,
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
            Side::Rev { name, .. } => DiffSpec { target: Target::Rev(name), ..DiffSpec::working_tree(sides.base.label(), merge_base) },
        }
    }
}

/// What names the sides to git: the short names, or `heads/x` and `remotes/origin/x` when
/// something else goes by the same (a tag `x`, a local branch `origin/x`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revs {
    pub branch: String,
    pub base: String,
    pub remote_branch: String,
    pub remote_base: String,
}

impl Revs {
    /// The short names.
    pub fn short(branch: &str, base: &str, remote: &str) -> Revs {
        Revs {
            branch: branch.to_owned(),
            base: base.to_owned(),
            remote_branch: format!("{remote}/{branch}"),
            remote_base: format!("{remote}/{base}"),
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
    pub revs: Revs,
    /// Presets whose refs exist, in bar order.
    pub available: Vec<Preset>,
    pub has: Has,
}

/// Which of the refs a comparison is between exist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Has {
    pub branch: bool,
    pub base: bool,
    pub remote_branch: bool,
    pub remote_base: bool,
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

    /// What `base`, a side of a comparison, is a local copy of and can be behind: the base branch
    /// as the remote has it, or another local branch's upstream.
    pub fn upstream_of(&self, info: &RepoInfo, base: &str) -> Option<String> {
        if base == self.revs.base && self.has.base && self.has.remote_base {
            return Some(self.revs.remote_base.clone());
        }
        let full = base.strip_prefix("refs/heads/").or_else(|| base.strip_prefix("heads/"));
        let branch = info.branches.iter().find(|b| b.rev == base || full == Some(&b.name))?;
        branch.upstream.clone().filter(|_| !branch.upstream_gone)
    }

    fn build(info: &RepoInfo, branch: String, detached: bool, checked_out: bool) -> Result<Subject, GitError> {
        let repo = Repo::new(&info.root);
        let base = info.base.clone().unwrap_or_else(|| "main".to_owned());
        let tracked = info.branches.iter().find(|b| b.name == branch);
        // The remote it is pushed to, whatever the branch checked out here is pushed to.
        let its_own = tracked.and_then(|b| b.upstream_remote.as_ref()).filter(|r| info.remotes.contains(r)).or_else(|| {
            let up = tracked?.upstream.as_deref()?;
            let of = info.remotes.iter().filter(|r| up.strip_prefix(r.as_str()).is_some_and(|rest| rest.starts_with('/')));
            of.max_by_key(|r| r.len())
        });
        let remote = its_own.or(info.remote.as_ref()).cloned().unwrap_or_else(|| "origin".to_owned());
        let mut revs = Revs::short(&branch, &base, &remote);
        let upstream = tracked.filter(|b| !b.upstream_gone).and_then(|b| b.upstream.clone());
        if let Some(b) = tracked {
            revs.branch = b.rev.clone();
        }
        let local_base = info.branches.iter().find(|b| b.name == base);
        if let Some(b) = local_base {
            revs.base = b.rev.clone();
        }
        let (mut remote_base, mut remote_branch) = (false, false);
        if info.remote.is_some() {
            let full = [format!("refs/remotes/{remote}/{base}"), format!("refs/remotes/{remote}/{branch}")];
            let names = unambiguous(&repo, &[&full[0], &full[1]])?;
            if let Some(rev) = names.get(&full[0]) {
                (remote_base, revs.remote_base) = (true, rev.clone());
            }
            if let Some(rev) = names.get(&full[1]).filter(|_| !detached) {
                (remote_branch, revs.remote_branch) = (true, rev.clone());
            }
        }
        let has_head = if checked_out { !matches!(info.head, Head::Unborn(_)) } else { tracked.is_some() };
        let mut available = Vec::new();
        if has_head && checked_out {
            available.push(Preset::Uncommitted);
        }
        if local_base.is_some() && has_head {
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
        let has = Has { branch: has_head, base: local_base.is_some(), remote_branch, remote_base };
        Ok(Subject { branch, detached, checked_out, base, remote, upstream, revs, available, has })
    }

    /// Whether the base (else the target) as `cmp` shows it can be the branch at `loc`: both sides
    /// of what that compares exist, and aren't the same. (The other one can become another too, from
    /// [`Preset::Upstream`].)
    pub fn has_side(&self, cmp: Comparison, base: bool, loc: Loc) -> bool {
        let cmp = if base { cmp.set_base_loc(loc) } else { cmp.set_target_loc(loc) };
        let (base, target) = cmp.locs();
        let at = |loc: Loc, local: bool, remote: bool| if loc == Loc::Local { local } else { remote };
        at(base, self.has.base, self.has.remote_base) && at(target, self.has.branch, self.has.remote_branch) && !self.is_itself(cmp)
    }

    pub fn ref_context(&self) -> RefContext<'_> {
        RefContext {
            branch: &self.revs.branch,
            base: &self.revs.base,
            remote_branch: &self.revs.remote_branch,
            remote_base: &self.revs.remote_base,
            remote: &self.remote,
            upstream: self.upstream.as_deref(),
            checked_out: self.checked_out && !self.detached,
        }
    }

    pub fn is_available(&self, preset: Preset) -> bool {
        preset == Preset::Custom || self.available.contains(&preset)
    }

    /// Whether `cmp` is of a branch and itself, as some are on the base branch: it shows nothing.
    pub fn is_itself(&self, cmp: Comparison) -> bool {
        let Sides { base, target } = Comparison { include_wip: false, ..cmp }.sides(&self.ref_context());
        base == target
    }

    /// Whether there is something to pick `preset` for.
    pub fn offers(&self, preset: Preset) -> bool {
        preset == Preset::Custom || self.is_available(preset) && !self.is_itself(Comparison::new(preset))
    }

    /// The preset a review starts with: against the base (remote first) on a feature
    /// branch; unpushed or uncommitted work on the base branch itself; else whatever there
    /// is. None if there is nothing: never Uncommitted for a branch that isn't checked out,
    /// which would show another branch's working tree.
    pub fn default_preset(&self) -> Option<Preset> {
        let order: &[Preset] = if self.detached || self.branch == self.base {
            &[Preset::Upstream, Preset::Uncommitted]
        } else {
            &[Preset::RemoteBase, Preset::LocalBase, Preset::Uncommitted]
        };
        order.iter().copied().find(|p| self.available.contains(p)).or_else(|| self.available.first().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> RefContext<'static> {
        RefContext {
            branch: "feat/pay",
            base: "main",
            remote_branch: "origin/feat/pay",
            remote_base: "origin/main",
            remote: "origin",
            upstream: Some("origin/feat/pay"),
            checked_out: true,
        }
    }

    #[test]
    fn the_working_tree_is_left_out_where_it_cant_be_in() {
        let wip = Comparison { include_wip: true, ..Comparison::new(Preset::LocalBase) };
        assert!(wip.fit(&ctx()).include_wip);
        let elsewhere = RefContext { checked_out: false, ..ctx() };
        assert!(!wip.fit(&elsewhere).include_wip && wip.fit(&elsewhere).can_swap());
    }

    fn base_toggled(c: Comparison) -> Comparison {
        c.set_base_loc(c.shown_locs().0.toggled())
    }

    fn target_toggled(c: Comparison) -> Comparison {
        c.set_target_loc(c.shown_locs().1.toggled())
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
        let local = Comparison::new(Preset::LocalBase);
        assert_eq!(base_toggled(local).preset, Preset::RemoteBase);
        assert_eq!(target_toggled(base_toggled(local)).preset, Preset::RemotePr);
        let custom = target_toggled(local);
        assert_eq!(custom.preset, Preset::Custom);
        assert_eq!(labels(custom), "main...origin/feat/pay");
        assert_eq!(target_toggled(custom).preset, Preset::LocalBase);
        // Upstream's base is remote; flipping it gives the local base.
        assert_eq!(base_toggled(Comparison::new(Preset::Upstream)).preset, Preset::LocalBase);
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
    }

    #[test]
    fn location_controls_act_on_the_side_shown() {
        // main...feature swapped shows feature...main: its shown base is the branch.
        let swapped = Comparison { swapped: true, ..Comparison::new(Preset::LocalBase) };
        assert_eq!(labels(swapped), "feat/pay...main");
        assert_eq!(labels(swapped.set_base_loc(Loc::Remote)), "origin/feat/pay...main");
        assert_eq!(labels(swapped.set_target_loc(Loc::Remote)), "feat/pay...origin/main");
        assert_eq!(labels(base_toggled(swapped)), "origin/feat/pay...main");
        assert_eq!(labels(target_toggled(swapped)), "feat/pay...origin/main");
    }

    #[test]
    fn the_working_tree_is_only_included_in_a_local_target() {
        let wip = |preset| Comparison { include_wip: true, ..Comparison::new(preset) }.fit(&ctx());
        let pr = wip(Preset::RemotePr);
        assert!(!pr.include_wip && pr.can_swap());
        assert!(!target_toggled(wip(Preset::LocalBase)).include_wip);
        assert!(wip(Preset::RemoteBase).include_wip && wip(Preset::Upstream).include_wip);
        assert!(!wip(Preset::Uncommitted).include_wip, "it is the target already");
    }

    #[test]
    fn a_comparison_that_cant_have_the_working_tree_says_nothing_of_it() {
        for (preset, can) in [(Preset::LocalBase, true), (Preset::Upstream, true), (Preset::Uncommitted, false), (Preset::RemotePr, false)] {
            for (has, wanted) in [(false, true), (true, false)] {
                let cmp = Comparison { include_wip: has, ..Comparison::new(preset) };
                for ctx in [Some(&ctx()), None] {
                    assert_eq!(cmp.wants_wip(wanted, ctx), if can { has } else { wanted }, "{preset:?}");
                }
                let elsewhere = RefContext { checked_out: false, ..ctx() };
                assert_eq!(cmp.wants_wip(wanted, Some(&elsewhere)), wanted, "{preset:?}");
            }
        }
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
            revs: Revs::short(branch, "main", "origin"),
            available,
            has: Has::default(),
        };
        // The base branch, checked out in another worktree, with no remote.
        assert_eq!(subject("main", false, vec![Preset::LocalBase]).default_preset(), Some(Preset::LocalBase));
        assert_eq!(subject("main", true, vec![Preset::Uncommitted, Preset::LocalBase]).default_preset(), Some(Preset::Uncommitted));
        assert_eq!(subject("feat", true, vec![Preset::Uncommitted, Preset::LocalBase]).default_preset(), Some(Preset::LocalBase));
    }

    /// From Upstream, whose base is the branch as pushed, the other side's too.
    #[test]
    fn a_side_changes_only_to_a_comparison_there_is() {
        let subject = |has: Has| Subject {
            branch: "feat/pay".into(),
            detached: false,
            checked_out: true,
            base: "main".into(),
            remote: "origin".into(),
            upstream: None,
            revs: Revs::short("feat/pay", "main", "origin"),
            available: Vec::new(),
            has,
        };
        let fork = subject(Has { branch: true, base: true, remote_branch: true, remote_base: false });
        let up = Comparison::new(Preset::Upstream);
        assert!(!fork.has_side(up, false, Loc::Remote), "origin/main isn't there");
        assert!(!fork.has_side(Comparison { swapped: true, ..up }, true, Loc::Remote));
        assert!(fork.has_side(up, true, Loc::Local), "main..feat/pay");
        assert!(fork.has_side(Comparison::new(Preset::LocalBase), false, Loc::Remote), "main...origin/feat/pay");
        assert!(!fork.has_side(Comparison::new(Preset::LocalBase), true, Loc::Remote));
        let all = subject(Has { branch: true, base: true, remote_branch: true, remote_base: true });
        assert!(all.has_side(up, false, Loc::Remote) && all.has_side(up, true, Loc::Local));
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

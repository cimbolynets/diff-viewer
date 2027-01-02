mod common;
use common::*;
use dv_core::compare::{Comparison, Preset, Subject};
use dv_core::{DiffDocument, RepoInfo};

/// A clone of `origin` on branch `feat` (pushed, plus one unpushed commit), with
/// `origin/main` one commit ahead of the local `main`.
fn feature_clone(sb: &Sandbox) -> std::path::PathBuf {
    let up = sb.init("up");
    write(&up, "a.txt", b"1\n");
    commit_all(&up, "init", 1_700_000_000);
    git(&sb.path, &["clone", "-q", "--bare", "up", "origin.git"]);
    git(&sb.path, &["clone", "-q", "origin.git", "clone"]);
    let c = sb.join("clone");
    git(&c, &["checkout", "-q", "-b", "feat"]);
    write(&c, "feat.txt", b"pushed\n");
    commit_all(&c, "pushed", 1_700_000_100);
    git(&c, &["push", "-q", "-u", "origin", "feat"]);
    write(&c, "local.txt", b"unpushed\n");
    commit_all(&c, "unpushed", 1_700_000_200);
    // Someone else advances main on the remote.
    write(&up, "b.txt", b"2\n");
    commit_all(&up, "main moves", 1_700_000_300);
    git(&sb.join("origin.git"), &["fetch", "-q", "../up", "main:main"]);
    git(&c, &["fetch", "-q", "origin"]);
    c
}

fn files(c: &std::path::Path, cmp: Comparison, subject: &Subject) -> Vec<String> {
    let spec = cmp.spec(&subject.ref_context());
    let (doc, _) = DiffDocument::load(&dv_core::Repo::new(c), &spec).unwrap();
    let mut v: Vec<String> = doc.diff.files.iter().map(|f| f.path().to_owned()).collect();
    v.sort();
    v
}

#[test]
fn presets_on_a_feature_branch() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    write(&c, "wip.txt", b"uncommitted\n");
    let subject = Subject::detect(&RepoInfo::load(&c).unwrap()).unwrap();
    assert_eq!(subject.branch, "feat");
    assert_eq!(subject.upstream.as_deref(), Some("origin/feat"));
    assert_eq!(subject.available, Preset::ALL.to_vec());
    assert_eq!(subject.default_preset(), Some(Preset::RemoteBase));

    let p = |p| Comparison::new(p);
    assert_eq!(files(&c, p(Preset::Uncommitted), &subject), ["wip.txt"]);
    assert_eq!(files(&c, p(Preset::RemoteBase), &subject), ["feat.txt", "local.txt"]);
    assert_eq!(files(&c, p(Preset::Upstream), &subject), ["local.txt"]);
    assert_eq!(files(&c, p(Preset::RemotePr), &subject), ["feat.txt"]);
    // Direct against the moved remote main also shows its change, reversed.
    let direct = Comparison { merge_base: false, ..p(Preset::RemoteBase) };
    assert_eq!(files(&c, direct, &subject), ["b.txt", "feat.txt", "local.txt"]);
    let wip = Comparison { include_wip: true, ..p(Preset::RemoteBase) };
    assert_eq!(files(&c, wip, &subject), ["feat.txt", "local.txt", "wip.txt"]);
}

#[test]
fn branch_that_is_not_checked_out() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    git(&c, &["checkout", "-q", "main"]);
    let info = RepoInfo::load(&c).unwrap();
    let subject = Subject::for_branch(&info, "feat").unwrap();
    assert!(!subject.checked_out);
    assert_eq!(subject.upstream.as_deref(), Some("origin/feat"));
    assert_eq!(subject.available, vec![Preset::LocalBase, Preset::RemoteBase, Preset::Upstream, Preset::RemotePr]);
    assert_eq!(subject.default_preset(), Some(Preset::RemoteBase));
    assert!(!Comparison::new(Preset::RemoteBase).can_include_wip(&subject.ref_context()));
    assert_eq!(files(&c, Comparison::new(Preset::RemoteBase), &subject), ["feat.txt", "local.txt"]);
    // The checked-out branch through the same constructor keeps its working tree.
    let main = Subject::for_branch(&info, "main").unwrap();
    assert!(main.checked_out);
    assert!(main.available.contains(&Preset::Uncommitted));
}

#[test]
fn base_branch_and_no_remote() {
    let sb = Sandbox::new();
    let r = sb.init("solo");
    write(&r, "a.txt", b"1\n");
    commit_all(&r, "init", 1_700_000_000);
    let subject = Subject::detect(&RepoInfo::load(&r).unwrap()).unwrap();
    assert_eq!(subject.available, vec![Preset::Uncommitted, Preset::LocalBase]);
    assert_eq!(subject.default_preset(), Some(Preset::Uncommitted));
    assert!(!subject.is_available(Preset::RemoteBase));

    let empty = sb.init("empty");
    let subject = Subject::detect(&RepoInfo::load(&empty).unwrap()).unwrap();
    assert!(subject.available.is_empty());
}

#[test]
fn presets_that_compare_the_base_branch_with_itself_are_not_offered() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let offered = |branch: &str| {
        let subject = Subject::for_branch(&RepoInfo::load(&c).unwrap(), branch).unwrap();
        assert!(subject.offers(Preset::Custom));
        Preset::ALL.into_iter().filter(|&p| subject.offers(p)).collect::<Vec<_>>()
    };
    assert_eq!(offered("feat"), Preset::ALL);
    git(&c, &["checkout", "-q", "main"]);
    assert_eq!(offered("main"), [Preset::Uncommitted, Preset::RemoteBase, Preset::Upstream]);
    // Nor are those without their refs.
    git(&c, &["remote", "remove", "origin"]);
    assert_eq!(offered("main"), [Preset::Uncommitted]);
    assert_eq!(offered("feat"), [Preset::LocalBase]);
    // A commit that the base branch is at isn't the branch.
    git(&c, &["checkout", "-q", "--detach", "main"]);
    assert!(Subject::detect(&RepoInfo::load(&c).unwrap()).unwrap().offers(Preset::LocalBase));
}

#[test]
fn a_tag_or_branch_of_the_same_name_is_not_mistaken_for_a_side() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    let shown = |subject: &Subject| Preset::ALL[1..].iter().map(|&p| files(&c, Comparison::new(p), subject)).collect::<Vec<_>>();
    let subject = || Subject::detect(&RepoInfo::load(&c).unwrap()).unwrap();
    let before = shown(&subject());
    git(&c, &["tag", "feat", "main"]);
    git(&c, &["tag", "main", "feat@{0}"]);
    git(&c, &["branch", "origin/main", "refs/heads/feat"]);
    git(&c, &["branch", "origin/feat", "refs/heads/main"]);
    let subject = subject();
    assert_eq!(subject.branch, "feat");
    assert_eq!(subject.available, Preset::ALL.to_vec());
    assert_eq!(shown(&subject), before);
    let info = RepoInfo::load(&c).unwrap();
    let repo = dv_core::Repo::new(&c);
    let at = |rev: &str| dv_core::repo::resolve(&repo, rev).unwrap().unwrap();
    assert_eq!(at(&info.base_ref().unwrap()), git(&c, &["rev-parse", "refs/heads/main"]));
    // Picked from the list, each name is that ref.
    let refs = dv_core::repo::list_refs(&repo).unwrap();
    let names: std::collections::HashSet<&str> = refs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names.len(), refs.len(), "{names:?}");
    let tag = refs.iter().find(|r| r.kind == dv_core::repo::RefKind::Tag && r.name.ends_with("feat")).unwrap();
    assert_eq!(at(&tag.name), git(&c, &["rev-parse", "refs/heads/main"]));
}

/// Its remote is git's for it, also with a local branch named like its upstream.
#[test]
fn a_branchs_remote_is_its_own_beside_a_branch_named_like_its_upstream() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    git(&c, &["remote", "add", "fork", "../origin.git"]);
    git(&c, &["fetch", "-q", "fork"]);
    git(&c, &["branch", "-q", "--set-upstream-to", "fork/feat", "feat"]);
    git(&c, &["branch", "-q", "fork/feat", "main"]);
    git(&c, &["checkout", "-q", "main"]);
    assert_eq!(Subject::for_branch(&RepoInfo::load(&c).unwrap(), "feat").unwrap().remote, "fork");
}

/// Its remote is the one it is pushed to, from whichever worktree it is looked at.
#[test]
fn a_branchs_remote_is_its_own() {
    let sb = Sandbox::new();
    let c = feature_clone(&sb);
    git(&c, &["remote", "add", "fork", "../origin.git"]);
    git(&c, &["fetch", "-q", "fork"]);
    git(&c, &["branch", "-q", "--set-upstream-to", "fork/feat", "feat"]);
    let here = Subject::detect(&RepoInfo::load(&c).unwrap()).unwrap();
    git(&c, &["checkout", "-q", "main"]);
    let elsewhere = Subject::for_branch(&RepoInfo::load(&c).unwrap(), "feat").unwrap();
    for s in [here, elsewhere] {
        assert_eq!((s.remote.as_str(), s.revs.remote_base.as_str(), s.revs.remote_branch.as_str()), ("fork", "fork/main", "fork/feat"));
    }
}

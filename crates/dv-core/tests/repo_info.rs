mod common;

use common::*;
use dv_core::Repo;
use dv_core::repo::{self, Branch, Head, RepoInfo, StatusEntry, Worktree};

fn branch(info: &RepoInfo, name: &str) -> Branch {
    info.branches.iter().find(|b| b.name == name).unwrap_or_else(|| panic!("no branch {name}: {:?}", info.branches)).clone()
}

#[test]
fn fresh_repo_with_one_commit() {
    let sb = Sandbox::new();
    let r = sb.init("proj");
    write(&r, "a.txt", b"a\n");
    write(&r, "sub/b.txt", b"b\n");
    let sha = commit_all(&r, "init", 1_700_000_000);

    let info = RepoInfo::load(&r).unwrap();
    assert_eq!(info.root, r);
    assert_eq!(info.main_root, r);
    assert_eq!(info.name, "proj");
    assert_eq!(info.head, Head::Branch("main".into()));
    assert!(info.remotes.is_empty());
    assert_eq!(info.remote, None);
    assert_eq!(info.base.as_deref(), Some("main"));
    assert_eq!(info.base_ref().as_deref(), Some("main"));
    assert_eq!(
        info.branches,
        vec![Branch {
            name: "main".into(),
            sha,
            time: 1_700_000_000,
            upstream: None,
            upstream_gone: false,
            ahead_upstream: 0,
            behind_upstream: 0,
            ahead_base: 0,
            behind_base: 0,
            worktree: Some(r.clone()),
        }]
    );
    assert_eq!(
        info.worktrees,
        vec![Worktree { path: r.clone(), head: Head::Branch("main".into()), is_main: true, locked: false, prunable: false }]
    );

    // Any directory inside the worktree opens the same repository.
    let from_sub = RepoInfo::load(&r.join("sub")).unwrap();
    assert_eq!(from_sub, info);
}

#[test]
fn repo_without_commits() {
    let sb = Sandbox::new();
    let r = sb.init("empty");
    write(&r, "new.txt", b"n\n");

    let info = RepoInfo::load(&r).unwrap();
    assert_eq!(info.head, Head::Unborn("main".into()));
    assert!(info.branches.is_empty());
    assert_eq!(info.base, None);
    assert_eq!(info.base_ref(), None);
    assert_eq!(info.remote, None);
    assert_eq!(
        info.worktrees,
        vec![Worktree { path: r.clone(), head: Head::Unborn("main".into()), is_main: true, locked: false, prunable: false }]
    );
    let repo = Repo::new(&r);
    assert_eq!(repo::resolve(&repo, "HEAD").unwrap(), None);
    assert_eq!(
        repo::status(&r).unwrap(),
        vec![StatusEntry { path: "new.txt".into(), orig_path: None, index: b'?', worktree: b'?' }]
    );
}

#[test]
fn not_a_repository_is_an_error() {
    let sb = Sandbox::new();
    std::fs::create_dir(sb.join("plain")).unwrap();
    assert!(RepoInfo::load(&sb.join("plain")).is_err());
}

#[test]
fn base_prefers_origin_head_and_remote_choice() {
    let sb = Sandbox::new();
    let up = sb.init("up");
    write(&up, "a.txt", b"a\n");
    commit_all(&up, "one", 100);
    git(&up, &["checkout", "-q", "-b", "trunk"]);
    commit(&up, "two", 200);
    git(&up, &["checkout", "-q", "main"]);
    git(&sb.path, &["clone", "-q", "--bare", "up", "origin.git"]);
    git(&sb.join("origin.git"), &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    git(&sb.path, &["clone", "-q", "origin.git", "clone"]);
    let c = sb.join("clone");

    // origin/HEAD → trunk beats the `main` candidate that also exists on origin.
    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.remotes, vec!["origin".to_string()]);
    assert_eq!(info.remote.as_deref(), Some("origin"));
    assert_eq!(info.head, Head::Branch("trunk".into()));
    assert_eq!(info.base.as_deref(), Some("trunk"));
    assert_eq!(info.base_ref().as_deref(), Some("trunk"));
    let trunk = branch(&info, "trunk");
    assert_eq!(trunk.upstream.as_deref(), Some("origin/trunk"));
    assert_eq!((trunk.ahead_upstream, trunk.behind_upstream, trunk.upstream_gone), (0, 0, false));

    // Without a local trunk the base ref is the remote-tracking one.
    git(&c, &["checkout", "-q", "main"]);
    git(&c, &["branch", "-q", "-D", "trunk"]);
    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.base.as_deref(), Some("trunk"));
    assert_eq!(info.base_ref().as_deref(), Some("origin/trunk"));
    let main = branch(&info, "main");
    assert_eq!((main.ahead_base, main.behind_base), (0, 1));
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));

    // A second remote sorts first but `origin` wins while the branch has no other upstream.
    git(&c, &["remote", "add", "alpha", "../up"]);
    git(&c, &["fetch", "-q", "alpha"]);
    git(&c, &["symbolic-ref", "refs/remotes/alpha/HEAD", "refs/remotes/alpha/main"]);
    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.remotes, vec!["alpha".to_string(), "origin".to_string()]);
    assert_eq!(info.remote.as_deref(), Some("origin"));

    // The current branch's upstream remote wins over origin, and the base follows it.
    git(&c, &["branch", "-q", "--set-upstream-to=alpha/main", "main"]);
    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.remote.as_deref(), Some("alpha"));
    assert_eq!(info.base.as_deref(), Some("main"));
    assert_eq!(info.base_ref().as_deref(), Some("main"));
    assert_eq!(branch(&info, "main").upstream.as_deref(), Some("alpha/main"));

    // No upstream and no origin: the first remote.
    git(&c, &["branch", "-q", "--unset-upstream", "main"]);
    git(&c, &["remote", "rename", "origin", "zed"]);
    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.remotes, vec!["alpha".to_string(), "zed".to_string()]);
    assert_eq!(info.remote.as_deref(), Some("alpha"));
}

#[test]
fn base_candidates_without_remote_head() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    commit(&r, "one", 100);
    git(&r, &["branch", "-q", "-m", "develop"]);
    git(&r, &["checkout", "-q", "-b", "master"]);
    git(&r, &["checkout", "-q", "-b", "feature"]);
    commit(&r, "two", 200);
    let info = RepoInfo::load(&r).unwrap();
    // `master` comes before `develop` in the candidate order.
    assert_eq!(info.base.as_deref(), Some("master"));
    assert_eq!(info.base_ref().as_deref(), Some("master"));
    let names: Vec<_> = info.branches.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["feature", "develop", "master"]);
    let f = branch(&info, "feature");
    assert_eq!((f.ahead_base, f.behind_base), (1, 0));

    git(&r, &["branch", "-q", "-m", "master", "topic"]);
    git(&r, &["branch", "-q", "-m", "develop", "other"]);
    let info = RepoInfo::load(&r).unwrap();
    assert_eq!(info.base, None);
    assert_eq!(info.base_ref(), None);
    assert!(info.branches.iter().all(|b| b.ahead_base == 0 && b.behind_base == 0));
}

#[test]
fn ahead_behind_fetch_and_gone_upstream() {
    let sb = Sandbox::new();
    let up = sb.init("up");
    write(&up, "f.txt", b"1\n");
    let c1 = commit_all(&up, "c1", 100);
    git(&up, &["branch", "topic"]);
    git(&sb.path, &["clone", "-q", "up", "clone"]);
    let c = sb.join("clone");
    git(&c, &["branch", "-q", "--track", "topic2", "origin/topic"]);
    git(&c, &["checkout", "-q", "-b", "feat", "--track", "origin/main"]);
    commit(&c, "f1", 200);
    commit(&c, "f2", 300);
    commit(&up, "m2", 150);
    git(&up, &["branch", "-q", "-D", "topic"]);

    let repo = Repo::new(&c);
    assert_eq!(repo::fetched_at(&repo), None, "never fetched");
    repo::fetch(&repo, "origin").unwrap();
    assert!(repo::fetched_at(&repo).is_some());
    assert_eq!(repo::fetched_at(&Repo::new(c.join("sub-does-not-matter"))), None, "not a repository");
    assert_eq!(repo::resolve(&repo, "origin/topic").unwrap(), None, "pruned");

    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.head, Head::Branch("feat".into()));
    assert_eq!(info.base.as_deref(), Some("main"));
    assert_eq!(info.base_ref().as_deref(), Some("main"));
    let names: Vec<_> = info.branches.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["feat", "main", "topic2"]);

    let feat = branch(&info, "feat");
    assert_eq!(feat.upstream.as_deref(), Some("origin/main"));
    assert_eq!((feat.ahead_upstream, feat.behind_upstream, feat.upstream_gone), (2, 1, false));
    assert_eq!((feat.ahead_base, feat.behind_base), (2, 0));
    assert_eq!(feat.time, 300);
    assert_eq!(feat.worktree.as_deref(), Some(c.as_path()));

    let main = branch(&info, "main");
    assert_eq!(main.sha, c1);
    assert_eq!((main.ahead_upstream, main.behind_upstream), (0, 1));
    assert_eq!((main.ahead_base, main.behind_base), (0, 0));
    assert_eq!(main.worktree, None);

    let topic2 = branch(&info, "topic2");
    assert_eq!(topic2.upstream.as_deref(), Some("origin/topic"));
    assert!(topic2.upstream_gone);
    assert_eq!((topic2.ahead_upstream, topic2.behind_upstream), (0, 0));

    assert!(repo::fetch(&repo, "nope").is_err());
}

#[test]
fn worktrees() {
    let sb = Sandbox::new();
    let r = sb.init("main-repo");
    let sha = commit(&r, "init", 100);
    git(&r, &["worktree", "add", "-q", "../wt-feat", "-b", "feat"]);
    git(&r, &["worktree", "add", "-q", "--detach", "../wt-det"]);
    git(&r, &["worktree", "add", "-q", "../wt-gone", "-b", "gone"]);
    git(&r, &["worktree", "lock", "--reason", "busy", "../wt-det"]);
    std::fs::remove_dir_all(sb.join("wt-gone")).unwrap();
    std::fs::create_dir(sb.join("wt-feat/sub")).unwrap();

    let expected = vec![
        Worktree { path: r.clone(), head: Head::Branch("main".into()), is_main: true, locked: false, prunable: false },
        // git lists linked worktrees by path.
        Worktree { path: sb.join("wt-det"), head: Head::Detached(sha.clone()), is_main: false, locked: true, prunable: false },
        Worktree { path: sb.join("wt-feat"), head: Head::Branch("feat".into()), is_main: false, locked: false, prunable: false },
        Worktree { path: sb.join("wt-gone"), head: Head::Branch("gone".into()), is_main: false, locked: false, prunable: true },
    ];
    let info = RepoInfo::load(&r).unwrap();
    assert_eq!(info.worktrees, expected);
    assert_eq!(branch(&info, "main").worktree, Some(r.clone()));
    assert_eq!(branch(&info, "feat").worktree, Some(sb.join("wt-feat")));
    assert_eq!(branch(&info, "gone").worktree, Some(sb.join("wt-gone")));

    let linked = RepoInfo::load(&sb.join("wt-feat/sub")).unwrap();
    assert_eq!(linked.root, sb.join("wt-feat"));
    assert_eq!(linked.main_root, r);
    assert_eq!(linked.name, "main-repo");
    assert_eq!(linked.head, Head::Branch("feat".into()));
    assert_eq!(linked.worktrees, expected);
    assert_eq!(linked.base.as_deref(), Some("main"));

    let detached = RepoInfo::load(&sb.join("wt-det")).unwrap();
    assert_eq!(detached.head, Head::Detached(sha));
}

#[test]
fn status_entries() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "old.txt", b"one\ntwo\nthree\nfour\n");
    write(&r, "mod.txt", b"m\n");
    write(&r, "del.txt", b"d\n");
    write(&r, "staged.txt", b"s\n");
    write(&r, "sp ace.txt", b"x\n");
    write(&r, "näme.txt", b"n\n");
    write(&r, "clean.txt", b"c\n");
    commit_all(&r, "init", 100);
    git(&r, &["mv", "old.txt", "new name.txt"]);
    write(&r, "mod.txt", b"m\nm\n");
    std::fs::remove_file(r.join("del.txt")).unwrap();
    write(&r, "staged.txt", b"s\ns\n");
    git(&r, &["add", "staged.txt"]);
    write(&r, "sp ace.txt", b"y\n");
    write(&r, "näme.txt", b"N\n");
    write(&r, "un tracked/é.txt", b"u\n");
    make_stat_dirty(&r.join("clean.txt"));

    let before = index_snapshot(&r);
    let mut st = repo::status(&r).unwrap();
    assert_eq!(index_snapshot(&r), before, "status must not write the index");
    st.sort_by(|a, b| a.path.cmp(&b.path));
    let e = |path: &str, orig: Option<&str>, x: u8, y: u8| StatusEntry {
        path: path.into(),
        orig_path: orig.map(Into::into),
        index: x,
        worktree: y,
    };
    assert_eq!(
        st,
        vec![
            e("del.txt", None, b' ', b'D'),
            e("mod.txt", None, b' ', b'M'),
            e("new name.txt", Some("old.txt"), b'R', b' '),
            e("näme.txt", None, b' ', b'M'),
            e("sp ace.txt", None, b' ', b'M'),
            e("staged.txt", None, b'M', b' '),
            e("un tracked/é.txt", None, b'?', b'?'),
        ]
    );
}

#[test]
fn merge_base_and_resolve() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    let c1 = commit(&r, "c1", 100);
    git(&r, &["tag", "-a", "-m", "v1", "v1"]);
    git(&r, &["checkout", "-q", "-b", "feat"]);
    let c2 = commit(&r, "c2", 200);
    git(&r, &["checkout", "-q", "--orphan", "lonely"]);
    commit(&r, "c3", 300);
    let repo = Repo::new(&r);

    assert_eq!(repo::merge_base(&repo, "main", "feat").unwrap(), Some(c1.clone()));
    assert_eq!(repo::merge_base(&repo, "main", "lonely").unwrap(), None);
    assert!(repo::merge_base(&repo, "main", "missing").is_err());

    assert_eq!(repo::resolve(&repo, "feat").unwrap(), Some(c2));
    assert_eq!(repo::resolve(&repo, "v1").unwrap(), Some(c1.clone()), "annotated tags peel to the commit");
    assert_eq!(repo::resolve(&repo, &c1[..10]).unwrap(), Some(c1));
    assert_eq!(repo::resolve(&repo, "nope").unwrap(), None);
    assert_eq!(repo::resolve(&repo, "main^{tree}").unwrap(), None);
    assert_eq!(repo::resolve(&repo, "--all").unwrap(), None);
}

#[test]
fn submodule_and_separate_git_dir() {
    let sb = Sandbox::new();
    let lib = sb.init("lib");
    commit(&lib, "lib", 100);
    let sup = sb.init("super");
    git(&sup, &["submodule", "add", "-q", "../lib", "deps/lib"]);
    commit(&sup, "add lib", 200);

    // git itself lists the submodule's main worktree as `super/.git/modules/deps/lib`.
    let sub = sup.join("deps/lib");
    let info = RepoInfo::load(&sub).unwrap();
    assert_eq!(info.root, sub);
    assert_eq!(info.main_root, sub);
    assert_eq!(info.name, "lib");
    assert_eq!(info.head, Head::Branch("main".into()));
    assert_eq!(info.worktrees.len(), 1);
    assert_eq!(info.worktrees[0].path, sub);
    assert_eq!(branch(&info, "main").worktree, Some(sub.clone()));

    let sep = sb.join("sep");
    git(&sb.path, &["init", "-q", "--separate-git-dir", "sep.git", "sep"]);
    commit(&sep, "x", 100);
    let info = RepoInfo::load(&sep).unwrap();
    assert_eq!((info.root.clone(), info.main_root.clone(), info.name.as_str()), (sep.clone(), sep.clone(), "sep"));
    assert_eq!(info.head, Head::Branch("main".into()));
}

#[test]
fn bare_repository_with_linked_worktree() {
    let sb = Sandbox::new();
    let up = sb.init("up");
    commit(&up, "c1", 100);
    git(&sb.path, &["clone", "-q", "--bare", "up", "proj.git"]);
    let bare = sb.join("proj.git");
    git(&bare, &["worktree", "add", "-q", "../wt", "main"]);

    let info = RepoInfo::load(&sb.join("wt")).unwrap();
    assert_eq!(info.root, sb.join("wt"));
    assert_eq!(info.main_root, bare);
    assert_eq!(info.name, "proj");
    assert_eq!(info.head, Head::Branch("main".into()));
    assert_eq!(
        info.worktrees,
        vec![Worktree { path: sb.join("wt"), head: Head::Branch("main".into()), is_main: false, locked: false, prunable: false }]
    );
    assert!(RepoInfo::load(&bare).is_err(), "a bare repository has no worktree to show");
}

#[test]
fn refs_are_listed_newest_first_without_remote_heads() {
    use dv_core::repo::{RefEntry, RefKind};
    let sb = Sandbox::new();
    let r = sb.init("proj");
    write(&r, "a.txt", b"a\n");
    let old = commit_all(&r, "init", 1_700_000_000);
    git(&r, &["tag", "v1.0.0"]);
    git(&r, &["checkout", "-q", "-b", "feature"]);
    write(&r, "a.txt", b"b\n");
    let new = commit_all(&r, "work", 1_700_000_500);
    git(&r, &["update-ref", "refs/remotes/origin/main", &old]);
    git(&r, &["update-ref", "refs/remotes/origin/feature", &new]);
    git(&r, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);

    let refs = repo::list_refs(&Repo::new(&r)).unwrap();
    let names: Vec<(&str, RefKind)> = refs.iter().map(|e| (e.name.as_str(), e.kind)).collect();
    // Newest first; within a time, local branches, then remote ones, then tags.
    assert_eq!(
        names,
        vec![
            ("feature", RefKind::Local),
            ("origin/feature", RefKind::Remote),
            ("main", RefKind::Local),
            ("origin/main", RefKind::Remote),
            ("v1.0.0", RefKind::Tag),
        ]
    );
    assert_eq!(refs[0], RefEntry { name: "feature".into(), kind: RefKind::Local, time: 1_700_000_500 });
}

/// A clone of a one-commit repository, with a tag only the clone has.
fn clone_with_local_tag(sb: &Sandbox) -> std::path::PathBuf {
    let remote = sb.init("remote");
    write(&remote, "a.txt", b"a\n");
    commit_all(&remote, "one", 100);
    git(&sb.path, &["clone", "-q", "remote", "local"]);
    let local = sb.join("local");
    git(&local, &["tag", "mine"]);
    local
}

#[test]
fn fetch_keeps_local_tags() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    git(&local, &["config", "fetch.pruneTags", "true"]);
    repo::fetch(&Repo::new(&local), "origin").unwrap();
    assert_eq!(git(&local, &["tag", "-l"]), "mine");
}

#[test]
fn a_fetch_from_a_linked_worktree_counts_as_fetched() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    git(&local, &["worktree", "add", "-q", "../wt"]);
    let wt = sb.join("wt");
    assert!(repo::fetched_at(&Repo::new(&wt)).is_none());
    repo::fetch(&Repo::new(&wt), "origin").unwrap();
    assert!(repo::fetched_at(&Repo::new(&wt)).is_some());
}
